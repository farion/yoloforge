use super::*;
use axum::{http::StatusCode, response::IntoResponse, routing::post, Json, Router};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[tokio::test]
async fn failed_discovery_keeps_the_queue_empty_instead_of_falling_through_to_single_checks() {
    let f = fixture();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let router = Router::new().route(
        "/v1/runners/{runner}/worktree-cleanups/check",
        post(move |Json(input): Json<serde_json::Value>| {
            count.fetch_add(1, Ordering::SeqCst);
            assert!(
                input.is_array(),
                "No individual check may follow a failed batch"
            );
            async { StatusCode::SERVICE_UNAVAILABLE }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let runner = RunnerId::new();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        f.root.to_str().unwrap(),
    ]);
    let client = FactoryClient::new(&url, &"t".repeat(32)).unwrap();
    let mut queue = VecDeque::new();
    assert!(step(
        &client,
        &f.journal,
        &args,
        RegistrationId::new(),
        &mut queue,
        &crate::health::Health::default(),
        &BTreeMap::new()
    )
    .await
    .is_err());
    assert!(
        queue.is_empty(),
        "Discovery publishes candidates only after every batch succeeds"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test]
async fn command_notifications_cannot_bypass_a_failed_discovery_cooldown() {
    assert_remote_cooldown(true).await;
}

#[tokio::test]
async fn unavailable_factory_during_a_single_check_cools_down_the_entire_pass() {
    assert_remote_cooldown(false).await;
}

async fn assert_remote_cooldown(batch_fails: bool) {
    let f = fixture();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let router = Router::new().route(
        "/v1/runners/{runner}/worktree-cleanups/check",
        post(move |Json(input): Json<serde_json::Value>| {
            count.fetch_add(1, Ordering::SeqCst);
            async move {
                if !batch_fails && input.is_array() {
                    Json(cleanup_decisions(&input, true)).into_response()
                } else {
                    StatusCode::SERVICE_UNAVAILABLE.into_response()
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let runner = RunnerId::new();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        f.root.to_str().unwrap(),
    ]);
    let client = FactoryClient::new(&url, &"t".repeat(32)).unwrap();
    let (wake, changes) = tokio::sync::watch::channel(None);
    let health = crate::health::Health::default();
    let consumer = run(
        &client,
        &f.journal,
        &args,
        RegistrationId::new(),
        &health,
        changes,
    );
    tokio::pin!(consumer);
    tokio::select! {
        result=&mut consumer=>panic!("Cleanup consumer stopped: {result:?}"),
        result=tokio::time::timeout(Duration::from_secs(35),async {
            while health.issues().is_empty() {tokio::task::yield_now().await;}
            // Let the consumer install its retry before pausing wall-clock time.
            tokio::task::yield_now().await;
            tokio::time::pause();
            let initial=if batch_fails {1} else {2};
            for revision in 1..=20 {
                wake.send(Some(revision)).unwrap();
                tokio::task::yield_now().await;
            }
            assert_eq!(calls.load(Ordering::SeqCst),initial);
            tokio::time::advance(Duration::from_secs(29)).await;
            wake.send(Some(21)).unwrap();
            tokio::task::yield_now().await;
            assert_eq!(calls.load(Ordering::SeqCst),initial,"Notifications do not cancel the 30-second cooldown");
            tokio::time::advance(Duration::from_secs(1)).await;
            tokio::time::resume();
            while calls.load(Ordering::SeqCst)<=initial {tokio::task::yield_now().await;}
            assert!(f.worktree.path.exists());
        })=>result.unwrap(),
    }
    server.abort();
}

#[tokio::test]
async fn one_deferred_worktree_does_not_repeat_or_block_other_candidates() {
    let f = fixture();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let excluded = f.worktree.candidate.stream;
    let router=Router::new().route("/v1/runners/{runner}/worktree-cleanups/check",post(
        move |Json(input):Json<serde_json::Value>| {
            count.fetch_add(1,Ordering::SeqCst);
            if let Some(batch)=input.as_array() {
                assert!(batch.iter().all(|c|c["stream"]!=excluded.to_string()),
                    "Deferred candidates must not be sent back to the Factory before their deadline");
            }
            async move {Json(cleanup_decisions(&input,false)).into_response()}
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let runner = RunnerId::new();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        f.root.to_str().unwrap(),
    ]);
    let client = FactoryClient::new(&url, &"t".repeat(32)).unwrap();
    let deferred = BTreeMap::from([(
        f.worktree.key.clone(),
        tokio::time::Instant::now() + Duration::from_secs(30),
    )]);
    let health = crate::health::Health::default();
    let result = step(
        &client,
        &f.journal,
        &args,
        RegistrationId::new(),
        &mut VecDeque::new(),
        &health,
        &deferred,
    )
    .await
    .unwrap();
    assert!(matches!(result, CleanupStep::Empty));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let other = StreamId::new();
    let path = f.root.join(other.to_string().replace('-', ""));
    git_bulk(
        &f.repository,
        &[
            "worktree",
            "add",
            "-b",
            &format!("factory/{other}"),
            &git_path(&path).unwrap(),
            &f.head,
        ],
    )
    .unwrap();
    step(
        &client,
        &f.journal,
        &args,
        RegistrationId::new(),
        &mut VecDeque::new(),
        &health,
        &deferred,
    )
    .await
    .unwrap();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "Unrelated candidates remain eligible during another candidate's cooldown"
    );
    server.abort();
}

#[tokio::test]
async fn local_failure_retries_automatically_without_notifications_restarting_the_failed_worktree()
{
    let f = fixture();
    fs::write(f.worktree.path.join(".gitignore"), "secret\n").unwrap();
    fs::write(f.worktree.path.join("secret"), "preserve").unwrap();
    fs::write(f.root.join(".retained"), "obstacle").unwrap();
    let other = StreamId::new();
    let other_path = f.root.join(other.to_string().replace('-', ""));
    git_bulk(
        &f.repository,
        &[
            "worktree",
            "add",
            "-b",
            &format!("factory/{other}"),
            &git_path(&other_path).unwrap(),
            &f.head,
        ],
    )
    .unwrap();
    let singles = Arc::new(AtomicUsize::new(0));
    let count = singles.clone();
    let failed = f.worktree.candidate.stream;
    let router = Router::new().route(
        "/v1/runners/{runner}/worktree-cleanups/check",
        post(move |Json(input): Json<serde_json::Value>| {
            if !input.is_array() && input["stream"] == failed.to_string() {
                count.fetch_add(1, Ordering::SeqCst);
            }
            async move { Json(cleanup_decisions(&input, true)) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let runner = RunnerId::new();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        f.root.to_str().unwrap(),
    ]);
    let client = FactoryClient::new(&url, &"t".repeat(32)).unwrap();
    let (wake, changes) = tokio::sync::watch::channel(None);
    let health = crate::health::Health::default();
    let consumer = run(
        &client,
        &f.journal,
        &args,
        RegistrationId::new(),
        &health,
        changes,
    );
    tokio::pin!(consumer);
    tokio::select! {
        result=&mut consumer=>panic!("Cleanup consumer stopped: {result:?}"),
        result=tokio::time::timeout(Duration::from_secs(75),async {
            while health.issues().is_empty() || other_path.exists() {tokio::task::yield_now().await;}
            tokio::task::yield_now().await;
            tokio::time::pause();
            for revision in 1..=10 {
                wake.send(Some(revision)).unwrap();
                tokio::task::yield_now().await;
            }
            assert_eq!(singles.load(Ordering::SeqCst),1,"Local failures are isolated from new command notifications");
            tokio::time::advance(Duration::from_secs(29)).await;
            tokio::task::yield_now().await;
            assert_eq!(singles.load(Ordering::SeqCst),1);
            assert_eq!(fs::read_to_string(f.worktree.path.join("secret")).unwrap(),"preserve");
            fs::remove_file(f.root.join(".retained")).unwrap();
            tokio::time::advance(Duration::from_secs(1)).await;
            tokio::time::resume();
            while f.worktree.path.exists() {tokio::task::yield_now().await;}
            assert_eq!(singles.load(Ordering::SeqCst),2,"Local recovery requires fresh authorization");
            assert_eq!(retained(&f,"secret"),"preserve");
            assert!(health.issues().is_empty());
            assert!(!other_path.exists(),"A local failure must not block other terminal worktrees");
        })=>result.unwrap(),
    }
    server.abort();
}
