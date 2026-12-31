use super::*;
use crate::persistence::LocalCopy;
use std::path::Path;

#[path = "local_copy_configuration.rs"]
mod local_copy_configuration;
#[path = "local_copy_failures.rs"]
mod local_copy_failures;

const UNREACHABLE_FACTORY: &str = "http://127.0.0.1:1";

fn sync_copy(server: &str, project: ProjectId, path: &Path) -> LocalCopy {
    LocalCopy {
        import_existing: false,
        server: server.into(),
        project,
        path: path.to_str().unwrap().into(),
    }
}

fn sync_client(copy: &LocalCopy, desktop: Option<RequestId>) -> FactoryClient {
    const TOKEN: &str = "desktop-sync-test-token-at-least-32-bytes";
    match desktop {
        Some(desktop) => FactoryClient::new_desktop(&copy.server, TOKEN, desktop),
        None => FactoryClient::new(&copy.server, TOKEN),
    }
    .unwrap()
}

fn sync_sender() -> (Sender, mpsc::Receiver<Envelope>) {
    let (tx, rx) = mpsc::channel();
    let sender = Sender {
        wake: Default::default(),
        id: RequestId::new(),
        tx,
        ctx: egui::Context::default(),
        generation: 0,
        local_readers: None,
    };
    (sender, rx)
}

fn waiting_report(path: &str) -> project_sync::TargetReport {
    project_sync::TargetReport {
        name: "Desktop".into(),
        path: path.into(),
        commit: None,
        phase: project_sync::TargetPhase::Waiting,
        auto_submit_at_ms: None,
    }
}

fn main_checkout(head: Option<&str>) -> project_sync::CheckoutState {
    project_sync::CheckoutState {
        head: head.map(str::to_owned),
        branch: "main".into(),
        conflicted: false,
    }
}

fn sync_git(path: &Path, args: &[&str]) -> String {
    let mut flags = vec![
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "core.hooksPath=/dev/null",
    ];
    flags.extend_from_slice(args);
    crate::personal_checkout::git(path, &flags).unwrap()
}

fn checkout_with_base_file() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    crate::personal_checkout::prepare(dir.path().to_str().unwrap(), "main").unwrap();
    std::fs::write(dir.path().join("file"), "base").unwrap();
    sync_git(dir.path(), &["add", "."]);
    sync_git(dir.path(), &["commit", "-m", "base"]);
    let head = sync_git(dir.path(), &["rev-parse", "HEAD"]);
    (dir, head)
}

async fn native_sync_fixture(
    project: ProjectId,
    desktop: RequestId,
    edit: Option<std::path::PathBuf>,
) -> (
    String,
    tokio::task::JoinHandle<()>,
    tempfile::TempDir,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
) {
    use axum::{
        body::Body,
        extract::{OriginalUri, Path, Query},
        http::{HeaderMap, Method},
        routing::{any, put},
        Json, Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let directory = tempfile::tempdir().unwrap();
    let repository = directory.path().canonicalize().unwrap();
    factory_platform::checkout::git(&repository, &["init", "--bare"]).unwrap();
    let uploads = Arc::new(AtomicUsize::new(0));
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
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, server, directory, uploads)
}

#[tokio::test]
async fn uploaded_clean_tip_waits_without_network_or_busy_events() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().to_str().unwrap();
    let git = |args: &[&str]| sync_git(directory.path(), args);
    git(&["init", "-b", "main"]);
    let commit = |message: &str| {
        git(&["commit", "--allow-empty", "-m", message]);
        git(&["rev-parse", "HEAD"])
    };
    let head = commit("Factory");
    let local = commit("Local");
    let tree = git(&["rev-parse", &format!("{head}^{{tree}}")]);
    let divergent = git(&[
        "commit-tree",
        &tree,
        "-p",
        &head,
        "-m",
        "Concurrent Factory changes",
    ]);
    let project = ProjectId::new();
    let desktop = RequestId::new();
    crate::personal_checkout::acknowledge_submission(path, &format!("{project}/{desktop}"), &local)
        .unwrap();
    let copy = sync_copy(UNREACHABLE_FACTORY, project, directory.path());
    let client = sync_client(&copy, Some(desktop));
    let (sender, rx) = sync_sender();
    let mut quiet = crate::personal_checkout::QuietPeriod::default();
    for (factory_head, force) in [
        (&head, false),
        (&head, true),
        (&divergent, false),
        (&divergent, true),
        (&divergent, false),
    ] {
        let mut report = waiting_report(path);
        assert!(sync_checkout_with_quiet(
            &client,
            &copy,
            &mut report,
            &sender,
            main_checkout(Some(factory_head)),
            Some(desktop),
            &mut quiet,
            force
        )
        .await
        .unwrap());
        assert_eq!(report.phase, project_sync::TargetPhase::Waiting);
        assert_eq!(report.commit.as_ref(), Some(&local));
        assert_eq!(report.auto_submit_at_ms, None);
        assert!(rx.try_recv().is_err(), "Waiting is not running a transfer");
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
        backend
            .runtime
            .block_on(backend.take_over_local(
                project,
                dir.path().to_str().unwrap().into(),
                desktop,
            ))
            .unwrap();
    }
    let shared = backend.shared.borrow();
    let mut queue = shared.reads.sync.immediate.lock().unwrap();
    assert_eq!(queue.len(), 1);
    assert!(queue.remove(&project));
    assert!(!queue.remove(&project));
}

#[tokio::test]
async fn chat_delivery_skips_quiet_wait_preserves_local_work_and_fetches_locally_after_factory_integration(
) {
    use crate::personal_checkout as checkout;
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("factory");
    let target = temp.path().join("local");
    std::fs::create_dir(&source).unwrap();
    sync_git(&source, &["init", "-b", "main"]);
    std::fs::write(source.join("base.txt"), "Base").unwrap();
    sync_git(&source, &["add", "."]);
    sync_git(&source, &["commit", "-m", "Base"]);
    let source_git = factory_platform::git_path(&source).unwrap().into_owned();
    let target_git = factory_platform::git_path(&target).unwrap().into_owned();
    sync_git(temp.path(), &["clone", "--", &source_git, &target_git]);
    std::fs::write(source.join("chat.txt"), "Completed Chat implementation").unwrap();
    sync_git(&source, &["add", "."]);
    sync_git(&source, &["commit", "-m", "Chat"]);
    let head = sync_git(&source, &["rev-parse", "HEAD"]);
    std::fs::write(target.join("user.txt"), "Preserved local changes").unwrap();
    let path = target.to_str().unwrap();
    let project = ProjectId::new();
    let desktop = RequestId::new();
    let (url, server, _remote, uploads) = native_sync_fixture(project, desktop, None).await;
    let copy = sync_copy(&url, project, &target);
    let client = sync_client(&copy, Some(desktop));
    let (sender, _rx) = sync_sender();
    let mut report = waiting_report(path);
    let view = |head: &str, deliver_chat| project_sync::CheckoutView {
        state: main_checkout(Some(head)),
        local_sources: vec![source.to_string_lossy().into_owned()],
        deliver_chat,
    };
    let mut quiet = checkout::QuietPeriod::default();
    sync_checkout_with_quiet(
        &client,
        &copy,
        &mut report,
        &sender,
        view(&head, false),
        Some(desktop),
        &mut quiet,
        false,
    )
    .await
    .unwrap();
    assert!(report.auto_submit_at_ms.is_some());
    assert_eq!(uploads.load(std::sync::atomic::Ordering::SeqCst), 0);
    sync_checkout_with_quiet(
        &client,
        &copy,
        &mut report,
        &sender,
        view(&head, true),
        Some(desktop),
        &mut quiet,
        false,
    )
    .await
    .unwrap();
    assert_eq!(
        uploads.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "Chat delivery starts without five minutes of silence"
    );
    assert_eq!(
        report.phase,
        project_sync::TargetPhase::Waiting,
        "An uploaded tip alone is not local delivery"
    );
    // The existing Factory integration owns reconciliation, not the desktop.
    sync_git(&source, &["fetch", "--no-tags", "--", &target_git, "HEAD"]);
    sync_git(&source, &["merge", "--no-edit", "FETCH_HEAD"]);
    let integrated = sync_git(&source, &["rev-parse", "HEAD"]);
    sync_checkout_with_quiet(
        &client,
        &copy,
        &mut report,
        &sender,
        view(&integrated, true),
        Some(desktop),
        &mut quiet,
        false,
    )
    .await
    .unwrap();
    assert_eq!(report.phase, project_sync::TargetPhase::Current);
    assert_eq!(report.commit, Some(integrated));
    assert_eq!(
        std::fs::read_to_string(target.join("user.txt")).unwrap(),
        "Preserved local changes"
    );
    assert_eq!(
        std::fs::read_to_string(target.join("chat.txt")).unwrap(),
        "Completed Chat implementation"
    );
    assert_eq!(sync_git(&target, &["branch", "--show-current"]), "main");
    assert!(checkout::changes(path).unwrap().is_none());
    assert_eq!(uploads.load(std::sync::atomic::Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test]
async fn stateless_late_receipt_wakes_due_submission_without_a_file_event() {
    let mut quiet = crate::personal_checkout::QuietPeriod::default();
    let observed = std::time::Instant::now() - Duration::from_secs(301);
    quiet.observe(Some(1), observed);
    let mut report = project_sync::TargetReport {
        auto_submit_at_ms: quiet.deadline_ms(observed, 1000, false),
        phase: project_sync::TargetPhase::LocalChanges,
        ..waiting_report("repo")
    };
    let due = local_copies::submission_wake(&report, &quiet).unwrap();
    assert!(due <= std::time::Instant::now());
    report.auto_submit_at_ms = None;
    report.phase = project_sync::TargetPhase::Waiting;
    assert!(local_copies::submission_wake(&report, &quiet).is_none());
}

#[tokio::test]
async fn dirty_checkout_waits_without_network_or_commits_and_cancels_when_reverted() {
    use crate::personal_checkout as checkout;
    let (dir, head) = checkout_with_base_file();
    let path = dir.path().to_str().unwrap();
    let copy = sync_copy(UNREACHABLE_FACTORY, ProjectId::new(), dir.path());
    let client = sync_client(&copy, None);
    let (sender, rx) = sync_sender();
    let mut report = waiting_report(path);
    let state = || main_checkout(Some(&head));
    let mut quiet = checkout::QuietPeriod::default();
    std::fs::write(dir.path().join("file"), "edit one").unwrap();
    let before = crate::overview::now_ms();
    assert!(sync_checkout_with_quiet(
        &client,
        &copy,
        &mut report,
        &sender,
        state(),
        None,
        &mut quiet,
        false
    )
    .await
    .unwrap());
    assert_eq!(report.phase, project_sync::TargetPhase::LocalChanges);
    assert!((before + 300_000..=crate::overview::now_ms() + 300_000)
        .contains(&report.auto_submit_at_ms.unwrap()));
    // Simulate 299 seconds of silence, then another write to the same file.
    quiet.observe(None, std::time::Instant::now());
    quiet.observe(
        checkout::changes(path).unwrap(),
        std::time::Instant::now() - Duration::from_secs(299),
    );
    std::fs::write(dir.path().join("file"), "edit two").unwrap();
    let before = crate::overview::now_ms();
    assert!(sync_checkout_with_quiet(
        &client,
        &copy,
        &mut report,
        &sender,
        state(),
        None,
        &mut quiet,
        false
    )
    .await
    .unwrap());
    assert!((before + 300_000..=crate::overview::now_ms() + 300_000)
        .contains(&report.auto_submit_at_ms.unwrap()));
    assert_eq!(checkout::current(path).unwrap(), Some(head.clone()));
    std::fs::write(dir.path().join("file"), "base").unwrap();
    assert!(sync_checkout_with_quiet(
        &client,
        &copy,
        &mut report,
        &sender,
        state(),
        None,
        &mut quiet,
        false
    )
    .await
    .unwrap());
    assert_eq!(report.phase, project_sync::TargetPhase::Current);
    assert_eq!(report.auto_submit_at_ms, None);
    assert!(
        rx.try_recv().is_err(),
        "waiting/reverting must not start a syncing operation"
    );
}

#[tokio::test]
async fn manual_takeover_preserves_edits_during_upload_and_restarts_the_quiet_period() {
    use crate::personal_checkout as checkout;
    let (dir, head) = checkout_with_base_file();
    let path = dir.path().to_str().unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, "local edit").unwrap();
    let desktop = RequestId::new();
    let project = ProjectId::new();
    let (server, worker, _remote, uploads) =
        native_sync_fixture(project, desktop, Some(file)).await;
    let copy = sync_copy(&server, project, dir.path());
    let client = sync_client(&copy, Some(desktop));
    let (sender, _rx) = sync_sender();
    let mut report = waiting_report(path);
    let state = || main_checkout(Some(&head));
    let mut quiet = checkout::QuietPeriod::default();
    assert!(sync_checkout_with_quiet(
        &client,
        &copy,
        &mut report,
        &sender,
        state(),
        Some(desktop),
        &mut quiet,
        true
    )
    .await
    .unwrap());
    assert_eq!(uploads.load(std::sync::atomic::Ordering::SeqCst), 1);
    worker.abort();
    let committed = checkout::current(path).unwrap();
    assert_eq!(
        checkout::git(dir.path(), &["show", "HEAD:file"]).unwrap(),
        "local edit"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("file")).unwrap(),
        "edited during upload"
    );
    assert_eq!(report.phase, project_sync::TargetPhase::LocalChanges);
    assert!(report.auto_submit_at_ms.unwrap() > crate::overview::now_ms() + 299_000);
    assert!(sync_checkout_with_quiet(
        &client,
        &copy,
        &mut report,
        &sender,
        state(),
        Some(desktop),
        &mut quiet,
        false
    )
    .await
    .unwrap());
    assert_eq!(checkout::current(path).unwrap(), committed);
}

include!("local_sync_delivery.rs");
