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
    command.workspace_spec.as_mut().unwrap().branch =
        factory_protocol::releases::AGENT_WORKSPACE.into();
    assert_eq!(workspace_base(&command), None);
    command.workspace_spec.as_mut().unwrap().branch = "chat".into();
    command
        .workspace_spec
        .as_mut()
        .unwrap()
        .setup
        .as_mut()
        .unwrap()
        .repository_source = "factory:sync:invalid".into();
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
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let journal =
        crate::journal::Journal::open(&root.join("runner.db"), &url, command.runner_id).unwrap();
    let mut args = Args::parse_from([
        "factory-runner",
        "--id",
        &command.runner_id.to_string(),
        "--name",
        "test",
    ]);
    args.workspace_root = Some(root.clone());
    let mut record = journal.receive(command.clone()).unwrap();
    let reg = RegistrationId::new();
    let result = crate::setup::prepare(
        &journal,
        &mut record,
        &args,
        &crate::startup::Updates::default(),
        Some((&client, reg)),
    )
    .await
    .unwrap();
    let CommandOutput::Workspace { workspace } = result else {
        panic!("{result:?}")
    };
    assert_eq!(workspace.base_commit, oid);
    assert_eq!(tip(&cache, &pin), Some(oid.clone()));
    server.abort();
    git(&cache, &["update-ref", "-d", &pin]).unwrap();
    fetch_workspace_base(&client, command.runner_id, reg, &command, &root)
        .await
        .unwrap();
    assert_eq!(tip(&cache, &pin), Some(oid));
    assert!(tip(&cache, "refs/heads/main").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn manual_and_chat_workspaces_download_missing_base_without_background_sync() {
    use axum::{response::IntoResponse, routing::get, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    let source = root.join("source");
    let oid = checkout(&source);
    git(
        &source,
        &["update-ref", &format!("refs/factory/commits/{oid}"), &oid],
    )
    .unwrap();
    git(
        &source,
        &["commit", "--allow-empty", "-m", "newer personal head"],
    )
    .unwrap();
    let personal_head = tip(&source, "HEAD");
    fs::write(source.join("base"), "personal changes\n").unwrap();
    fs::write(source.join("untracked"), "keep me\n").unwrap();
    let project = ProjectId::new();
    let command = workspace_command(project, &oid);
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let project_spec = wire::Project {
        id: project,
        branch: "main".into(),
        local: vec![],
        legacy: None,
        external: None,
        initialize: false,
        authoritative: true,
        personal: vec![
            "C:/nonexistent/personal".into(),
            "/nonexistent/personal".into(),
        ],
        state: wire::State {
            head: Some(oid.clone()),
            ..Default::default()
        },
    };
    let app = Router::new().route(
        &format!("/v1/runners/{}/project-sync", command.runner_id),
        get(move || {
            let spec = project_spec.clone();
            async move { axum::Json(vec![spec]) }
        }),
    );
    let app =
        crate::native_git_fixture::routes(app, source.clone()).layer(axum::middleware::from_fn(
            move |request: axum::extract::Request, next: axum::middleware::Next| {
                let count = count.clone();
                async move {
                    if request.method() == axum::http::Method::GET
                        && request.uri().path().contains("/git/")
                        && count.fetch_add(1, Ordering::SeqCst) == 0
                    {
                        return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
                    }
                    next.run(request).await
                }
            },
        ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        &"t".repeat(32),
    )
    .unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let registration = RegistrationId::new();
    assert!(
        fetch_workspace_base(&client, command.runner_id, registration, &command, &root)
            .await
            .is_err()
    );
    assert!(tip(&repo(&root, project).unwrap(), &oid).is_none());
    fetch_workspace_base(&client, command.runner_id, registration, &command, &root)
        .await
        .unwrap();
    // The base can be used without syncing a main branch or publishing a
    // readiness receipt. Repeating preparation does not download it again.
    fetch_workspace_base(&client, command.runner_id, registration, &command, &root)
        .await
        .unwrap();
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    let cache = repo(&root, project).unwrap();
    assert_eq!(
        tip(&cache, &format!("refs/factory/commits/{oid}")),
        Some(oid.clone())
    );
    assert!(tip(&cache, APPLIED).is_none());
    assert!(tip(&cache, "refs/heads/main").is_none());
    let journal =
        crate::journal::Journal::open(&root.join("runner.db"), "http://test", command.runner_id)
            .unwrap();
    let output = crate::workspace::prepare(&journal, &command, None, &root);
    let CommandOutput::Workspace { workspace } = output else {
        panic!("Preparation failed: {output:?}")
    };
    assert_eq!(workspace.base_commit, oid);
    assert_eq!(tip(Path::new(&workspace.path), "HEAD"), Some(oid.clone()));
    assert_eq!(tip(&source, "HEAD"), personal_head);
    assert_eq!(
        fs::read(source.join("base")).unwrap(),
        b"personal changes\n"
    );
    assert_eq!(fs::read(source.join("untracked")).unwrap(), b"keep me\n");
    let chat_root = root.join("chat runner root");
    let mut chat = command.clone();
    chat.id = CommandId::new();
    chat.kind = CommandKind::RunAgent;
    chat.workspace_spec.as_mut().unwrap().branch =
        factory_protocol::directs::CHECKOUT_WORKSPACE.into();
    chat.workspace_spec.as_mut().unwrap().setup = None;
    ensure_chat_repository(&client, registration, &journal, &chat, &chat_root)
        .await
        .unwrap();
    let chat_workspace = crate::workspace::chat_workspace(&journal, &chat, &chat_root).unwrap();
    assert!(Path::new(&chat_workspace.path)
        .canonicalize()
        .unwrap()
        .starts_with(&chat_root));
    assert_eq!(tip(Path::new(&chat_workspace.path), "HEAD"), Some(oid));
    assert_eq!(requests.load(Ordering::SeqCst), 3);
    server.abort();
    // An existing Runner main needs no server, personal paths or readiness receipt.
    fs::write(
        Path::new(&chat_workspace.path).join("untracked"),
        "chat changes",
    )
    .unwrap();
    git(
        &repo(&chat_root, project).unwrap(),
        &["update-ref", "-d", "refs/heads/main"],
    )
    .unwrap();
    ensure_chat_repository(&client, registration, &journal, &chat, &chat_root)
        .await
        .unwrap();
    assert_eq!(
        crate::workspace::chat_workspace(&journal, &chat, &chat_root).unwrap(),
        chat_workspace
    );
    assert_eq!(
        fs::read(Path::new(&chat_workspace.path).join("untracked")).unwrap(),
        b"chat changes"
    );
}
