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
        fetch(&receiver, &source, &reviewed).unwrap();
        assert_eq!(tip(&receiver, &reviewed), Some(reviewed.clone()));
    }
    assert_eq!(tip(&source, "HEAD"), Some(factory_head));
    assert_eq!(tip(&receiver, "refs/heads/main"), Some(base));
}

#[tokio::test(flavor = "multi_thread")]
async fn legacy_factory_main_sync_needs_no_new_tag_or_release_endpoint() {
    use axum::{routing::post, Json, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let source = root.join("source");
    let head = checkout(&source);
    let project = ProjectId::new();
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let cache = repo(&root, project).unwrap();
    init(&cache, &head).unwrap();
    fetch(&cache, &source, &format!("{head}:refs/heads/main")).unwrap();
    git(&cache, &["update-ref", APPLIED, &head]).unwrap();
    let acknowledgements = Arc::new(AtomicUsize::new(0));
    let unexpected = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            &format!("/v1/runners/{runner}/project-sync/{project}"),
            post({
                let acknowledgements = acknowledgements.clone();
                move |headers: axum::http::HeaderMap| {
                    assert_eq!(
                        headers[factory_protocol::RUNNER_HEADER],
                        registration.to_string()
                    );
                    acknowledgements.fetch_add(1, Ordering::SeqCst);
                    async { Json(()) }
                }
            }),
        )
        .fallback({
            let unexpected = unexpected.clone();
            move || {
                unexpected.fetch_add(1, Ordering::SeqCst);
                async { axum::http::StatusCode::NOT_FOUND }
            }
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        "legacy-main-test-token-at-least-32-bytes",
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let spec = wire::Project {
        id: project,
        branch: "main".into(),
        local: vec![],
        legacy: None,
        external: None,
        initialize: false,
        authoritative: true,
        personal: vec![],
        state: wire::State {
            head: Some(head.clone()),
            ..Default::default()
        },
    };
    project_inner(
        &client,
        runner,
        &root,
        registration,
        spec,
        &root.join("journal"),
    )
    .await
    .unwrap();
    assert_eq!(acknowledgements.load(Ordering::SeqCst), 1);
    assert_eq!(
        unexpected.load(Ordering::SeqCst),
        0,
        "Installing the Factory must not require its new endpoints"
    );
    assert_eq!(tip(&cache, "refs/heads/main").as_ref(), Some(&head));
    assert!(
        !root.join(".project-main").exists(),
        "Sync must not create additional Chat copies"
    );
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn tag_only_changes_roundtrip_through_factory_without_an_external_remote() {
    use axum::{routing::get, Json, Router};
    use factory_platform::git_tags as tags;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let directory = tempfile::tempdir().unwrap();
    let factory = directory.path().join("factory");
    let laptop = directory.path().join("laptop");
    let other = directory.path().join("other");
    std::fs::create_dir(&factory).unwrap();
    git(&factory, &["init", "-b", "main"]).unwrap();
    git(
        &factory,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-m",
            "main",
        ],
    )
    .unwrap();
    let head = tip(&factory, "HEAD").unwrap();
    for target in [&laptop, &other] {
        git_bulk(
            directory.path(),
            &[
                "clone",
                "--no-tags",
                "--",
                factory.to_str().unwrap(),
                target.to_str().unwrap(),
            ],
        )
        .unwrap();
        git(target, &["remote", "remove", "origin"]).unwrap();
    }
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let project = ProjectId::new();
    let endpoint = format!("/v1/runners/{runner}/sync/{project}/git-tags");
    let packs = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        &endpoint,
        get({
            let factory = factory.clone();
            let head = head.clone();
            move |headers: axum::http::HeaderMap| {
                assert_eq!(
                    headers[factory_protocol::RUNNER_HEADER],
                    registration.to_string()
                );
                let state = wire::TagState {
                    head: head.clone(),
                    tags: tags::list(&factory, git_bulk).unwrap(),
                };
                async move { Json(state) }
            }
        })
        .patch({
            let factory = factory.clone();
            move |Json(wanted): Json<tags::Tags>| {
                let present = tags::available(&factory, &wanted, git_bulk);
                tags::publish(&factory, &present, git_bulk).unwrap();
                let missing = tags::additions(&wanted, &present).unwrap();
                async move { Json(missing) }
            }
        }),
    );
    let app =
        crate::native_git_fixture::routes(app, factory.clone()).layer(axum::middleware::from_fn({
            let packs = packs.clone();
            move |request: axum::extract::Request, next: axum::middleware::Next| {
                let packs = packs.clone();
                async move {
                    if request.method() == axum::http::Method::POST
                        && request.uri().path().contains("/git/")
                    {
                        packs.fetch_add(1, Ordering::SeqCst);
                    }
                    next.run(request).await
                }
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = FactoryClient::new(&url, "tag-sync-test-token-at-least-32-bytes").unwrap();
    git(&laptop, &["tag", "light"]).unwrap();
    client
        .sync_git_tags(project, Some((runner, registration)), &laptop, git_bulk)
        .await
        .unwrap();
    client
        .sync_git_tags(project, Some((runner, registration)), &other, git_bulk)
        .await
        .unwrap();
    assert_eq!(
        packs.load(Ordering::SeqCst),
        0,
        "Tags whose commit is present need no history transfer"
    );
    git(
        &laptop,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "tag.gpgsign=false",
            "tag",
            "-a",
            "annotated",
            "-m",
            "unchanged original tag",
        ],
    )
    .unwrap();
    client
        .sync_git_tags(project, Some((runner, registration)), &laptop, git_bulk)
        .await
        .unwrap();
    client
        .sync_git_tags(project, Some((runner, registration)), &other, git_bulk)
        .await
        .unwrap();
    assert_eq!(
        tags::list(&factory, git_bulk).unwrap(),
        tags::list(&laptop, git_bulk).unwrap()
    );
    assert_eq!(
        tags::list(&factory, git_bulk).unwrap(),
        tags::list(&other, git_bulk).unwrap()
    );
    let transferred = packs.load(Ordering::SeqCst);
    assert!(
        transferred >= 2,
        "The annotated object travels through native Git in each direction"
    );
    client
        .sync_git_tags(project, Some((runner, registration)), &other, git_bulk)
        .await
        .unwrap();
    assert_eq!(
        packs.load(Ordering::SeqCst),
        transferred,
        "An unchanged tag set starts no Git transfer"
    );
    for repo in [&factory, &laptop, &other] {
        assert_eq!(tip(repo, "HEAD").as_ref(), Some(&head));
    }
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_recovers_after_factory_endpoint_upgrade_without_a_new_heartbeat_lease() {
    use axum::{response::IntoResponse, routing::get, Json, Router};
    use clap::Parser;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let events = Arc::new(AtomicUsize::new(0));
    let reads = Arc::new(AtomicUsize::new(0));
    let (ready, mut resumed) = tokio::sync::mpsc::unbounded_channel();
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let cursor = RequestId::new();
    let app = Router::new()
        .route(
            &format!("/v1/runners/{runner}/sync-events"),
            get({
                let events = events.clone();
                move || {
                    let attempt = events.fetch_add(1, Ordering::SeqCst);
                    async move {
                        if attempt == 0 {
                            return (
                                reqwest::StatusCode::NOT_FOUND,
                                Json(factory_protocol::ApiError {
                                    code: factory_protocol::ErrorCode::NotFound,
                                    message: "Route not found".into(),
                                    request_id: RequestId::new(),
                                    current_revision: None,
                                }),
                            )
                                .into_response();
                        }
                        if attempt > 1 {
                            return std::future::pending().await;
                        }
                        Json(cursor).into_response()
                    }
                }
            }),
        )
        .route(
            &format!("/v1/runners/{runner}/project-sync"),
            get({
                let reads = reads.clone();
                move |headers: axum::http::HeaderMap| {
                    assert_eq!(
                        headers[factory_protocol::RUNNER_HEADER],
                        registration.to_string()
                    );
                    reads.fetch_add(1, Ordering::SeqCst);
                    let _ = ready.send(());
                    async { Json(Vec::<wire::Project>::new()) }
                }
            }),
        )
        .route(
            &format!("/v1/runners/{runner}/checkouts"),
            get(|| async { Json(Vec::<wire::RunnerCheckout>::new()) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        &"t".repeat(32),
    )
    .unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let root = tempfile::tempdir().unwrap();
    let mut args = Args::parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
    ]);
    args.workspace_root = Some(root.path().to_owned());
    let journal = root.path().join("unused.sqlite3");
    let (_connection, status) = tokio::sync::watch::channel(None);
    let worker = tokio::spawn(async move {
        maintain(&client, &args, registration, &journal, status).await;
    });
    tokio::time::timeout(std::time::Duration::from_secs(8), resumed.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(events.load(Ordering::SeqCst) >= 2);
    assert!(
        !root.path().join("unused.sqlite3").exists(),
        "Sync recovery needs no command journal or database"
    );
    worker.abort();
    let _ = worker.await;
    server.abort();
}

include!("workspace_base.rs");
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

include!("local_checkout_and_cache.rs");
include!("confirmed_cache_convergence.rs");
