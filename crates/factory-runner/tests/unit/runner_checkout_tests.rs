//! Database-free integration of the shared checkout pipeline with wire mocks.
use super::*;
use factory_platform::checkout;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[tokio::test(flavor = "multi_thread")]
async fn runner_spec_manual_upload_restart_dedup_and_later_edits() {
    use axum::{routing::put, Json, Router};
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
    checkout::git(&root, &["checkout", "--detach"]).unwrap();
    fs::write(root.join("SPEC.md"), "first specification").unwrap();
    let runner = RunnerId::new();
    let reg = RegistrationId::new();
    let project = ProjectId::new();
    let uploads = Arc::new(AtomicUsize::new(0));
    let remote_dir = tempfile::tempdir().unwrap();
    let remote = remote_dir.path().canonicalize().unwrap().join("remote.git");
    checkout::git(&root, &["init", "--bare", &git_path(&remote).unwrap()]).unwrap();
    let reports = Arc::new(std::sync::Mutex::new(
        Vec::<wire::RunnerCheckoutReport>::new(),
    ));
    let app=Router::new()
        .route(&format!("/v1/runners/{runner}/sync/{project}/checkout"),put({
            let reports=reports.clone();
            move |headers:axum::http::HeaderMap,Json(report):Json<wire::RunnerCheckoutReport>| {
                let reports=reports.clone();
                async move {
                assert_eq!(headers.get(factory_protocol::RUNNER_HEADER).unwrap(),reg.to_string().as_str());
                reports.lock().unwrap().push(report);
                Json(())
                }
            }
        }))
        .route(&format!("/v1/runners/{runner}/sync/{project}/checkout/integrate"),put({
            let uploads=uploads.clone();
            move |headers:axum::http::HeaderMap,axum::extract::Query(input):axum::extract::Query<wire::PersonalSubmission>,
                bytes:axum::body::Bytes| {
                let uploads=uploads.clone();
                async move {
                    assert_eq!(input.runner,Some(runner));assert!(input.desktop.is_none());
                    assert_eq!(headers.get(factory_protocol::RUNNER_HEADER).unwrap(),reg.to_string().as_str());
                    assert!(bytes.is_empty(),"Only metadata follows the native Git push");
                    uploads.fetch_add(1,Ordering::SeqCst);
                    Json(serde_json::json!({"sequence":1,"source":format!("personal/{runner}"),"oid":input.oid,
                        "command":null,"status":"queued","base":null,"resolution":null,"result":null}))
                }
            }
        }));
    let app = crate::native_git_fixture::routes(app, remote.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let client = FactoryClient::new(&url, "checkout-test-token-at-least-thirty-two-bytes").unwrap();
    let owner = wire::QuietOwner::Runner(runner, reg);
    let state = || wire::CheckoutState {
        head: Some(base.clone()),
        branch: "main".into(),
        conflicted: false,
    };
    let mut report = wire::TargetReport {
        name: "Runner".into(),
        path: path.into(),
        commit: None,
        phase: wire::TargetPhase::Waiting,
        auto_submit_at_ms: None,
    };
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
    let due = report.auto_submit_at_ms.unwrap();
    assert_eq!(report.phase, wire::TargetPhase::LocalChanges);
    client
        .checkout_report(project, owner, &report)
        .await
        .unwrap();
    assert_eq!(
        reports
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .report
            .auto_submit_at_ms,
        Some(due)
    );
    assert!((now_ms() + 295_000..=now_ms() + 300_000).contains(&due));
    assert_eq!(uploads.load(Ordering::SeqCst), 0);
    let mut quiet = checkout::QuietPeriod::default(); // process/connection restart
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
    assert_eq!(report.auto_submit_at_ms, Some(due));
    // Busy ownership must not perform an upload or create another quiet deadline.
    let held = checkout::try_lock(path).unwrap().unwrap();
    assert!(!client
        .synchronize_checkout(
            project,
            path,
            false,
            state(),
            owner,
            &mut report,
            &mut quiet,
            false,
            |_| {}
        )
        .await
        .unwrap());
    assert_eq!(report.auto_submit_at_ms, Some(due));
    report_busy_checkout(&client, runner, reg, project, report.clone())
        .await
        .unwrap();
    {
        let reports = reports.lock().unwrap();
        let busy = reports.last().unwrap();
        assert_eq!(busy.report.phase, wire::TargetPhase::Waiting);
        assert!(
            busy.report.auto_submit_at_ms.is_none(),
            "a held sync lock cannot promise a quiet-period takeover"
        );
        assert!(
            busy.error.is_none(),
            "Ordinary checkout contention is waiting, not a synchronization failure"
        );
    }
    drop(held);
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
        report.auto_submit_at_ms,
        Some(due),
        "releasing a busy lock does not restart the content deadline"
    );
    client
        .synchronize_checkout_guarded(
            project,
            path,
            false,
            state(),
            owner,
            &mut report,
            &mut quiet,
            &[],
            |_| Ok(None),
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(
        uploads.load(Ordering::SeqCst),
        0,
        "an active parallel Chat prevents even an expired or forced sync"
    );
    assert_eq!(
        checkout::current(path).unwrap().as_deref(),
        Some(base.as_str())
    );
    client
        .synchronize_checkout_guarded(
            project,
            path,
            false,
            state(),
            owner,
            &mut report,
            &mut quiet,
            &[],
            |_| {
                assert!(
                    checkout::try_lock(path)?.is_none(),
                    "evaluate completion only while holding the existing checkout lock"
                );
                Ok(Some(true))
            },
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(uploads.load(Ordering::SeqCst), 1);
    assert_eq!(report.phase, wire::TargetPhase::Waiting);
    assert!(
        report.auto_submit_at_ms.is_none(),
        "submitted work waits for integration, not another quiet period"
    );
    assert_eq!(
        checkout::git(&root, &["show", "HEAD:SPEC.md"]).unwrap(),
        "first specification"
    );
    let uploaded = checkout::current(path).unwrap().unwrap();
    assert_eq!(
        checkout::git(
            &remote,
            &["rev-parse", &format!("refs/factory/incoming/{uploaded}")]
        )
        .unwrap(),
        uploaded
    );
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
            true,
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(
        uploads.load(Ordering::SeqCst),
        1,
        "restarted/manual duplicate cannot resubmit a receipt"
    );
    fs::write(root.join("SPEC.md"), "later specification").unwrap();
    client
        .synchronize_checkout(
            project,
            path,
            false,
            state(),
            owner,
            &mut report,
            &mut quiet,
            true,
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(
        uploads.load(Ordering::SeqCst),
        2,
        "new dirty contents must not be hidden by the old upload receipt"
    );
    assert_eq!(
        checkout::git(&root, &["show", "HEAD:SPEC.md"]).unwrap(),
        "later specification"
    );
    assert_ne!(checkout::current(path).unwrap(), Some(uploaded));
    fs::write(root.join("SPEC.md"), "automatic specification").unwrap();
    let scope = format!("{project}/runner/{runner}");
    let now_ms = now_ms();
    quiet
        .observe_saved(
            path,
            &scope,
            checkout::pending_contents(path, &base, &scope).unwrap(),
            std::time::Instant::now(),
            now_ms - 300_001,
        )
        .unwrap();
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
        uploads.load(Ordering::SeqCst),
        3,
        "a targeted quiet deadline submits without a GUI or manual request"
    );
    assert_eq!(
        checkout::git(&root, &["show", "HEAD:SPEC.md"]).unwrap(),
        "automatic specification"
    );
    assert!(
        checkout::git(&root, &["symbolic-ref", "--quiet", "HEAD"]).is_err(),
        "no automatic branch switching"
    );
    server.abort();
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[test]
fn cache_delivery_never_moves_attached_chat_main_or_overwrites_local_work() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let source = root.join("source");
    fs::create_dir(&source).unwrap();
    checkout::prepare(source.to_str().unwrap(), "main").unwrap();
    checkout::git(
        &source,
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
    let base = checkout::current(source.to_str().unwrap())
        .unwrap()
        .unwrap();
    let cache = root.join("cache");
    init(&cache, &base).unwrap();
    fetch(&cache, &source, &format!("{base}:refs/heads/main")).unwrap();
    let main = root.join("main");
    git(
        &cache,
        &["worktree", "add", &git_path(&main).unwrap(), "main"],
    )
    .unwrap();
    fs::write(main.join("SPEC.md"), "uncommitted chat work").unwrap();
    fs::write(source.join("incoming"), "Factory content").unwrap();
    checkout::git(&source, &["add", "."]).unwrap();
    checkout::git(
        &source,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "incoming",
        ],
    )
    .unwrap();
    let incoming = checkout::current(source.to_str().unwrap())
        .unwrap()
        .unwrap();
    fetch(&cache, &source, &incoming).unwrap();
    align_cache(&cache, "main", &incoming, Some(&base), None, Some(&base)).unwrap();
    assert_eq!(tip(&main, "HEAD"), Some(base.clone()));
    assert_eq!(tip(&cache, APPLIED), Some(incoming.clone()));
    assert_eq!(
        fs::read_to_string(main.join("SPEC.md")).unwrap(),
        "uncommitted chat work"
    );
    assert!(!main.join("incoming").exists());
    // The shared pipeline preserves dirty work rather than forcing delivery.
    assert_eq!(
        checkout::advance_runner(main.to_str().unwrap(), &incoming)
            .unwrap()
            .1,
        wire::TargetPhase::LocalChanges
    );
    assert_eq!(tip(&main, "HEAD"), Some(base));
}
