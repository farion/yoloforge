//! Faults around real Git transfers, with metadata endpoints only mocked.
use super::*;
use factory_platform::checkout;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[tokio::test(flavor = "multi_thread")]
async fn lost_integration_response_reuses_commit_and_server_identity_after_restart() {
    use axum::{response::IntoResponse, routing::put, Json, Router};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let path = root.to_str().unwrap();
    checkout::prepare(path, "main").unwrap();
    checkout::git(
        &root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "base",
        ],
    )
    .unwrap();
    let base = checkout::current(path).unwrap().unwrap();
    fs::write(root.join("local"), "must survive").unwrap();
    let remote_dir = tempfile::tempdir().unwrap();
    let remote = remote_dir.path().canonicalize().unwrap().join("remote.git");
    checkout::git(
        &root,
        &[
            "init",
            "--bare",
            &crate::workspace::git_path(&remote).unwrap(),
        ],
    )
    .unwrap();
    let project = ProjectId::new();
    let runner = RunnerId::new();
    let reg = RegistrationId::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let accepted = Arc::new(std::sync::Mutex::new(std::collections::BTreeMap::new()));
    let app=Router::new()
        .route(&format!("/v1/runners/{runner}/sync/{project}/checkout"),put(||async {Json(())}))
        .route(&format!("/v1/runners/{runner}/sync/{project}/checkout/integrate"),put({
            let calls=calls.clone();let accepted=accepted.clone();
            move |axum::extract::Query(input):axum::extract::Query<wire::PersonalSubmission>| {
                let accepted=accepted.clone();let calls=calls.clone();
                async move {
                    // Same unique (project,source,oid) key as the Factory table.
                    accepted.lock().unwrap().entry(input.oid.clone()).or_insert(1u64);
                    if calls.fetch_add(1,Ordering::SeqCst)==0 {
                        return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
                    }
                    Json(serde_json::json!({"sequence":1,"source":format!("personal/{runner}"),"oid":input.oid,
                        "command":null,"status":"queued","base":null,"resolution":null,"result":null})).into_response()
                }
            }
        }));
    let app = crate::native_git_fixture::routes(app, remote);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        &"x".repeat(32),
    )
    .unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let state = || wire::CheckoutState {
        head: Some(base.clone()),
        branch: "main".into(),
        conflicted: false,
    };
    let owner = wire::QuietOwner::Runner(runner, reg);
    let mut report = wire::TargetReport {
        name: "Runner".into(),
        path: path.into(),
        commit: None,
        phase: wire::TargetPhase::Waiting,
        auto_submit_at_ms: None,
    };
    assert!(client
        .synchronize_checkout(
            project,
            path,
            false,
            state(),
            owner,
            &mut report,
            &mut checkout::QuietPeriod::default(),
            true,
            |_| {}
        )
        .await
        .is_err());
    let committed = checkout::current(path).unwrap().unwrap();
    assert_eq!(
        checkout::git(&root, &["show", "HEAD:local"]).unwrap(),
        "must survive"
    );
    // Drop all ephemeral state. The manual deadline and commit are in Git;
    // the already accepted integration remains in the Factory's existing table.
    let mut quiet = checkout::QuietPeriod::default();
    client
        .synchronize_checkout(
            project,
            path,
            false,
            state(),
            owner,
            &mut report,
            &mut quiet,
            false,
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(checkout::current(path).unwrap(), Some(committed.clone()));
    assert_eq!(
        accepted.lock().unwrap().len(),
        1,
        "lost answers never create a second integration identity"
    );
    assert_eq!(
        checkout::submitted(path, &format!("{project}/runner/{runner}")).unwrap(),
        Some(committed)
    );
    client
        .synchronize_checkout(
            project,
            path,
            false,
            state(),
            owner,
            &mut report,
            &mut quiet,
            false,
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "after receipt recovery no successful step is repeated"
    );
    server.abort();
}
