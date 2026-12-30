use super::*;
#[path = "local_copy_failures.rs"]
mod local_copy_failures;
#[path = "local_copy_configuration.rs"]
mod local_copy_configuration;

async fn native_sync_fixture(project:ProjectId,desktop:RequestId,edit:Option<std::path::PathBuf>)
    -> (String,tokio::task::JoinHandle<()>,tempfile::TempDir,std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use axum::{body::Body,extract::{OriginalUri,Path,Query},http::{HeaderMap,Method},routing::{any,put},Json,Router};
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    let directory=tempfile::tempdir().unwrap();
    let repository=directory.path().canonicalize().unwrap();
    factory_platform::checkout::git(&repository,&["init","--bare"]).unwrap();
    let uploads=Arc::new(AtomicUsize::new(0));
    let app=Router::new()
        .route("/v1/projects/{project}/git/{*path}",any(
            move |Path((_project,path)):Path<(String,String)>,OriginalUri(uri):OriginalUri,
                method:Method,headers:HeaderMap,body:Body| {
                let repository=repository.clone();
                async move {
                    assert!(headers.get("authorization").is_some());
                    assert_eq!(headers["x-factory-client-id"],desktop.to_string());
                    factoryd::git_http::backend(repository,path,uri,method,headers,body).await.unwrap()
                }
            }))
        .route(&format!("/v1/projects/{project}/local-targets"),put(||async {Json(())}))
        .route(&format!("/v1/projects/{project}/integrations"),put({
            let uploads=uploads.clone();
            move |Query(input):Query<project_sync::PersonalSubmission>,body:axum::body::Bytes| {
                let uploads=uploads.clone();let edit=edit.clone();
                async move {
                    assert!(body.is_empty(),"Native Git push transfers objects before the metadata receipt");
                    assert_eq!(input.desktop,Some(desktop));
                    uploads.fetch_add(1,Ordering::SeqCst);
                    if let Some(file)=edit {std::fs::write(file,"edited during upload").unwrap();}
                    Json(serde_json::json!({"sequence":1,"source":format!("desktop/{desktop}"),
                        "command":null,"oid":input.oid,"status":"queued","base":null,"resolution":null,"result":null}))
                }
            }
        }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
    (url,server,directory,uploads)
}

#[tokio::test]
async fn uploaded_clean_tip_waits_without_network_or_busy_events() {
    let directory=tempfile::tempdir().unwrap();
    let path=directory.path().to_str().unwrap();
    let git=|args:&[&str]|crate::personal_checkout::git(directory.path(),args).unwrap();
    git(&["init","-b","main"]);
    let commit=|message:&str| {
        git(&["-c","user.name=Test","-c","user.email=test@example.invalid",
            "commit","--allow-empty","-m",message]);
        git(&["rev-parse","HEAD"])
    };
    let head=commit("Factory");
    let local=commit("Local");
    let tree=git(&["rev-parse",&format!("{head}^{{tree}}")]);
    let divergent=git(&["-c","user.name=Test","-c","user.email=test@example.invalid",
        "commit-tree",&tree,"-p",&head,"-m","Concurrent Factory changes"]);
    let project=ProjectId::new();let desktop=RequestId::new();
    crate::personal_checkout::acknowledge_submission(path,&format!("{project}/{desktop}"),&local).unwrap();
    let copy=crate::persistence::LocalCopy {import_existing:false,server:"http://127.0.0.1:1".into(),project,path:path.into()};
    let client=FactoryClient::new_desktop(&copy.server,"desktop-sync-test-token-at-least-32-bytes",desktop).unwrap();
    let (tx,rx)=mpsc::channel();
    let sender=Sender {wake:Default::default(),id:RequestId::new(),tx,ctx:egui::Context::default(),generation:0,local_readers:None};
    let mut quiet=crate::personal_checkout::QuietPeriod::default();
    for (factory_head,force) in [
        (&head,false),(&head,true),(&divergent,false),(&divergent,true),(&divergent,false),
    ] {
        let mut report=project_sync::TargetReport {name:"Desktop".into(),path:path.into(),commit:None,
            phase:project_sync::TargetPhase::Waiting,auto_submit_at_ms:None};
        assert!(sync_checkout_with_quiet(&client,&copy,&mut report,&sender,project_sync::CheckoutState {
            head:Some(factory_head.clone()),branch:"main".into(),conflicted:false},Some(desktop),&mut quiet,force).await.unwrap());
        assert_eq!(report.phase,project_sync::TargetPhase::Waiting);
        assert_eq!(report.commit.as_ref(),Some(&local));
        assert_eq!(report.auto_submit_at_ms,None);
        assert!(rx.try_recv().is_err(),"Waiting is not running a transfer");
    }
}

#[test]
fn immediate_triggers_are_coalesced_in_the_automatic_workers_queue() {
    let backend = Backend::new(egui::Context::default());
    let project = ProjectId::new();
    let desktop = RequestId::new();
    let dir = tempfile::tempdir().unwrap();
    crate::personal_checkout::git(dir.path(), &["init", "-b", "main"]).unwrap();
    for _ in 0..2 {
        backend.runtime.block_on(backend.take_over_local(project, dir.path().to_str().unwrap().into(), desktop)).unwrap();
    }
    let shared = backend.shared.borrow();
    let mut queue = shared.reads.sync.immediate.lock().unwrap();
    assert_eq!(queue.len(), 1);
    assert!(queue.remove(&project));
    assert!(!queue.remove(&project));
}

#[tokio::test]
async fn chat_delivery_skips_quiet_wait_preserves_local_work_and_fetches_locally_after_factory_integration() {
    use crate::personal_checkout as checkout;
    let temp=tempfile::tempdir().unwrap();
    let source=temp.path().join("factory");
    let target=temp.path().join("local");
    std::fs::create_dir(&source).unwrap();
    let git=|path:&std::path::Path,args:&[&str]| {
        let mut flags=vec!["-c","user.name=Test","-c","user.email=test@example.invalid"];
        flags.extend_from_slice(args);
        checkout::git(path,&flags).unwrap()
    };
    git(&source,&["init","-b","main"]);
    std::fs::write(source.join("base.txt"),"Base").unwrap();
    git(&source,&["add","."]);
    git(&source,&["commit","-m","Base"]);
    let source_git=factory_platform::git_path(&source).unwrap().into_owned();
    let target_git=factory_platform::git_path(&target).unwrap().into_owned();
    git(temp.path(),&["clone","--",&source_git,&target_git]);
    std::fs::write(source.join("chat.txt"),"Completed Chat implementation").unwrap();
    git(&source,&["add","."]);
    git(&source,&["commit","-m","Chat"]);
    let head=git(&source,&["rev-parse","HEAD"]);
    std::fs::write(target.join("user.txt"),"Preserved local changes").unwrap();
    let path=target.to_str().unwrap();
    let project=ProjectId::new();let desktop=RequestId::new();
    let (url,server,_remote,uploads)=native_sync_fixture(project,desktop,None).await;
    let copy=crate::persistence::LocalCopy {import_existing:false,project,server:url.clone(),path:path.into()};
    let client=FactoryClient::new_desktop(&url,"desktop-sync-test-token-at-least-32-bytes",desktop).unwrap();
    let (tx,_rx)=mpsc::channel();
    let sender=Sender {wake:Default::default(),id:RequestId::new(),tx,ctx:egui::Context::default(),generation:0,local_readers:None};
    let mut report=project_sync::TargetReport {name:"Desktop".into(),path:path.into(),commit:None,
        phase:project_sync::TargetPhase::Waiting,auto_submit_at_ms:None};
    let view=|head:String,deliver_chat| project_sync::CheckoutView {
        state:project_sync::CheckoutState {head:Some(head),branch:"main".into(),conflicted:false},
        local_sources:vec![source.to_string_lossy().into_owned()],deliver_chat,
    };
    let mut quiet=checkout::QuietPeriod::default();
    sync_checkout_with_quiet(&client,&copy,&mut report,&sender,view(head.clone(),false),
        Some(desktop),&mut quiet,false).await.unwrap();
    assert!(report.auto_submit_at_ms.is_some());
    assert_eq!(uploads.load(std::sync::atomic::Ordering::SeqCst),0);
    sync_checkout_with_quiet(&client,&copy,&mut report,&sender,view(head,true),
        Some(desktop),&mut quiet,false).await.unwrap();
    assert_eq!(uploads.load(std::sync::atomic::Ordering::SeqCst),1,"Chat delivery starts without five minutes of silence");
    assert_eq!(report.phase,project_sync::TargetPhase::Waiting,"An uploaded tip alone is not local delivery");
    // The existing Factory integration owns reconciliation, not the desktop.
    git(&source,&["fetch","--no-tags","--",&target_git,"HEAD"]);
    git(&source,&["merge","--no-edit","FETCH_HEAD"]);
    let integrated=git(&source,&["rev-parse","HEAD"]);
    sync_checkout_with_quiet(&client,&copy,&mut report,&sender,view(integrated.clone(),true),
        Some(desktop),&mut quiet,false).await.unwrap();
    assert_eq!(report.phase,project_sync::TargetPhase::Current);
    assert_eq!(report.commit,Some(integrated));
    assert_eq!(std::fs::read_to_string(target.join("user.txt")).unwrap(),"Preserved local changes");
    assert_eq!(std::fs::read_to_string(target.join("chat.txt")).unwrap(),"Completed Chat implementation");
    assert_eq!(git(&target,&["branch","--show-current"]),"main");
    assert!(checkout::changes(path).unwrap().is_none());
    assert_eq!(uploads.load(std::sync::atomic::Ordering::SeqCst),1);
    server.abort();
}

#[tokio::test]
async fn stateless_late_receipt_wakes_due_submission_without_a_file_event() {
    let mut quiet = crate::personal_checkout::QuietPeriod::default();
    let observed = std::time::Instant::now() - Duration::from_secs(301);
    quiet.observe(Some(1), observed);
    let mut report = project_sync::TargetReport { auto_submit_at_ms: quiet.deadline_ms(observed, 1000, false),
        name: "Desktop".into(), path: "repo".into(), commit: None, phase: project_sync::TargetPhase::LocalChanges };
    let due = local_copies::submission_wake(&report, &quiet).unwrap();
    assert!(due <= std::time::Instant::now());
    report.auto_submit_at_ms = None;
    report.phase = project_sync::TargetPhase::Waiting;
    assert!(local_copies::submission_wake(&report, &quiet).is_none());
}

#[tokio::test]
async fn dirty_checkout_waits_without_network_or_commits_and_cancels_when_reverted() {
    use crate::personal_checkout as checkout;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    checkout::prepare(path, "main").unwrap();
    std::fs::write(dir.path().join("file"), "base").unwrap();
    checkout::git(dir.path(), &["add", "."]).unwrap();
    checkout::git(dir.path(), &["-c", "user.name=Test", "-c", "user.email=test@example.invalid",
        "commit", "-m", "base"]).unwrap();
    let head = checkout::current(path).unwrap().unwrap();
    let copy = crate::persistence::LocalCopy { import_existing: false, project: ProjectId::new(),
        server: "http://127.0.0.1:1".into(), path: path.into() };
    let client = FactoryClient::new(&copy.server, "desktop-sync-test-token-at-least-32-bytes").unwrap();
    let (tx, rx) = mpsc::channel();
    let sender = Sender { wake: Default::default(), id: RequestId::new(), tx, ctx: egui::Context::default(), generation: 0, local_readers: None };
    let mut report = project_sync::TargetReport { auto_submit_at_ms: None,
        name: "Desktop".into(), path: path.into(), commit: None, phase: project_sync::TargetPhase::Waiting };
    let state = || project_sync::CheckoutState { head: Some(head.clone()), branch: "main".into(), conflicted: false };
    let mut quiet = checkout::QuietPeriod::default();
    std::fs::write(dir.path().join("file"), "edit one").unwrap();
    let before=crate::overview::now_ms();
    assert!(sync_checkout_with_quiet(&client, &copy, &mut report, &sender, state(), None, &mut quiet, false).await.unwrap());
    assert_eq!(report.phase, project_sync::TargetPhase::LocalChanges);
    assert!((before+300_000..=crate::overview::now_ms()+300_000).contains(&report.auto_submit_at_ms.unwrap()));
    // Simulate 299 seconds of silence, then another write to the same file.
    quiet.observe(None, std::time::Instant::now());
    quiet.observe(checkout::changes(path).unwrap(), std::time::Instant::now() - Duration::from_secs(299));
    std::fs::write(dir.path().join("file"), "edit two").unwrap();
    let before=crate::overview::now_ms();
    assert!(sync_checkout_with_quiet(&client, &copy, &mut report, &sender, state(), None, &mut quiet, false).await.unwrap());
    assert!((before+300_000..=crate::overview::now_ms()+300_000).contains(&report.auto_submit_at_ms.unwrap()));
    assert_eq!(checkout::current(path).unwrap(), Some(head.clone()));
    std::fs::write(dir.path().join("file"), "base").unwrap();
    assert!(sync_checkout_with_quiet(&client, &copy, &mut report, &sender, state(), None, &mut quiet, false).await.unwrap());
    assert_eq!(report.phase, project_sync::TargetPhase::Current);
    assert_eq!(report.auto_submit_at_ms, None);
    assert!(rx.try_recv().is_err(), "waiting/reverting must not start a syncing operation");
}

#[tokio::test]
async fn manual_takeover_preserves_edits_during_upload_and_restarts_the_quiet_period() {
    use crate::personal_checkout as checkout;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    checkout::prepare(path, "main").unwrap();
    std::fs::write(dir.path().join("file"), "base").unwrap();
    checkout::git(dir.path(), &["add", "."]).unwrap();
    checkout::git(dir.path(), &["-c", "user.name=Test", "-c", "user.email=test@example.invalid",
        "commit", "-m", "base"]).unwrap();
    let head = checkout::current(path).unwrap().unwrap();
    std::fs::write(dir.path().join("file"), "local edit").unwrap();
    let file = dir.path().join("file");
    let desktop = RequestId::new();
    let project=ProjectId::new();
    let (server,worker,_remote,uploads)=native_sync_fixture(project,desktop,Some(file)).await;
    let copy = crate::persistence::LocalCopy { import_existing: false, project,
        server: server.clone(), path: path.into() };
    let client = FactoryClient::new_desktop(&server, "desktop-sync-test-token-at-least-32-bytes", desktop).unwrap();
    let (tx, _rx) = mpsc::channel();
    let sender = Sender { wake: Default::default(), id: RequestId::new(), tx, ctx: egui::Context::default(), generation: 0, local_readers: None };
    let mut report = project_sync::TargetReport { auto_submit_at_ms: None,
        name: "Desktop".into(), path: path.into(), commit: None, phase: project_sync::TargetPhase::Waiting };
    let state = || project_sync::CheckoutState { head: Some(head.clone()), branch: "main".into(), conflicted: false };
    let mut quiet = checkout::QuietPeriod::default();
    assert!(sync_checkout_with_quiet(&client, &copy, &mut report, &sender, state(), Some(desktop), &mut quiet, true).await.unwrap());
    assert_eq!(uploads.load(std::sync::atomic::Ordering::SeqCst),1);
    worker.abort();
    let committed = checkout::current(path).unwrap();
    assert_eq!(checkout::git(dir.path(), &["show", "HEAD:file"]).unwrap(), "local edit");
    assert_eq!(std::fs::read_to_string(dir.path().join("file")).unwrap(), "edited during upload");
    assert_eq!(report.phase, project_sync::TargetPhase::LocalChanges);
    assert!(report.auto_submit_at_ms.unwrap() > crate::overview::now_ms() + 299_000);
    assert!(sync_checkout_with_quiet(&client, &copy, &mut report, &sender, state(), Some(desktop), &mut quiet, false).await.unwrap());
    assert_eq!(checkout::current(path).unwrap(), committed);
}

#[test]
fn local_sync_starts_and_resumes_without_a_separate_sync_events_route() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let project = ProjectId::new();
    let directory = tempfile::tempdir().unwrap();
    let copy = crate::persistence::LocalCopy {
        import_existing: false, server: server.clone(), project,
        path: directory.path().join("checkout").to_str().unwrap().into(),
    };
    let worker = std::thread::spawn(move || {
        for _ in 0..2 {
            for method in ["GET", "PUT"] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    let count = stream.read(&mut buffer).unwrap();
                    assert!(count > 0);
                    request.extend_from_slice(&buffer[..count]);
                }
                let header = String::from_utf8_lossy(&request);
                let endpoint = if method == "GET" { "local-sync" } else { "local-targets" };
                assert!(header.starts_with(&format!("{method} /v1/projects/{project}/{endpoint} HTTP/1.1\r\n")), "{header}");
                let body = if method == "GET" {
                    r#"{"head":null,"branch":"main","conflicted":false}"#
                } else { "null" };
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        }
    });
    let mut backend = Backend::new(egui::Context::default());
    backend.client = Some(FactoryClient::new_desktop(&server,
        "desktop-sync-test-token-at-least-32-bytes", RequestId::new()).unwrap());
    backend.shared.borrow().reads.online.send_replace(true);
    backend.configure_local_copies(&server, &[copy]);
    for iteration in 0..2 {
        if iteration > 0 {
            wake_local_sync(&backend.shared.borrow().reads.sync, &FactoryEvent {
                sequence: 1, kind: "project.sync".into(), aggregate_id: project.to_string(),
                created_unix_ms: 0, payload: Value::Null,
            });
        }
        let event = backend.rx.recv_timeout(Duration::from_secs(5)).unwrap().event;
        assert!(matches!(event, Event::LocalTarget(id, report)
            if id == project && report.phase == project_sync::TargetPhase::Waiting));
    }
    worker.join().unwrap();
}

#[test]
fn local_sync_retries_a_failed_delivery_receipt_without_another_gui_event() {
    use axum::{routing::{get,put},Json,Router,response::IntoResponse};
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    let attempts=Arc::new(AtomicUsize::new(0));
    let observed=attempts.clone();
    let reads=Arc::new(AtomicUsize::new(0));
    let sync_reads=reads.clone();
    let app=Router::new()
        .route("/v1/projects/{project}/local-sync",get(move || {
            sync_reads.fetch_add(1,Ordering::SeqCst);
            async {Json(serde_json::json!({"head":null,"branch":"main","conflicted":false}))}
        }))
        .route("/v1/projects/{project}/local-targets",put(move || {
            let first=observed.fetch_add(1,Ordering::SeqCst)==0;
            async move {
                if first {axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response()}
                else {Json(()).into_response()}
            }
        }));
    let directory=tempfile::tempdir().unwrap();
    let project=ProjectId::new();
    let mut backend=Backend::new(egui::Context::default());
    let listener=backend.runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let url=format!("http://{}",listener.local_addr().unwrap());
    let server=backend.runtime.spawn(async move {axum::serve(listener,app).await.unwrap()});
    backend.client=Some(FactoryClient::new_desktop(&url,"desktop-sync-test-token-at-least-32-bytes",RequestId::new()).unwrap());
    backend.shared.borrow().reads.online.send_replace(true);
    backend.configure_local_copies(&url,&[crate::persistence::LocalCopy {
        import_existing:false,server:url.clone(),project,path:directory.path().join("checkout").to_string_lossy().into_owned(),
    }]);

    loop {
        match backend.rx.recv_timeout(Duration::from_secs(8)).expect("Receipt retries automatically").event {
            Event::LocalSyncFailure(id,reason) if id==project => panic!("transient receipt failure: {reason}"),
            Event::LocalTarget(id,_) if id==project && attempts.load(Ordering::SeqCst)>=2 => break,
            _=>{},
        }
    }

    assert_eq!(attempts.load(Ordering::SeqCst),2);
    assert_eq!(reads.load(Ordering::SeqCst),1,"a receipt retry must not replay the checkout");
    server.abort();
}

#[tokio::test]
async fn local_sync_ignores_unrelated_events_and_coalesces_sync_events() {
    let sync=local_copies::SyncWake::default();
    let project=ProjectId::new();
    let wakeup=sync.register(project,"checkout".into());
    let unrelated=sync.register(ProjectId::new(),"other".into());
    let mut event = FactoryEvent { sequence: 1, kind: "command.updated".into(),
        aggregate_id: CommandId::new().to_string(), created_unix_ms: 0, payload: Value::Null };
    wake_local_sync(&sync, &event);
    assert!(tokio::time::timeout(Duration::from_millis(10), wakeup.notified()).await.is_err());
    event.kind = "project.sync".into();
    event.aggregate_id=project.to_string();
    wake_local_sync(&sync, &event);
    wake_local_sync(&sync, &event);
    tokio::time::timeout(Duration::from_secs(1), wakeup.notified()).await.unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(10), wakeup.notified()).await.is_err());
    assert!(tokio::time::timeout(Duration::from_millis(10), unrelated.notified()).await.is_err());
}

#[tokio::test]
async fn new_project_copy_waits_for_the_first_factory_commit_without_an_error() {
    use project_sync::TargetPhase;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("checkout");
    let copy = crate::persistence::LocalCopy {
        import_existing: false,
        server: "http://127.0.0.1:1".into(), project: ProjectId::new(),
        path: path.to_str().unwrap().into(),
    };
    let client = FactoryClient::new(&copy.server, "desktop-sync-test-token-at-least-32-bytes").unwrap();
    let (tx, rx) = mpsc::channel();
    let sender = Sender { wake: Default::default(), id: RequestId::new(), tx, ctx: egui::Context::default(), generation: 0, local_readers: None };
    let mut report = project_sync::TargetReport {auto_submit_at_ms:None,
        name: "Desktop".into(), path: copy.path.clone(), commit: None, phase: TargetPhase::Waiting,
    };
    let preparing = || project_sync::CheckoutState { head: None, branch: "main".into(), conflicted: false };
    for _ in 0..2 {
        assert!(sync_checkout(&client, &copy, &mut report, &sender, preparing(), None).await.unwrap());
        assert_eq!(report.phase, TargetPhase::Waiting);
        assert!(!path.exists(), "Initial preparation must not touch the user's destination yet");
        assert!(rx.try_recv().is_err());
    }
    crate::personal_checkout::prepare(&copy.path, "main").unwrap();
    assert!(std::process::Command::new("git").current_dir(&path)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid",
            "-c", "core.hooksPath=/dev/null", "commit", "--allow-empty", "-m", "initial"])
        .output().unwrap().status.success());
    let head = crate::personal_checkout::current(&copy.path).unwrap().unwrap();
    let ready = project_sync::CheckoutState { head: Some(head.clone()), branch: "main".into(), conflicted: false };
    assert!(sync_checkout(&client, &copy, &mut report, &sender, ready, None).await.unwrap());
    assert_eq!(report.phase, TargetPhase::Current);
    assert_eq!(report.commit, Some(head));
    let conflicted = project_sync::CheckoutState { head: None, branch: "main".into(), conflicted: true };
    assert!(sync_checkout(&client, &copy, &mut report, &sender, conflicted, None).await.is_err(),
        "A real Factory conflict must still fail");
}

#[tokio::test]
async fn automatic_sync_submits_local_work_once_then_applies_factory_merger_result() {
    use std::process::Command;
    use crate::personal_checkout as checkout;
    let git=|path: &std::path::Path,args: &[&str]| {
        let out=Command::new("git").current_dir(path)
            .args(["-c","user.name=Test","-c","user.email=test@example.invalid","-c","core.hooksPath=/dev/null"])
            .args(args).output().unwrap();
        assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let source=tempfile::tempdir().unwrap();
    git(source.path(),&["init","-b","main"]);
    git(source.path(),&["config","core.autocrlf","false"]);
    std::fs::write(source.path().join("file"),"base\n").unwrap();
    git(source.path(),&["add","."]);git(source.path(),&["commit","-m","base"]);
    let base=git(source.path(),&["rev-parse","HEAD"]);
    let target=tempfile::tempdir().unwrap();let path=target.path().to_str().unwrap();
    checkout::prepare(path,"main").unwrap();
    git(target.path(),&["config","core.autocrlf","false"]);
    git(target.path(),&["fetch",source.path().to_str().unwrap(),"HEAD"]);
    git(target.path(),&["merge","--ff-only",&base]);
    std::fs::write(source.path().join("file"),"Factory\n").unwrap();
    git(source.path(),&["add","."]);git(source.path(),&["commit","-m","Factory"]);
    let head=git(source.path(),&["rev-parse","HEAD"]);
    git(target.path(),&["fetch",source.path().to_str().unwrap(),"HEAD"]);
    std::fs::write(target.path().join("file"),"local\n").unwrap();
    std::fs::write(target.path().join("draft"),"preserved untracked work\n").unwrap();
    std::fs::write(target.path().join(".gitignore"),"secret\n").unwrap();
    std::fs::write(target.path().join("secret"),"never publish").unwrap();

    let project=ProjectId::new();let desktop=RequestId::new();
    let (server,worker,_remote,uploads)=native_sync_fixture(project,desktop,None).await;
    let copy=crate::persistence::LocalCopy {import_existing: false,server:server.clone(),project,path:path.into()};
    let client=FactoryClient::new_desktop(&server,"desktop-sync-test-token-at-least-32-bytes",desktop).unwrap();
    let (tx,_rx)=mpsc::channel();
    let sender=Sender {wake:Default::default(),id:RequestId::new(),tx,ctx:egui::Context::default(),generation:0,local_readers:None};
    let mut report=project_sync::TargetReport {auto_submit_at_ms:None,name:"Desktop".into(),path:path.into(),commit:None,phase:project_sync::TargetPhase::Waiting};
    let state=|head: String|project_sync::CheckoutState {head:Some(head),branch:"main".into(),conflicted:false};
    let mut quiet = checkout::QuietPeriod::default();
    assert!(sync_checkout_with_quiet(&client,&copy,&mut report,&sender,state(head.clone()),Some(desktop),&mut quiet,false).await.unwrap());
    assert_eq!(report.phase,project_sync::TargetPhase::LocalChanges);
    assert_eq!(checkout::current(path).unwrap(),Some(base.clone()));
    let scope=format!("{project}/{desktop}");
    let now=std::time::Instant::now();
    let unix_ms=crate::overview::now_ms();
    quiet.observe_saved(path,&scope,None,now,unix_ms).unwrap();
    quiet.observe_saved(path,&scope,checkout::pending_contents(path,&head,&scope).unwrap(),
        now,unix_ms-300_001).unwrap();
    assert!(sync_checkout_with_quiet(&client,&copy,&mut report,&sender,state(head.clone()),Some(desktop),&mut quiet,false).await.unwrap());
    assert_eq!(report.phase,project_sync::TargetPhase::Waiting);
    let local=checkout::current(path).unwrap().unwrap();
    assert_ne!(local,base);
    assert!(git(target.path(),&["status","--porcelain"]).is_empty());
    assert!(Command::new("git").current_dir(target.path()).args(["cat-file","-e",&format!("{local}:secret")])
        .output().unwrap().status.success()==false);
    assert!(sync_checkout(&client,&copy,&mut report,&sender,state(head.clone()),Some(desktop)).await.unwrap());
    assert_eq!(checkout::current(path).unwrap().as_ref(),Some(&local),"Receipt retries must not create commits");

    // The Factory Merger resolves the conflict in its own repository.
    git(source.path(),&["fetch",path,"HEAD"]);
    let merge=Command::new("git").current_dir(source.path())
        .args(["-c","user.name=Test","-c","user.email=test@example.invalid","merge","--no-ff","--no-commit",&local])
        .output().unwrap();
    assert!(!merge.status.success(),"Conflicting edits require the Factory Merger");
    std::fs::write(source.path().join("file"),"Factory\nlocal\n").unwrap();
    git(source.path(),&["add","."]);git(source.path(),&["commit","-m","Factory Merger resolution"]);
    let resolved=git(source.path(),&["rev-parse","HEAD"]);
    git(target.path(),&["fetch",source.path().to_str().unwrap(),"HEAD"]);
    assert!(sync_checkout(&client,&copy,&mut report,&sender,state(resolved.clone()),Some(desktop)).await.unwrap());
    assert_eq!(report.phase,project_sync::TargetPhase::Current);
    assert_eq!(checkout::current(path).unwrap(),Some(resolved));
    assert_eq!(std::fs::read_to_string(target.path().join("file")).unwrap(),"Factory\nlocal\n");
    assert_eq!(std::fs::read_to_string(target.path().join("draft")).unwrap(),"preserved untracked work\n");
    assert_eq!(std::fs::read_to_string(target.path().join("secret")).unwrap(),"never publish");
    assert_eq!(uploads.load(std::sync::atomic::Ordering::SeqCst),1,"One immutable snapshot, one accepted upload");
    worker.abort();
}

#[tokio::test]
async fn local_sync_defers_while_submission_holds_the_checkout_lock() {
    use crate::personal_checkout;
    use project_sync::TargetPhase;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    personal_checkout::prepare(path, "main").unwrap();
    assert!(std::process::Command::new("git")
        .current_dir(path)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid",
            "-c", "core.hooksPath=/dev/null", "commit", "--allow-empty", "-m", "test"])
        .output().unwrap().status.success());
    let head = personal_checkout::current(path).unwrap().unwrap();
    let state = || project_sync::CheckoutState {
        head: Some(head.clone()), branch: "main".into(), conflicted: false,
    };
    let copy = crate::persistence::LocalCopy {
        import_existing: false,
        server: "http://127.0.0.1:1".into(), project: ProjectId::new(), path: path.into(),
    };
    let client = FactoryClient::new(&copy.server, "desktop-sync-test-token-at-least-32-bytes").unwrap();
    let (tx, rx) = mpsc::channel();
    let sender = Sender { wake: Default::default(), id: RequestId::new(), tx, ctx: egui::Context::default(), generation: 0, local_readers: None };
    let mut report = project_sync::TargetReport {auto_submit_at_ms:None,
        name: "Desktop".into(), path: copy.path.clone(), commit: None, phase: TargetPhase::Waiting,
    };

    let submission = personal_checkout::lock(path).unwrap();
    assert!(!sync_checkout(&client, &copy, &mut report, &sender, state(),None).await.unwrap());
    assert_eq!(report.phase, TargetPhase::Waiting);
    assert!(report.commit.is_none());
    assert!(rx.try_recv().is_err());

    drop(submission);
    let active_chat=personal_checkout::lock(path).unwrap();
    factory_platform::checkout_claims::reconcile(&active_chat,"runner-journal",true).unwrap();
    drop(active_chat);
    std::fs::write(dir.path().join("partial.txt"),"Unfinished Runner Chat").unwrap();
    assert!(sync_checkout(&client,&copy,&mut report,&sender,state(),None).await.unwrap());
    assert_eq!(report.phase,TargetPhase::LocalChanges,"Desktop must not stage unfinished files");
    assert_eq!(personal_checkout::current(path).unwrap(),Some(head.clone()));
    assert_eq!(std::fs::read_to_string(dir.path().join("partial.txt")).unwrap(),"Unfinished Runner Chat");
    let ended_chat=personal_checkout::lock(path).unwrap();
    factory_platform::checkout_claims::reconcile(&ended_chat,"runner-journal",false).unwrap();
    drop(ended_chat);
    std::fs::remove_file(dir.path().join("partial.txt")).unwrap();
    assert!(sync_checkout(&client, &copy, &mut report, &sender, state(),None).await.unwrap());
    assert_eq!(report.phase, TargetPhase::Current);
    assert_eq!(report.commit, Some(head.clone()));

    let lock_path = dir.path().join(".git/factory-local-sync.lock");
    std::fs::remove_file(&lock_path).unwrap();
    std::fs::create_dir(&lock_path).unwrap();
    assert!(sync_checkout(&client, &copy, &mut report, &sender, state(),None).await.is_err(),
        "A lock file that cannot be opened is a real error, not contention");
}
