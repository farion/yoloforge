use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[tokio::test(flavor = "multi_thread")]
async fn failed_copy_retries_without_announcing_recovery_before_the_result() {
    use axum::{
        routing::{get, put},
        Json, Router,
    };
    use factory_core::CheckoutPhase::{Current, Syncing, Unavailable};
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| crate::personal_checkout::git(dir.path(), args).unwrap();
    git(&["init", "-b", "main"]);
    let commit = |label: &str| {
        git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            label,
        ]);
        git(&["rev-parse", "HEAD"])
    };
    let base = commit("base");
    let tip = commit("local");
    let project = ProjectId::new();
    let (tx, mut reports) = tokio::sync::mpsc::unbounded_channel();
    let failures = Arc::new(AtomicUsize::new(0));
    let attempts = failures.clone();
    let app = Router::new()
        .route(
            &format!("/v1/projects/{project}/local-sync"),
            get(move || {
                let head = if attempts.load(Ordering::SeqCst) < 2 {
                    base.clone()
                } else {
                    tip.clone()
                };
                async move {
                    Json(project_sync::CheckoutState {
                        head: Some(head),
                        branch: "main".into(),
                        conflicted: false,
                    })
                }
            }),
        )
        .route(
            &format!("/v1/projects/{project}/local-targets"),
            put(move |Json(input): Json<project_sync::LocalTargetReport>| {
                if input.report.phase == Unavailable {
                    failures.fetch_add(1, Ordering::SeqCst);
                }
                tx.send(input.report.phase).unwrap();
                async { Json(()) }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = FactoryClient::new(&url, &"x".repeat(32)).unwrap();
    let copy = crate::persistence::LocalCopy {
        project,
        path: dir.path().to_str().unwrap().into(),
        server: url,
        import_existing: false,
    };
    let (tx, rx) = mpsc::channel();
    let sender = Sender {
        wake: Default::default(),
        id: RequestId::new(),
        tx,
        ctx: egui::Context::default(),
        generation: 0,
        local_readers: None,
    };
    let sync = Arc::new(local_copies::SyncWake::default());
    sync.immediate.lock().unwrap().insert(project);
    let (_online, ready) = tokio::sync::watch::channel(true);
    // Missing desktop identity fails submission after the transfer starts.
    let job = tokio::spawn(local_copies::copy_worker(
        client,
        copy,
        sender,
        None,
        "Desktop".into(),
        sync,
        Default::default(),
        Arc::new(tokio::sync::Semaphore::new(1)),
        ready,
    ));
    let expected = [Syncing, Unavailable, Unavailable, Current];
    for phase in expected {
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(6), reports.recv())
                .await
                .unwrap(),
            Some(phase)
        );
    }
    let local = tokio::task::spawn_blocking(move || {
        let mut phases = Vec::new();
        while let Ok(message) = rx.recv_timeout(Duration::from_secs(2)) {
            if let Event::LocalTarget(_, report) = message.event {
                phases.push(report.phase);
                if report.phase == Current {
                    break;
                }
            }
        }
        phases
    })
    .await
    .unwrap();
    job.abort();
    server.abort();
    assert_eq!(local, expected);
}

#[tokio::test]
async fn stateless_new_factory_input_interrupts_backoff_without_forcing_a_local_submission() {
    let sync = local_copies::SyncWake::default();
    let project = ProjectId::new();
    let changed = sync.register(project, "copy".into());
    let pending = sync.wait_for_copy(
        project,
        &changed,
        Some(std::time::Instant::now() + Duration::from_secs(60)),
    );
    tokio::pin!(pending);
    sync.project(project);
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut pending)
            .await
            .is_err()
    );
    sync.factory_changed(project);
    assert!(tokio::time::timeout(Duration::from_millis(100), pending)
        .await
        .unwrap());
    assert!(sync.immediate.lock().unwrap().is_empty());
}

#[tokio::test]
async fn stateless_failed_copy_coalesces_status_echoes_but_manual_takeover_wakes_it() {
    let sync = local_copies::SyncWake::default();
    let project = ProjectId::new();
    let changed = sync.register(project, "copy".into());
    let due = std::time::Instant::now() + Duration::from_secs(60);
    let pending = sync.wait_for_copy(project, &changed, Some(due));
    tokio::pin!(pending);
    for _ in 0..3 {
        sync.project(project);
        assert!(tokio::time::timeout(Duration::from_millis(5), &mut pending)
            .await
            .is_err());
    }
    sync.immediate.lock().unwrap().insert(project);
    sync.project(project);
    assert!(tokio::time::timeout(Duration::from_millis(100), pending)
        .await
        .unwrap());
    sync.immediate.lock().unwrap().clear();
    assert!(
        !sync
            .wait_for_copy(project, &changed, Some(std::time::Instant::now()))
            .await
    );
    sync.project(project);
    assert!(sync.wait_for_copy(project, &changed, None).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn damaged_watcher_target_does_not_block_another_copy_and_recovers_automatically() {
    use axum::{
        routing::{get, put},
        Json, Router,
    };
    let bad = ProjectId::new();
    let healthy = ProjectId::new();
    let directory = tempfile::tempdir().unwrap();
    let broken = directory.path().join("broken");
    let good = directory.path().join("healthy");
    std::fs::create_dir(&broken).unwrap();
    std::fs::create_dir(&good).unwrap();
    std::fs::write(broken.join(".git"), "invalid gitdir").unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let reports = Arc::new(AtomicUsize::new(0));
    let mut app = Router::new();
    for id in [bad, healthy] {
        app = app
            .route(
                &format!("/v1/projects/{id}/local-sync"),
                get({
                    let reads = reads.clone();
                    move || {
                        if id == healthy {
                            reads.fetch_add(1, Ordering::SeqCst);
                        }
                        async {
                            Json(project_sync::CheckoutState {
                                head: None,
                                branch: "main".into(),
                                conflicted: false,
                            })
                        }
                    }
                }),
            )
            .route(
                &format!("/v1/projects/{id}/local-targets"),
                put({
                    let reports = reports.clone();
                    move || {
                        let attempt = reports.fetch_add(1, Ordering::SeqCst);
                        async move {
                            (
                                if attempt == 0 {
                                    axum::http::StatusCode::SERVICE_UNAVAILABLE
                                } else {
                                    axum::http::StatusCode::OK
                                },
                                Json(()),
                            )
                        }
                    }
                }),
            );
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let client = FactoryClient::new(&url, &"x".repeat(32)).unwrap();
    let (tx, rx) = mpsc::channel();
    let sender = Sender {
        wake: Default::default(),
        id: RequestId::new(),
        tx,
        ctx: egui::Context::default(),
        generation: 0,
        local_readers: None,
    };
    let permits = Arc::new(tokio::sync::Semaphore::new(2));
    let (online, _) = tokio::sync::watch::channel(true);
    let mut jobs = tokio::task::JoinSet::new();
    for (project, path) in [(bad, broken.clone()), (healthy, good)] {
        let copy = crate::persistence::LocalCopy {
            project,
            path: path.to_str().unwrap().into(),
            server: url.clone(),
            import_existing: false,
        };
        jobs.spawn(local_copies::copy_worker(
            client.clone(),
            copy,
            sender.clone(),
            None,
            "Desktop".into(),
            Default::default(),
            Default::default(),
            permits.clone(),
            online.subscribe(),
        ));
    }
    tokio::time::timeout(Duration::from_secs(3),async {
        loop {
            if let Ok(envelope)=rx.try_recv() {
                if matches!(envelope.event,Event::LocalTarget(id,report) if id==healthy && report.phase==project_sync::TargetPhase::Waiting) {break;}
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }).await.unwrap();
    std::fs::remove_file(broken.join(".git")).unwrap();
    tokio::time::timeout(Duration::from_secs(3),async {
        loop {
            if let Ok(envelope)=rx.try_recv() {
                if matches!(envelope.event,Event::LocalTarget(id,report) if id==bad && report.phase==project_sync::TargetPhase::Waiting) {break;}
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }).await.unwrap();
    assert!(
        reports.load(Ordering::SeqCst) >= 2,
        "failed report delivery is retried"
    );
    assert!(
        reads.load(Ordering::SeqCst) <= 2,
        "the broken copy never wakes/rechecks the healthy copy"
    );
    jobs.abort_all();
    while jobs.join_next().await.is_some() {}
    server.abort();
}
