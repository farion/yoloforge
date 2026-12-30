use super::*;

#[test]
fn reviewed_native_fetch_negotiates_diverged_history_without_advancing_main() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("source");
    let base = checkout(&source);
    let receiver = tmp.path().canonicalize().unwrap().join("receiver");
    init(&receiver, &base).unwrap();
    fetch(&receiver, &source, &format!("{base}:refs/heads/main")).unwrap();
    let reviewed = commit_file(&source, "reviewed", "approved change\n");
    git(&source, &["checkout", "-b", "factory-main", &base]).unwrap();
    let factory_head = commit_file(&source, "other", "concurrent change\n");
    for _ in 0..2 {
        fetch(&receiver,&source,&reviewed).unwrap();
        assert_eq!(tip(&receiver, &reviewed), Some(reviewed.clone()));
    }
    assert_eq!(tip(&source, "HEAD"), Some(factory_head));
    assert_eq!(tip(&receiver, "refs/heads/main"), Some(base));
}

#[tokio::test(flavor="multi_thread")]
async fn legacy_factory_main_sync_needs_no_new_tag_or_release_endpoint() {
    use axum::{routing::post,Json,Router};
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    let directory=tempfile::tempdir().unwrap();
    let root=directory.path().canonicalize().unwrap();
    let source=root.join("source");
    let head=checkout(&source);
    let project=ProjectId::new();let runner=RunnerId::new();let registration=RegistrationId::new();
    let cache=repo(&root,project).unwrap();
    init(&cache,&head).unwrap();
    fetch(&cache,&source,&format!("{head}:refs/heads/main")).unwrap();
    git(&cache,&["update-ref",APPLIED,&head]).unwrap();
    let acknowledgements=Arc::new(AtomicUsize::new(0));
    let unexpected=Arc::new(AtomicUsize::new(0));
    let app=Router::new().route(&format!("/v1/runners/{runner}/project-sync/{project}"),post({
        let acknowledgements=acknowledgements.clone();
        move |headers:axum::http::HeaderMap| {
            assert_eq!(headers[factory_protocol::RUNNER_HEADER],registration.to_string());
            acknowledgements.fetch_add(1,Ordering::SeqCst);
            async {Json(())}
        }
    })).fallback({
        let unexpected=unexpected.clone();
        move || {
            unexpected.fetch_add(1,Ordering::SeqCst);
            async {axum::http::StatusCode::NOT_FOUND}
        }
    });
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client=FactoryClient::new(&format!("http://{}",listener.local_addr().unwrap()),
        "legacy-main-test-token-at-least-32-bytes").unwrap();
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
    let spec=wire::Project {id:project,branch:"main".into(),local:vec![],legacy:None,external:None,
        initialize:false,authoritative:true,personal:vec![],
        state:wire::State {head:Some(head.clone()),..Default::default()}};
    project_inner(&client,runner,&root,registration,spec,&root.join("journal")).await.unwrap();
    assert_eq!(acknowledgements.load(Ordering::SeqCst),1);
    assert_eq!(unexpected.load(Ordering::SeqCst),0,"Installing the Factory must not require its new endpoints");
    assert_eq!(tip(&cache, "refs/heads/main").as_ref(), Some(&head));
    assert!(!root.join(".project-main").exists(), "Sync must not create additional Chat copies");
    server.abort();
}

#[tokio::test(flavor="multi_thread")]
async fn tag_only_changes_roundtrip_through_factory_without_an_external_remote() {
    use axum::{routing::get, Json, Router};
    use factory_platform::git_tags as tags;
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    let directory=tempfile::tempdir().unwrap();
    let factory=directory.path().join("factory");
    let laptop=directory.path().join("laptop");
    let other=directory.path().join("other");
    std::fs::create_dir(&factory).unwrap();
    git(&factory,&["init","-b","main"]).unwrap();
    git(&factory,&["-c","user.name=Test","-c","user.email=test@example.invalid",
        "-c","commit.gpgsign=false","commit","--allow-empty","-m","main"]).unwrap();
    let head=tip(&factory,"HEAD").unwrap();
    for target in [&laptop,&other] {
        git_bulk(directory.path(),&["clone","--no-tags","--",
            factory.to_str().unwrap(),target.to_str().unwrap()]).unwrap();
        git(target,&["remote","remove","origin"]).unwrap();
    }
    let runner=RunnerId::new();let registration=RegistrationId::new();let project=ProjectId::new();
    let endpoint=format!("/v1/runners/{runner}/sync/{project}/git-tags");
    let packs=Arc::new(AtomicUsize::new(0));
    let app=Router::new().route(&endpoint,get({
        let factory=factory.clone();let head=head.clone();
        move |headers:axum::http::HeaderMap| {
            assert_eq!(headers[factory_protocol::RUNNER_HEADER],registration.to_string());
            let state=wire::TagState {head:head.clone(),tags:tags::list(&factory,git_bulk).unwrap()};
            async move {Json(state)}
        }
    }).patch({
        let factory=factory.clone();
        move |Json(wanted):Json<tags::Tags>| {
            let present=tags::available(&factory,&wanted,git_bulk);
            tags::publish(&factory,&present,git_bulk).unwrap();
            let missing=tags::additions(&wanted,&present).unwrap();
            async move {Json(missing)}
        }
    }));
    let app=crate::native_git_fixture::routes(app,factory.clone()).layer(axum::middleware::from_fn({
        let packs=packs.clone();
        move |request:axum::extract::Request,next:axum::middleware::Next| {
            let packs=packs.clone();
            async move {
                if request.method()==axum::http::Method::POST && request.uri().path().contains("/git/") {
                    packs.fetch_add(1,Ordering::SeqCst);
                }
                next.run(request).await
            }
        }
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
    let client=FactoryClient::new(&url,"tag-sync-test-token-at-least-32-bytes").unwrap();
    git(&laptop,&["tag","light"]).unwrap();
    client.sync_git_tags(project,Some((runner,registration)),&laptop,git_bulk).await.unwrap();
    client.sync_git_tags(project,Some((runner,registration)),&other,git_bulk).await.unwrap();
    assert_eq!(packs.load(Ordering::SeqCst),0,"Tags whose commit is present need no history transfer");
    git(&laptop,&["-c","user.name=Test","-c","user.email=test@example.invalid",
        "-c","tag.gpgsign=false","tag","-a","annotated","-m","unchanged original tag"]).unwrap();
    client.sync_git_tags(project,Some((runner,registration)),&laptop,git_bulk).await.unwrap();
    client.sync_git_tags(project,Some((runner,registration)),&other,git_bulk).await.unwrap();
    assert_eq!(tags::list(&factory,git_bulk).unwrap(),tags::list(&laptop,git_bulk).unwrap());
    assert_eq!(tags::list(&factory,git_bulk).unwrap(),tags::list(&other,git_bulk).unwrap());
    let transferred=packs.load(Ordering::SeqCst);
    assert!(transferred>=2,"The annotated object travels through native Git in each direction");
    client.sync_git_tags(project,Some((runner,registration)),&other,git_bulk).await.unwrap();
    assert_eq!(packs.load(Ordering::SeqCst),transferred,"An unchanged tag set starts no Git transfer");
    for repo in [&factory,&laptop,&other] {assert_eq!(tip(repo,"HEAD").as_ref(),Some(&head));}
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_recovers_after_factory_endpoint_upgrade_without_a_new_heartbeat_lease() {
    use axum::{routing::get, Json, Router, response::IntoResponse};
    use clap::Parser;
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    let events = Arc::new(AtomicUsize::new(0));
    let reads = Arc::new(AtomicUsize::new(0));
    let (ready, mut resumed) = tokio::sync::mpsc::unbounded_channel();
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let cursor = RequestId::new();
    let app = Router::new()
        .route(&format!("/v1/runners/{runner}/sync-events"), get({
            let events = events.clone();
            move || {
                let attempt = events.fetch_add(1, Ordering::SeqCst);
                async move {
                    if attempt == 0 {
                        return (reqwest::StatusCode::NOT_FOUND, Json(factory_protocol::ApiError {
                            code: factory_protocol::ErrorCode::NotFound, message: "Route not found".into(),
                            request_id: RequestId::new(), current_revision: None,
                        })).into_response();
                    }
                    if attempt > 1 { return std::future::pending().await; }
                    Json(cursor).into_response()
                }
            }
        }))
        .route(&format!("/v1/runners/{runner}/project-sync"), get({
            let reads = reads.clone();
            move |headers: axum::http::HeaderMap| {
                assert_eq!(headers[factory_protocol::RUNNER_HEADER], registration.to_string());
                reads.fetch_add(1, Ordering::SeqCst);
                let _ = ready.send(());
                async { Json(Vec::<wire::Project>::new()) }
            }
        }))
        .route(&format!("/v1/runners/{runner}/checkouts"),get(||async {Json(Vec::<wire::RunnerCheckout>::new())}));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(&format!("http://{}", listener.local_addr().unwrap()), &"t".repeat(32)).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
    let root = tempfile::tempdir().unwrap();
    let mut args = Args::parse_from(["factory-runner", "--id", &runner.to_string(), "--name", "test"]);
    args.workspace_root = Some(root.path().to_owned());
    let journal = root.path().join("unused.sqlite3");
    let (_connection,status)=tokio::sync::watch::channel(None);
    let worker = tokio::spawn(async move { maintain(&client, &args, registration, &journal,status).await; });
    tokio::time::timeout(std::time::Duration::from_secs(8), resumed.recv()).await.unwrap().unwrap();
    assert!(events.load(Ordering::SeqCst) >= 2);
    assert!(!root.path().join("unused.sqlite3").exists(), "Sync recovery needs no command journal or database");
    worker.abort();
    let _ = worker.await;
    server.abort();
}

fn workspace_command(project: ProjectId, oid: &str) -> RunnerCommand {
    let runner = RunnerId::new();
    let stream = StreamId::new();
    serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":stream,"runner_id":runner,
        "ownership_epoch":1,"kind":"prepare_workspace","state":"accepted","created_unix_ms":1,
        "workspace_spec":{"project_id":project,"branch":format!("factory/{stream}"),"base_branch":"main",
            "setup":{"runner_id":runner,"repository_source":format!("{SYNC_REPOSITORY_PREFIX}{oid}"),
                "repository_path":"","service_registration":""}}
    })).unwrap()
}

#[test]
fn workspace_base_is_pinned_and_never_relocates_an_existing_session_or_engineer() {
    let project = ProjectId::new();
    let oid = "a".repeat(40);
    let mut command = workspace_command(project, &oid);
    assert_eq!(workspace_base(&command), Some((project, oid.as_str())));
    command.kind = CommandKind::RunAgent;
    assert_eq!(workspace_base(&command), None);
    command.kind = CommandKind::PrepareWorkspace;
    command.workspace_spec.as_mut().unwrap().branch = factory_protocol::releases::AGENT_WORKSPACE.into();
    assert_eq!(workspace_base(&command), None);
    command.workspace_spec.as_mut().unwrap().branch = "chat".into();
    command.workspace_spec.as_mut().unwrap().setup.as_mut().unwrap().repository_source = "factory:sync:invalid".into();
    assert_eq!(workspace_base(&command), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn reviewer_restores_missing_commit_and_pin_before_workspace_resolution() {
    use clap::Parser;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let source = root.join("source");
    let oid = checkout(&source);
    let pin = format!("refs/factory/commits/{oid}");
    git(&source, &["update-ref", &pin, &oid]).unwrap();
    let project = ProjectId::new();
    let mut command = workspace_command(project, &oid);
    command.kind = CommandKind::RunAgent;
    command.agent_spec = Some(serde_json::from_value(serde_json::json!({
        "role":"reviewer","read_only":true,"prompt":"review","profile":ExecutionProfile::default()
    })).unwrap());
    let cache = repo(&root, project).unwrap();
    init(&cache, &oid).unwrap();
    let app = crate::native_git_fixture::routes(axum::Router::new(), source);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let client = FactoryClient::new(&url, &"t".repeat(32)).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
    let journal = crate::journal::Journal::open(&root.join("runner.db"), &url, command.runner_id).unwrap();
    let mut args = Args::parse_from(["factory-runner","--id",&command.runner_id.to_string(),"--name","test"]);
    args.workspace_root = Some(root.clone());
    let mut record = journal.receive(command.clone()).unwrap();
    let reg = RegistrationId::new();
    let result = crate::setup::prepare(&journal, &mut record, &args, &crate::startup::Updates::default(),
        Some((&client, reg))).await.unwrap();
    let CommandOutput::Workspace { workspace } = result else { panic!("{result:?}") };
    assert_eq!(workspace.base_commit, oid);
    assert_eq!(tip(&cache, &pin), Some(oid.clone()));
    server.abort();
    git(&cache, &["update-ref","-d",&pin]).unwrap();
    fetch_workspace_base(&client, command.runner_id, reg, &command, &root).await.unwrap();
    assert_eq!(tip(&cache, &pin), Some(oid));
    assert!(tip(&cache, "refs/heads/main").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn manual_and_chat_workspaces_download_missing_base_without_background_sync() {
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    use axum::{routing::get, Router, response::IntoResponse};
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    let source = root.join("source");
    let oid = checkout(&source);
    git(&source, &["update-ref", &format!("refs/factory/commits/{oid}"), &oid]).unwrap();
    git(&source, &["commit", "--allow-empty", "-m", "newer personal head"]).unwrap();
    let personal_head = tip(&source, "HEAD");
    fs::write(source.join("base"), "personal changes\n").unwrap();
    fs::write(source.join("untracked"), "keep me\n").unwrap();
    let project = ProjectId::new();
    let command = workspace_command(project, &oid);
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let project_spec = wire::Project {
        id: project, branch: "main".into(), local: vec![], legacy: None, external: None,
        initialize: false, authoritative: true,
        personal: vec!["C:/nonexistent/personal".into(), "/nonexistent/personal".into()],
        state: wire::State { head: Some(oid.clone()), ..Default::default() },
    };
    let app = Router::new().route(
        &format!("/v1/runners/{}/project-sync", command.runner_id),
        get(move || { let spec = project_spec.clone(); async move { axum::Json(vec![spec]) } }),
    );
    let app=crate::native_git_fixture::routes(app,source.clone()).layer(axum::middleware::from_fn(
        move |request:axum::extract::Request,next:axum::middleware::Next| {
            let count=count.clone();
            async move {
                if request.method()==axum::http::Method::GET && request.uri().path().contains("/git/")
                    && count.fetch_add(1,Ordering::SeqCst)==0 {
                    return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                next.run(request).await
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(&format!("http://{}", listener.local_addr().unwrap()), &"t".repeat(32)).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
    let registration = RegistrationId::new();
    assert!(fetch_workspace_base(&client, command.runner_id, registration, &command, &root).await.is_err());
    assert!(tip(&repo(&root, project).unwrap(), &oid).is_none());
    fetch_workspace_base(&client, command.runner_id, registration, &command, &root).await.unwrap();
    // The base can be used without syncing a main branch or publishing a
    // readiness receipt. Repeating preparation does not download it again.
    fetch_workspace_base(&client, command.runner_id, registration, &command, &root).await.unwrap();
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    let cache = repo(&root, project).unwrap();
    assert_eq!(tip(&cache, &format!("refs/factory/commits/{oid}")), Some(oid.clone()));
    assert!(tip(&cache, APPLIED).is_none());
    assert!(tip(&cache, "refs/heads/main").is_none());
    let journal = crate::journal::Journal::open(&root.join("runner.db"), "http://test", command.runner_id).unwrap();
    let output = crate::workspace::prepare(&journal, &command, None, &root);
    let CommandOutput::Workspace { workspace } = output else {panic!("Preparation failed: {output:?}")};
    assert_eq!(workspace.base_commit, oid);
    assert_eq!(tip(Path::new(&workspace.path), "HEAD"), Some(oid.clone()));
    assert_eq!(tip(&source, "HEAD"), personal_head);
    assert_eq!(fs::read(source.join("base")).unwrap(), b"personal changes\n");
    assert_eq!(fs::read(source.join("untracked")).unwrap(), b"keep me\n");
    let chat_root = root.join("chat runner root");
    let mut chat = command.clone();
    chat.id = CommandId::new();
    chat.kind = CommandKind::RunAgent;
    chat.workspace_spec.as_mut().unwrap().branch = factory_protocol::directs::CHECKOUT_WORKSPACE.into();
    chat.workspace_spec.as_mut().unwrap().setup = None;
    ensure_chat_repository(&client, registration, &journal, &chat, &chat_root).await.unwrap();
    let chat_workspace = crate::workspace::chat_workspace(&journal, &chat, &chat_root).unwrap();
    assert!(Path::new(&chat_workspace.path).canonicalize().unwrap().starts_with(&chat_root));
    assert_eq!(tip(Path::new(&chat_workspace.path), "HEAD"), Some(oid));
    assert_eq!(requests.load(Ordering::SeqCst), 3);
    server.abort();
    // An existing Runner main needs no server, personal paths or readiness receipt.
    fs::write(Path::new(&chat_workspace.path).join("untracked"), "chat changes").unwrap();
    git(&repo(&chat_root, project).unwrap(), &["update-ref", "-d", "refs/heads/main"]).unwrap();
    ensure_chat_repository(&client, registration, &journal, &chat, &chat_root).await.unwrap();
    assert_eq!(crate::workspace::chat_workspace(&journal, &chat, &chat_root).unwrap(), chat_workspace);
    assert_eq!(fs::read(Path::new(&chat_workspace.path).join("untracked")).unwrap(), b"chat changes");
}

fn checkout(path: &Path) -> String {
    fs::create_dir(path).unwrap();
    git(path, &["init", "-b", "main"]).unwrap();
    git(path, &["config", "user.name", "Test"]).unwrap();
    git(path, &["config", "user.email", "test@example.com"]).unwrap();
    fs::write(path.join("base"), "base\n").unwrap();
    git(path, &["add", "base"]).unwrap();
    git(path, &["commit", "-m", "base"]).unwrap();
    tip(path, "HEAD").unwrap()
}

fn commit_file(path: &Path, name: &str, content: &str) -> String {
    fs::write(path.join(name), content).unwrap();
    git(path, &["add", "--", name]).unwrap();
    git(path, &["commit", "-m", name]).unwrap();
    tip(path, "HEAD").unwrap()
}

#[test]
fn path_verification_accepts_a_moved_dirty_checkout_without_writing_it() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let old = root.join("old");
    let moved = root.join("moved");
    let managed = root.join("runner");
    fs::create_dir(&managed).unwrap();
    let base = checkout(&old);
    fs::write(old.join("base"), "not committed\n").unwrap();
    fs::rename(&old, &moved).unwrap();

    verify_personal_path(moved.to_str().unwrap(), &base, &managed).unwrap();
    assert!(verify_personal_path(old.to_str().unwrap(), &base, &managed).is_err());
    assert!(verify_personal_path(moved.to_str().unwrap(), &base, &root).is_err());
    assert!(verify_personal_path(moved.to_str().unwrap(), &"f".repeat(40), &managed).is_err());
    assert_eq!(tip(&moved, "refs/heads/main").as_deref(), Some(base.as_str()));
    assert_eq!(git(&moved, &["show", ":base"]).unwrap(), "base");
    assert_eq!(fs::read(moved.join("base")).unwrap(), b"not committed\n");
    assert!(tip(&moved, "refs/remotes/factory/main").is_none());
}

#[test]
fn personal_tracking_updates_only_the_factory_ref_and_rejects_an_unrelated_checkout() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let personal = root.join("personal");
    let base = checkout(&personal);
    let upstream = root.join(if cfg!(windows) {"upstream; repo"} else {"upstream: repo"});
    git_bulk(&root, &["clone", "--", &git_path(&personal).unwrap(), &git_path(&upstream).unwrap()]).unwrap();
    git(&upstream, &["config", "user.name", "Test"]).unwrap();
    git(&upstream, &["config", "user.email", "test@example.com"]).unwrap();
    let confirmed = commit_file(&upstream, "confirmed", "factory\n");
    let local = commit_file(&personal, "local", "private\n");
    fs::write(personal.join("base"), "staged\n").unwrap();
    git(&personal, &["add", "base"]).unwrap();
    fs::write(personal.join("base"), "draft\n").unwrap();
    update_personal_tracking(personal.to_str().unwrap(), &upstream, "main", &confirmed).unwrap();
    assert_eq!(tip(&personal, "refs/remotes/factory/main"), Some(confirmed.clone()));
    assert_eq!(tip(&personal, "HEAD"), Some(local));
    assert_eq!(git(&personal, &["show", ":base"]).unwrap(), "staged");
    assert_eq!(fs::read(personal.join("base")).unwrap(), b"draft\n");
    let other = root.join("other");
    checkout(&other);
    git(&other, &["checkout", "--orphan", "unrelated"]).unwrap();
    git(&other, &["commit", "-m", "different root"]).unwrap();
    assert_ne!(tip(&other, "HEAD"), Some(base));
    assert!(update_personal_tracking(other.to_str().unwrap(), &upstream, "main", &confirmed).is_err());
    assert!(tip(&other, "refs/remotes/factory/main").is_none());
    assert!(git(&other,&["cat-file","-e",&confirmed]).is_err());
    assert!(!other.join(".git/objects/info/alternates").exists());
    assert!(!include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/src/project_sync.rs"))
        .split("fn update_personal_tracking(").nth(1).unwrap().split("async fn with_activity").next().unwrap()
        .contains("tempfile::"));
}

#[test]
fn sync_project_folder_diagnostics_distinguish_missing_plain_and_nested_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Projekt mit Leerzeichen");
    let raw = path.to_str().unwrap();
    assert!(format!("{:#}", local_path(raw).unwrap_err()).contains("Ordner fehlt auf dem Runner"));
    fs::create_dir(&path).unwrap();
    assert!(format!("{:#}", local_path(raw).unwrap_err()).contains("Git erkennt keinen Checkout"));
    fs::remove_dir(&path).unwrap();
    checkout(&path);
    assert_eq!(local_path(raw).unwrap(), path.canonicalize().unwrap());
    let nested = path.join("unterordner");
    fs::create_dir(&nested).unwrap();
    assert!(format!("{:#}", local_path(nested.to_str().unwrap()).unwrap_err()).contains("Checkout-Hauptordner"));
}

#[test]
fn sync_updates_checked_out_main_but_preserves_feature_branches_and_dirty_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let local = root.join("local");
    let base = checkout(&local);
    let upstream = root.join("upstream");
    git_bulk(&root, &["clone", "--", &git_path(&local).unwrap(), &git_path(&upstream).unwrap()]).unwrap();
    git(&upstream, &["config", "user.name", "Test"]).unwrap();
    git(&upstream, &["config", "user.email", "test@example.com"]).unwrap();
    let head = commit_file(&upstream, "reviewer", "formatted\n");
    fs::write(local.join("base"), "uncommitted\n").unwrap();
    assert!(align(&local, &upstream, "main", &head, None).is_err());
    assert_eq!(tip(&local, "HEAD").unwrap(), base);
    assert_eq!(fs::read_to_string(local.join("base")).unwrap(), "uncommitted\n");
    fs::write(local.join("base"), "base\n").unwrap();
    align(&local, &upstream, "main", &head, None).unwrap();
    assert_eq!(tip(&local, "HEAD").unwrap(), head);
    assert_eq!(fs::read_to_string(local.join("reviewer")).unwrap(), "formatted\n");
    fs::write(local.join("notes.txt"), "untracked draft\n").unwrap();
    align(&local, &upstream, "main", &head, None).unwrap();
    assert_eq!(fs::read_to_string(local.join("notes.txt")).unwrap(), "untracked draft\n");
    fs::write(local.join("reviewer"), "old or locally edited representation\n").unwrap();
    assert!(align(&local, &upstream, "main", &head, None).is_err(),
        "Matching refs alone do not prove that the local checkout reflects main");
    fs::write(local.join("reviewer"), "formatted\n").unwrap();
    git(&local, &["checkout", "-b", "feature"]).unwrap();
    fs::write(local.join("base"), "feature draft\n").unwrap();
    let next = commit_file(&upstream, "next", "next\n");
    align(&local, &upstream, "main", &next, None).unwrap();
    assert_eq!(tip(&local, "refs/heads/main").unwrap(), next);
    assert_eq!(tip(&local, "HEAD").unwrap(), head);
    assert_eq!(git(&local, &["symbolic-ref", "--short", "HEAD"]).unwrap(), "feature");
    assert_eq!(fs::read_to_string(local.join("base")).unwrap(), "feature draft\n");
    assert!(!local.join("next").exists());
    let legacy = root.join("legacy.git");
    git_bulk(&root, &["clone", "--bare", "--", &git_path(&local).unwrap(), &git_path(&legacy).unwrap()]).unwrap();
    let linked = root.join("linked-main");
    git_bulk(&legacy, &["worktree", "add", &git_path(&linked).unwrap(), "main"]).unwrap();
    let latest = commit_file(&upstream, "latest", "latest\n");
    align(&legacy, &upstream, "main", &latest, None).unwrap();
    assert_eq!(tip(&legacy, "refs/heads/main").unwrap(), latest);
    assert_eq!(tip(&linked, "HEAD").unwrap(), latest);
    assert_eq!(fs::read_to_string(linked.join("latest")).unwrap(), "latest\n");
    assert!(git(&linked, &["status", "--porcelain"]).unwrap().is_empty(),
        "Updating a bare legacy ref must not leave a checked-out main with a stale index");
    // Even ignored incoming paths must never be overwritten.
    fs::write(legacy.join("info/exclude"), "incoming\n").unwrap();
    fs::write(linked.join("incoming"), "ignored local data\n").unwrap();
    let obstructed = commit_file(&upstream, "incoming", "remote data\n");
    assert!(align(&legacy, &upstream, "main", &obstructed, None).is_err());
    assert_eq!(tip(&linked, "HEAD").unwrap(), latest);
    assert_eq!(fs::read_to_string(linked.join("incoming")).unwrap(), "ignored local data\n");
}

#[test]
fn sync_cache_retains_displaced_commits_without_duplicate_backup_writes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let local = root.join("local");
    let base = checkout(&local);
    let head = commit_file(&local, "next", "new shared main\n");
    for already_pinned in [false, true] {
        let cache = root.join(format!("cache-{already_pinned}"));
        #[cfg(windows)]
        let cache = {
            let mut path = cache;
            while path.as_os_str().len() < 210 {
                path.push("runner-private-project-cache");
            }
            path
        };
        init(&cache, &head).unwrap();
        fetch(&cache, &local, &format!("{head}:refs/heads/main")).unwrap();
        git(&cache, &["update-ref", "refs/heads/main", &base]).unwrap();
        git(&cache, &["update-ref", APPLIED, &base]).unwrap();
        pin_sync_commit(&cache, &head).unwrap();
        let pin = format!("refs/factory/commits/{base}");
        let pin_lock = cache.join(format!("{pin}.lock"));
        if already_pinned {
            pin_sync_commit(&cache, &base).unwrap();
            fs::write(&pin_lock, format!("{base}\n")).unwrap();
        }
        // Reproduce the interrupted old backup write. Neither stale nor
        // active locks on that obsolete duplicate may gate canonical sync.
        let backup = cache.join(format!("refs/yoloforge/sync-backups/{base}"));
        let backup_lock = backup.with_extension("lock");
        fs::create_dir_all(backup_lock.parent().unwrap()).unwrap();
        fs::write(&backup_lock, format!("{base}\n")).unwrap();
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        let active_lock = options.open(&backup_lock).unwrap();
        align_cache(&cache, "main", &head, Some(&base), Some(&base), None).unwrap();
        align_cache(&cache, "main", &head, Some(&head), Some(&head), None).unwrap();
        assert_eq!(tip(&cache, "refs/heads/main").as_ref(), Some(&head));
        assert_eq!(tip(&cache, APPLIED).as_ref(), Some(&head));
        assert_eq!(tip(&cache, &pin).as_ref(), Some(&base), "Displaced commits remain retained");
        drop(active_lock);
        assert_eq!(fs::read_to_string(&backup_lock).unwrap(), format!("{base}\n"));
        assert!(!backup.exists(), "No redundant backup reference is created");
        if already_pinned {
            assert_eq!(fs::read_to_string(&pin_lock).unwrap(), format!("{base}\n"),
                "An existing immutable pin is never rewritten or its lock deleted");
        }
    }
}

#[test]
fn sync_cache_never_silently_rewinds_an_unmerged_or_concurrently_published_main() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let local = root.join("local");
    let base = checkout(&local);
    let head = commit_file(&local, "published", "keep me\n");
    let cache = root.join("cache");
    init(&cache, &head).unwrap();
    fetch(&cache, &local, &format!("{head}:refs/heads/main")).unwrap();
    git(&cache, &["update-ref", APPLIED, &base]).unwrap();
    assert!(align_cache(&cache, "main", &base, Some(&head), Some(&base), None).is_err());
    assert_eq!(tip(&cache, "refs/heads/main").unwrap(), head);
    assert!(align_cache(&cache, "main", &head, Some(&base), Some(&base), None).is_err(),
        "CAS must reject a publication that raced the sync pass");
    assert_eq!(tip(&cache, "refs/heads/main").unwrap(), head);
    assert_eq!(tip(&cache, APPLIED).unwrap(), base);
    align_cache(&cache, "main", &head, Some(&head), Some(&base), None).unwrap();
    assert_eq!(tip(&cache, APPLIED).unwrap(), head);
}

#[cfg(windows)]
#[test]
fn reviewed_native_fetch_reads_parent_objects_from_long_windows_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let mut source = fs::canonicalize(tmp.path()).unwrap();
    while source.as_os_str().len() < 210 {
        source.push("runner-project-sync-cache");
    }
    fs::create_dir_all(&source).unwrap();
    let source = fs::canonicalize(source).unwrap();
    let base = seed(&source).unwrap();
    let tree = git(&source, &["rev-parse", &format!("{base}^{{tree}}")]).unwrap();
    let head = git_env(&source, &["commit-tree", &tree, "-p", &base, "-m", "Reviewed snapshot"], &[
        ("GIT_AUTHOR_NAME", "Test"), ("GIT_AUTHOR_EMAIL", "test@example.com"),
        ("GIT_COMMITTER_NAME", "Test"), ("GIT_COMMITTER_EMAIL", "test@example.com"),
    ]).unwrap();
    git(&source, &["update-ref", "refs/heads/main", &head]).unwrap();
    let destination = fs::canonicalize(tmp.path()).unwrap().join("received");
    init(&destination, &head).unwrap();
    fetch(&destination,&source,&head).unwrap();
    assert_eq!(git(&destination, &["rev-parse", &format!("{head}^")]).unwrap(), base);
    git(&destination, &["cat-file", "-e", &format!("{base}^{{commit}}")]).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn two_runners_converge_on_confirmed_cache_without_mutating_local_checkouts() {
    use factory_protocol::*;
    use std::time::Duration;
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let a_path = root.join("a");
    let base = checkout(&a_path);
    let b_path = root.join("b");
    git_bulk(&root, &["clone", "--", &git_path(&a_path).unwrap(), &git_path(&b_path).unwrap()]).unwrap();
    git(&b_path, &["config", "user.name", "Test"]).unwrap();
    git(&b_path, &["config", "user.email", "test@example.com"]).unwrap();
    let store = factoryd::store::Store::open_test(&root.join("server.db")).unwrap();
    let mut p = store.create_project(CreateProject {
        request_id: RequestId::new(), name: "All runner mains".into(), key: None, logo: None,
        repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    let token = "test-runner-main-sync-token-at-least-32-characters";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(&format!("http://{}", listener.local_addr().unwrap()), token).unwrap();
    let app = factoryd::router(token, store.clone());
    let server = tokio::spawn(async move {
        axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await.unwrap();
    });
    let registration = |name: &str| RegisterRunner {
        id: RunnerId::new(), instance_id: InstanceId::new(), name: name.into(),
        location: RunnerLocation::Local, version: env!("CARGO_PKG_VERSION").into(),
        capabilities: crate::registration_capabilities(false).into_iter()
            .chain([factory_protocol::project_checks::CAPABILITY.into()]).collect(),
        opencode: OpenCodeStatus::Ready { version: "test".into() },
    };
    let a = registration("Runner A");
    let b = registration("Runner B");
    let a_reg = client.register(&a).await.unwrap().registration_id;
    let b_reg = client.register(&b).await.unwrap().registration_id;
    // Model real online runners even when fixture Git/pack I/O is slow.
    let heartbeats = {
        let client = client.clone();
        let registrations = [(a.id, a_reg), (b.id, b_reg)];
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(10));
            loop {
                interval.tick().await;
                for (id, registration_id) in registrations {
                    let _ = client.heartbeat(id, &Heartbeat {
                         issues: None,
                         claude_catalog: None,
                         claude_usage: None,
                        resources: None,
                        registration_id, opencode: OpenCodeStatus::Ready { version: "test".into() },
                    }).await;
                }
            }
        })
    };
    for (runner_id, path) in [(a.id, &a_path), (b.id, &b_path)] {
        p = store.set_project_mirror(p.id, SetProjectMirror {
            request_id: RequestId::new(), expected_revision: p.revision, runner_id,
            path: git_path(path).unwrap().into_owned(),
        }).unwrap();
    }
    let a_root = root.join("a-workspaces");
    let b_root = root.join("b-workspaces");
    fs::create_dir(&a_root).unwrap();
    fs::create_dir(&b_root).unwrap();
    for (runner, workspace) in [(a.id, &a_root), (b.id, &b_root)] {
        crate::journal::Journal::open(&workspace.join("runner.db"), client.base_url(), runner).unwrap();
    }
    let spec = client.sync_projects(a.id, a_reg).await.unwrap().remove(0);
    project(&client, a.id, &a_root, a_reg, spec, &a_root.join("runner.db")).await.unwrap();
    let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
    project(&client, b.id, &b_root, b_reg, spec, &b_root.join("runner.db")).await.unwrap();
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            match client.sync_projects(a.id, a_reg).await {
                Ok(projects) if projects[0].state.head.is_some() => break,
                Ok(_) | Err(factory_protocol::client::ClientError::Transport(_)) => {}
                Err(error) => panic!("Bootstrap sync failed: {error}"),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }).await.unwrap();
    for (runner, reg, workspace) in [(a.id, a_reg, &a_root), (b.id, b_reg, &b_root)] {
        let spec = client.sync_projects(runner, reg).await.unwrap().remove(0);
        project(&client, runner, workspace, reg, spec, &workspace.join("runner.db")).await.unwrap();
    }
    let status = async |id| {
        client.desktop_presence().await.unwrap().runners.into_iter().find(|r| r.id == id)
            .unwrap().project_sync.unwrap()
    };
    let current = wire::RunnerStatus { projects: 1, behind: 0, blocked: 0, syncing: false };
    assert_eq!(status(a.id).await, current);
    assert_eq!(status(b.id).await, current);
    let presence = client.desktop_presence().await.unwrap();
    let evidence = &presence.runners.iter().find(|r| r.id == b.id).unwrap().project_sync_status[&p.id];
    assert!(evidence.confirmed && !evidence.repair_pending);
    assert_eq!(evidence.applied.as_deref(), Some(base.as_str()));
    let published = commit_file(&a_path, "reviewer", "approved in green\n");
    assert!(confirm_commit(&client,a.id,&a_root,a_reg,p.id,&published,Some(&a_path),
        &a_root.join("runner.db")).await.is_err(),
        "Cache offers cannot bypass explicit project integration after bootstrap");
    client.push_git_objects(p.id,None,&a_path,std::slice::from_ref(&published)).await.unwrap();
    client.submit_git_integration(&format!("/v1/projects/{}/integrations",p.id),None,
        &wire::PersonalSubmission {oid:published.clone(),runner:Some(a.id),desktop:None}).await.unwrap();
    store.integration_tick().unwrap();
    let validation=client.next_project_check(a.id,a_reg).await.unwrap().expect("integration validation job");
    assert!(client.update_project_check(a.id,a_reg,validation.id,
        &factory_protocol::project_checks::Update {exit_code:Some(0),..Default::default()}).await.unwrap());
    store.integration_tick().unwrap();
    confirm_commit(&client,a.id,&a_root,a_reg,p.id,&published,None,&a_root.join("runner.db")).await.unwrap();
    let behind = wire::RunnerStatus { behind: 1, ..current };
    assert_eq!(status(a.id).await, current);
    assert_eq!(status(b.id).await, behind);
    let activity = wire::Activity { attempt: RequestId::new(), oid: published.clone(), active: true };
    assert!(client.sync_activity(b.id, a_reg, p.id, &activity).await.is_err(), "Stale registration must not report activity");
    client.sync_activity(b.id, b_reg, p.id, &activity).await.unwrap();
    assert_eq!(status(b.id).await, wire::RunnerStatus { syncing: true, ..behind });
    client.sync_activity(b.id, b_reg, p.id, &wire::Activity { active: false, ..activity }).await.unwrap();
    assert_eq!(status(b.id).await, behind);
    assert!(confirm_commit(&client, a.id, &a_root, a_reg, p.id, &"f".repeat(40), None, &a_root.join("runner.db")).await.is_err(),
        "A private or absent commit cannot be called published just because the cache is ready");
    fs::write(b_path.join("base"), "draft\n").unwrap();
    let notes = b_path.join("notes.txt");
    fs::write(&notes, "untracked draft\n").unwrap();
    let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
    project(&client,b.id,&b_root,b_reg,spec,&b_root.join("runner.db")).await.unwrap();
    assert_eq!(status(b.id).await,current,
        "Dirty local sources do not block readiness of the authoritative private cache");
    assert_eq!(tip(&b_path, "HEAD").unwrap(), base);
    assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(), "draft\n");
    let cache = repo(&b_root, p.id).unwrap();
    let pinned = format!("refs/factory/commits/{published}");
    assert_eq!(tip(&cache,&pinned).as_deref(),Some(published.as_str()));
    // A missing private-cache pin is retried without altering local files.
    git(&cache, &["update-ref", "-d", &pinned]).unwrap();
    let lock = cache.join(format!("{pinned}.lock"));
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    fs::write(&lock, "").unwrap();
    let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
    assert!(project(&client, b.id, &b_root, b_reg, spec, &b_root.join("runner.db")).await.unwrap_err().to_string().contains("Git-Cache"));
    let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
    assert_eq!(status(b.id).await.blocked,1);
    assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(), "draft\n");
    fs::remove_file(lock).unwrap();
    project(&client, b.id, &b_root, b_reg, spec, &b_root.join("runner.db")).await.unwrap();
    assert_eq!(tip(&b_path, "HEAD").unwrap(), base);
    assert_eq!(tip(&cache, &pinned).as_deref(), Some(published.as_str()));
    let recovered = client.sync_projects(b.id, b_reg).await.unwrap().remove(0).state;
    assert!(recovered.blocked.is_empty() && recovered.repairs.is_empty());
    assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(), "draft\n");
    for _ in 0..2 {
        let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
        project(&client, b.id, &b_root, b_reg, spec, &b_root.join("runner.db")).await.unwrap();
        assert_eq!(status(b.id).await, current);
    }
    assert_eq!(fs::read_to_string(&notes).unwrap(), "untracked draft\n");
    assert!(client.sync_ack(b.id,p.id,&wire::Input {registration:b_reg,source:String::new(),
        oid:base.clone(),error:None}).await.is_err(),"Old cache receipts remain fenced");
    assert_eq!(status(b.id).await, current);

    // Local commits are not silently offered, merged or reset by cache sync.
    let left = commit_file(&a_path, "left", "a\n");
    let right = commit_file(&b_path, "right", "b\n");
    for (runner, reg, workspace) in [(a.id, a_reg, &a_root), (b.id, b_reg, &b_root),
        (a.id, a_reg, &a_root)] {
        let spec = client.sync_projects(runner, reg).await.unwrap().remove(0);
        project(&client, runner, workspace, reg, spec, &workspace.join("runner.db")).await.unwrap();
    }
    let state=client.sync_projects(a.id,a_reg).await.unwrap().remove(0).state;
    assert_eq!(state.head.as_deref(),Some(published.as_str()));
    assert!(state.conflict.is_empty() && state.blocked.is_empty());
    assert_eq!(tip(&a_path,"HEAD").unwrap(),left);
    assert_eq!(tip(&b_path, "HEAD").unwrap(), right);
    assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(),"draft\n");
    for workspace in [&a_root,&b_root] {
        assert_eq!(tip(&repo(workspace,p.id).unwrap(),APPLIED).as_deref(),Some(published.as_str()));
    }
    let legacy = root.join("private-publication");
    git_bulk(&root, &["clone", "--", &git_path(&a_path).unwrap(), &git_path(&legacy).unwrap()]).unwrap();
    git(&legacy, &["config", "user.name", "Test"]).unwrap();
    git(&legacy, &["config", "user.email", "test@example.com"]).unwrap();
    let private = commit_file(&legacy, "legacy-result", "not in any configured source\n");
    assert!(confirm_commit(&client,a.id,&a_root,a_reg,p.id,&private,Some(&legacy),
        &a_root.join("runner.db")).await.is_err(),"Private publications require explicit integration too");
    let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
    project(&client, b.id, &b_root, b_reg, spec, &b_root.join("runner.db")).await.unwrap();
    assert_eq!(tip(&a_path, "HEAD").unwrap(), left);
    assert_eq!(tip(&b_path, "HEAD").unwrap(), right);
    heartbeats.abort();
    server.abort();
}
