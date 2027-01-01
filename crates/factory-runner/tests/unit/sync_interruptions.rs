use super::*;
use factory_platform::checkout;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;

struct Gate {
    step: usize,
    used: AtomicBool,
    reached: tokio::sync::Notify,
    resume: tokio::sync::Notify,
}

impl Gate {
    async fn pause(&self, step: usize) -> bool {
        if self.step == step && !self.used.swap(true, Ordering::SeqCst) {
            self.reached.notify_one();
            self.resume.notified().await;
            return true;
        }
        false
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn interruption_at_each_transport_boundary_resumes_without_losing_edits_or_repeating_commits()
{
    use axum::{
        extract::Request,
        middleware::{self, Next},
        routing::{post, put},
        Json, Router,
    };
    for step in 0..7 {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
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
        fs::write(root.join("local"), "user contents").unwrap();
        let remote_directory = tempfile::tempdir().unwrap();
        let remote = remote_directory.path().join("remote.git");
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
        let request = RequestId::new();
        let gate = Arc::new(Gate {
            step,
            used: AtomicBool::new(false),
            reached: Default::default(),
            resume: Default::default(),
        });
        let accepted = Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new()));
        let completed = Arc::new(AtomicBool::new(false));
        let packs = Arc::new(AtomicUsize::new(0));
        let app=Router::new()
            .route(&format!("/v1/runners/{runner}/sync/{project}/checkout"),put({
                let gate=gate.clone();
                move |Json(report):Json<wire::TargetReport>|{
                    let gate=gate.clone();
                    async move {gate.pause(if report.phase==wire::TargetPhase::Syncing {0} else {5}).await;Json(())}
                }
            }))
            .route(&format!("/v1/runners/{runner}/sync/{project}/checkout/integrate"),put({
                let gate=gate.clone();let accepted=accepted.clone();
                move |axum::extract::Query(input):axum::extract::Query<wire::PersonalSubmission>|{
                    let gate=gate.clone();let accepted=accepted.clone();
                    async move {
                        gate.pause(3).await;
                        accepted.lock().unwrap().insert(input.oid.clone());
                        gate.pause(4).await;
                        Json(serde_json::json!({"sequence":1,"source":format!("personal/{runner}"),"oid":input.oid,
                            "command":null,"status":"queued","base":null,"resolution":null,"result":null}))
                    }
                }
            }))
            .route(&format!("/v1/runners/{runner}/sync/{project}/checkout/{request}"),post({
                let gate=gate.clone();let completed=completed.clone();
                move ||{
                    let gate=gate.clone();let completed=completed.clone();
                    async move {completed.store(true,Ordering::SeqCst);gate.pause(6).await;Json(())}
                }
            }));
        let app =
            crate::native_git_fixture::routes(app, remote.clone()).layer(middleware::from_fn({
                let gate = gate.clone();
                let packs = packs.clone();
                move |request: Request, next: Next| {
                    let gate = gate.clone();
                    let packs = packs.clone();
                    async move {
                        let pack = request.uri().path().ends_with("/git-receive-pack");
                        if pack && gate.pause(1).await {
                            // At boundary 1 the request is lost *before* Git receives it.
                            // A buffered HTTP body can outlive the cancelled client. Passing
                            // it on here would race two real pushes to an initially empty ref.
                            return axum::response::IntoResponse::into_response(
                                axum::http::StatusCode::REQUEST_TIMEOUT,
                            );
                        }
                        let response = next.run(request).await;
                        if pack {
                            packs.fetch_add(1, Ordering::SeqCst);
                            gate.pause(2).await;
                        }
                        response
                    }
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = FactoryClient::new(
            &format!("http://{}", listener.local_addr().unwrap()),
            &"x".repeat(32),
        )
        .unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let attempt = |force| {
            let client = client.clone();
            let root = root.clone();
            let base = base.clone();
            async move {
                let path = root.to_str().unwrap();
                let mut report = wire::TargetReport {
                    name: "Runner".into(),
                    path: path.into(),
                    commit: None,
                    phase: wire::TargetPhase::Waiting,
                    auto_submit_at_ms: None,
                };
                let state = wire::CheckoutState {
                    head: Some(base),
                    branch: "main".into(),
                    conflicted: false,
                };
                let owner = wire::QuietOwner::Runner(runner, reg);
                let done = client
                    .synchronize_checkout(
                        project,
                        path,
                        false,
                        state,
                        owner,
                        &mut report,
                        &mut checkout::QuietPeriod::default(),
                        force,
                        |_| {},
                    )
                    .await?;
                if done {
                    client.checkout_report(project, owner, &report).await?;
                    client
                        .finish_runner_checkout(runner, reg, project, request)
                        .await?;
                }
                Ok::<_, anyhow::Error>(done)
            }
        };
        // Only detects a hang: an attempt runs dozens of Git processes, slow beside the other tests.
        let limit = Duration::from_secs(30);
        let mut output = factory_platform::sync_cli::subscribe();
        let worker = tokio::spawn(attempt(true));
        tokio::time::timeout(limit, gate.reached.notified())
            .await
            .unwrap();
        if step == 1 {
            // The server is holding the upload: this must already be visible
            // while the actual Git process is still waiting for its response.
            let mut saw_push = false;
            while let Ok((id, line)) = output.try_recv() {
                if id == project.to_string() {
                    assert!(!line.contains(&"x".repeat(32)));
                    assert!(!line.contains(&reg.to_string()));
                    saw_push |= line.contains("push") && line.contains("refs/factory/incoming/");
                }
            }
            assert!(
                saw_push,
                "missing live Git push at the receive-pack boundary"
            );
        }
        if step == 2 {
            // Headers alone do not mean receive-pack has committed its refs.
            // Lose the answer only after the actual Git transaction completed.
            let oid = checkout::current(path).unwrap().unwrap();
            tokio::time::timeout(Duration::from_secs(3), async {
                while checkout::git(
                    &remote,
                    &[
                        "rev-parse",
                        "--verify",
                        &format!("refs/factory/incoming/{oid}"),
                    ],
                )
                .ok()
                .as_deref()
                    != Some(&oid)
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
        }
        worker.abort();
        let _ = worker.await;
        gate.resume.notify_one();
        tokio::time::timeout(limit, async {
            loop {
                if attempt(false).await.unwrap() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            fs::read_to_string(root.join("local")).unwrap(),
            "user contents",
            "boundary {step}"
        );
        assert_eq!(
            checkout::git(&root, &["rev-list", "--count", &format!("{base}..HEAD")]).unwrap(),
            "1",
            "boundary {step}: no duplicate commit"
        );
        assert_eq!(
            accepted.lock().unwrap().len(),
            1,
            "boundary {step}: stable integration identity"
        );
        assert!(
            completed.load(Ordering::SeqCst),
            "boundary {step}: durable manual request completed"
        );
        assert_eq!(
            packs.load(Ordering::SeqCst),
            1,
            "boundary {step}: existing Git objects are negotiated instead of retransferred"
        );
        server.abort();
    }
}
