#[test]
fn local_sync_starts_and_resumes_without_a_separate_sync_events_route() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let project = ProjectId::new();
    let directory = tempfile::tempdir().unwrap();
    let copy = crate::persistence::LocalCopy {
        import_existing: false,
        server: server.clone(),
        project,
        path: directory.path().join("checkout").to_str().unwrap().into(),
    };
    let worker = std::thread::spawn(move || {
        for _ in 0..2 {
            for method in ["GET", "PUT"] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    let count = stream.read(&mut buffer).unwrap();
                    assert!(count > 0);
                    request.extend_from_slice(&buffer[..count]);
                }
                let header = String::from_utf8_lossy(&request);
                let endpoint = if method == "GET" {
                    "local-sync"
                } else {
                    "local-targets"
                };
                assert!(
                    header.starts_with(&format!(
                        "{method} /v1/projects/{project}/{endpoint} HTTP/1.1\r\n"
                    )),
                    "{header}"
                );
                let body = if method == "GET" {
                    r#"{"head":null,"branch":"main","conflicted":false}"#
                } else {
                    "null"
                };
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        }
    });
    let mut backend = Backend::new(egui::Context::default());
    backend.client = Some(
        FactoryClient::new_desktop(
            &server,
            "desktop-sync-test-token-at-least-32-bytes",
            RequestId::new(),
        )
        .unwrap(),
    );
    backend.shared.borrow().reads.online.send_replace(true);
    backend.configure_local_copies(&server, &[copy]);
    for iteration in 0..2 {
        if iteration > 0 {
            wake_local_sync(
                &backend.shared.borrow().reads.sync,
                &FactoryEvent {
                    sequence: 1,
                    kind: "project.sync".into(),
                    aggregate_id: project.to_string(),
                    created_unix_ms: 0,
                    payload: Value::Null,
                },
            );
        }
        let event = backend
            .rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .event;
        assert!(matches!(event, Event::LocalTarget(id, report)
            if id == project && report.phase == project_sync::TargetPhase::Waiting));
    }
    worker.join().unwrap();
}

#[test]
fn local_sync_retries_a_failed_delivery_receipt_without_another_gui_event() {
    use axum::{
        response::IntoResponse,
        routing::{get, put},
        Json, Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let attempts = Arc::new(AtomicUsize::new(0));
    let observed = attempts.clone();
    let reads = Arc::new(AtomicUsize::new(0));
    let sync_reads = reads.clone();
    let app = Router::new()
        .route(
            "/v1/projects/{project}/local-sync",
            get(move || {
                sync_reads.fetch_add(1, Ordering::SeqCst);
                async { Json(serde_json::json!({"head":null,"branch":"main","conflicted":false})) }
            }),
        )
        .route(
            "/v1/projects/{project}/local-targets",
            put(move || {
                let first = observed.fetch_add(1, Ordering::SeqCst) == 0;
                async move {
                    if first {
                        axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response()
                    } else {
                        Json(()).into_response()
                    }
                }
            }),
        );
    let directory = tempfile::tempdir().unwrap();
    let project = ProjectId::new();
    let mut backend = Backend::new(egui::Context::default());
    let listener = backend
        .runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = backend
        .runtime
        .spawn(async move { axum::serve(listener, app).await.unwrap() });
    backend.client = Some(
        FactoryClient::new_desktop(
            &url,
            "desktop-sync-test-token-at-least-32-bytes",
            RequestId::new(),
        )
        .unwrap(),
    );
    backend.shared.borrow().reads.online.send_replace(true);
    backend.configure_local_copies(
        &url,
        &[crate::persistence::LocalCopy {
            import_existing: false,
            server: url.clone(),
            project,
            path: directory
                .path()
                .join("checkout")
                .to_string_lossy()
                .into_owned(),
        }],
    );

    loop {
        match backend
            .rx
            .recv_timeout(Duration::from_secs(8))
            .expect("Receipt retries automatically")
            .event
        {
            Event::LocalSyncFailure(id, reason) if id == project => {
                panic!("transient receipt failure: {reason}")
            }
            Event::LocalTarget(id, _) if id == project && attempts.load(Ordering::SeqCst) >= 2 => {
                break
            }
            _ => {}
        }
    }

    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "a receipt retry must not replay the checkout"
    );
    server.abort();
}

#[tokio::test]
async fn local_sync_ignores_unrelated_events_and_coalesces_sync_events() {
    let sync = local_copies::SyncWake::default();
    let project = ProjectId::new();
    let wakeup = sync.register(project, "checkout".into());
    let unrelated = sync.register(ProjectId::new(), "other".into());
    let mut event = FactoryEvent {
        sequence: 1,
        kind: "command.updated".into(),
        aggregate_id: CommandId::new().to_string(),
        created_unix_ms: 0,
        payload: Value::Null,
    };
    wake_local_sync(&sync, &event);
    assert!(
        tokio::time::timeout(Duration::from_millis(10), wakeup.notified())
            .await
            .is_err()
    );
    event.kind = "project.sync".into();
    event.aggregate_id = project.to_string();
    wake_local_sync(&sync, &event);
    wake_local_sync(&sync, &event);
    tokio::time::timeout(Duration::from_secs(1), wakeup.notified())
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(10), wakeup.notified())
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(10), unrelated.notified())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn new_project_copy_waits_for_the_first_factory_commit_without_an_error() {
    use project_sync::TargetPhase;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("checkout");
    let copy = crate::persistence::LocalCopy {
        import_existing: false,
        server: "http://127.0.0.1:1".into(),
        project: ProjectId::new(),
        path: path.to_str().unwrap().into(),
    };
    let client =
        FactoryClient::new(&copy.server, "desktop-sync-test-token-at-least-32-bytes").unwrap();
    let (tx, rx) = mpsc::channel();
    let sender = Sender {
        wake: Default::default(),
        id: RequestId::new(),
        tx,
        ctx: egui::Context::default(),
        generation: 0,
        local_readers: None,
    };
    let mut report = project_sync::TargetReport {
        auto_submit_at_ms: None,
        name: "Desktop".into(),
        path: copy.path.clone(),
        commit: None,
        phase: TargetPhase::Waiting,
    };
    let preparing = || project_sync::CheckoutState {
        head: None,
        branch: "main".into(),
        conflicted: false,
    };
    for _ in 0..2 {
        assert!(
            sync_checkout(&client, &copy, &mut report, &sender, preparing(), None)
                .await
                .unwrap()
        );
        assert_eq!(report.phase, TargetPhase::Waiting);
        assert!(
            !path.exists(),
            "Initial preparation must not touch the user's destination yet"
        );
        assert!(rx.try_recv().is_err());
    }
    crate::personal_checkout::prepare(&copy.path, "main").unwrap();
    assert!(std::process::Command::new("git")
        .current_dir(&path)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "core.hooksPath=/dev/null",
            "commit",
            "--allow-empty",
            "-m",
            "initial"
        ])
        .output()
        .unwrap()
        .status
        .success());
    let head = crate::personal_checkout::current(&copy.path)
        .unwrap()
        .unwrap();
    let ready = project_sync::CheckoutState {
        head: Some(head.clone()),
        branch: "main".into(),
        conflicted: false,
    };
    assert!(
        sync_checkout(&client, &copy, &mut report, &sender, ready, None)
            .await
            .unwrap()
    );
    assert_eq!(report.phase, TargetPhase::Current);
    assert_eq!(report.commit, Some(head));
    let conflicted = project_sync::CheckoutState {
        head: None,
        branch: "main".into(),
        conflicted: true,
    };
    assert!(
        sync_checkout(&client, &copy, &mut report, &sender, conflicted, None)
            .await
            .is_err(),
        "A real Factory conflict must still fail"
    );
}

#[tokio::test]
async fn automatic_sync_submits_local_work_once_then_applies_factory_merger_result() {
    use crate::personal_checkout as checkout;
    use std::process::Command;
    let git = |path: &std::path::Path, args: &[&str]| {
        let out = Command::new("git")
            .current_dir(path)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let source = tempfile::tempdir().unwrap();
    git(source.path(), &["init", "-b", "main"]);
    git(source.path(), &["config", "core.autocrlf", "false"]);
    std::fs::write(source.path().join("file"), "base\n").unwrap();
    git(source.path(), &["add", "."]);
    git(source.path(), &["commit", "-m", "base"]);
    let base = git(source.path(), &["rev-parse", "HEAD"]);
    let target = tempfile::tempdir().unwrap();
    let path = target.path().to_str().unwrap();
    checkout::prepare(path, "main").unwrap();
    git(target.path(), &["config", "core.autocrlf", "false"]);
    git(
        target.path(),
        &["fetch", source.path().to_str().unwrap(), "HEAD"],
    );
    git(target.path(), &["merge", "--ff-only", &base]);
    std::fs::write(source.path().join("file"), "Factory\n").unwrap();
    git(source.path(), &["add", "."]);
    git(source.path(), &["commit", "-m", "Factory"]);
    let head = git(source.path(), &["rev-parse", "HEAD"]);
    git(
        target.path(),
        &["fetch", source.path().to_str().unwrap(), "HEAD"],
    );
    std::fs::write(target.path().join("file"), "local\n").unwrap();
    std::fs::write(target.path().join("draft"), "preserved untracked work\n").unwrap();
    std::fs::write(target.path().join(".gitignore"), "secret\n").unwrap();
    std::fs::write(target.path().join("secret"), "never publish").unwrap();

    let project = ProjectId::new();
    let desktop = RequestId::new();
    let (server, worker, _remote, uploads) = native_sync_fixture(project, desktop, None).await;
    let copy = crate::persistence::LocalCopy {
        import_existing: false,
        server: server.clone(),
        project,
        path: path.into(),
    };
    let client = FactoryClient::new_desktop(
        &server,
        "desktop-sync-test-token-at-least-32-bytes",
        desktop,
    )
    .unwrap();
    let (tx, _rx) = mpsc::channel();
    let sender = Sender {
        wake: Default::default(),
        id: RequestId::new(),
        tx,
        ctx: egui::Context::default(),
        generation: 0,
        local_readers: None,
    };
    let mut report = project_sync::TargetReport {
        auto_submit_at_ms: None,
        name: "Desktop".into(),
        path: path.into(),
        commit: None,
        phase: project_sync::TargetPhase::Waiting,
    };
    let state = |head: String| project_sync::CheckoutState {
        head: Some(head),
        branch: "main".into(),
        conflicted: false,
    };
    let mut quiet = checkout::QuietPeriod::default();
    assert!(sync_checkout_with_quiet(
        &client,
        &copy,
        &mut report,
        &sender,
        state(head.clone()),
        Some(desktop),
        &mut quiet,
        false
    )
    .await
    .unwrap());
    assert_eq!(report.phase, project_sync::TargetPhase::LocalChanges);
    assert_eq!(checkout::current(path).unwrap(), Some(base.clone()));
    let scope = format!("{project}/{desktop}");
    let now = std::time::Instant::now();
    let unix_ms = crate::overview::now_ms();
    quiet
        .observe_saved(path, &scope, None, now, unix_ms)
        .unwrap();
    quiet
        .observe_saved(
            path,
            &scope,
            checkout::pending_contents(path, &head, &scope).unwrap(),
            now,
            unix_ms - 300_001,
        )
        .unwrap();
    assert!(sync_checkout_with_quiet(
        &client,
        &copy,
        &mut report,
        &sender,
        state(head.clone()),
        Some(desktop),
        &mut quiet,
        false
    )
    .await
    .unwrap());
    assert_eq!(report.phase, project_sync::TargetPhase::Waiting);
    let local = checkout::current(path).unwrap().unwrap();
    assert_ne!(local, base);
    assert!(git(target.path(), &["status", "--porcelain"]).is_empty());
    assert!(
        Command::new("git")
            .current_dir(target.path())
            .args(["cat-file", "-e", &format!("{local}:secret")])
            .output()
            .unwrap()
            .status
            .success()
            == false
    );
    assert!(sync_checkout(
        &client,
        &copy,
        &mut report,
        &sender,
        state(head.clone()),
        Some(desktop)
    )
    .await
    .unwrap());
    assert_eq!(
        checkout::current(path).unwrap().as_ref(),
        Some(&local),
        "Receipt retries must not create commits"
    );

    // The Factory Merger resolves the conflict in its own repository.
    git(source.path(), &["fetch", path, "HEAD"]);
    let merge = Command::new("git")
        .current_dir(source.path())
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "merge",
            "--no-ff",
            "--no-commit",
            &local,
        ])
        .output()
        .unwrap();
    assert!(
        !merge.status.success(),
        "Conflicting edits require the Factory Merger"
    );
    std::fs::write(source.path().join("file"), "Factory\nlocal\n").unwrap();
    git(source.path(), &["add", "."]);
    git(
        source.path(),
        &["commit", "-m", "Factory Merger resolution"],
    );
    let resolved = git(source.path(), &["rev-parse", "HEAD"]);
    git(
        target.path(),
        &["fetch", source.path().to_str().unwrap(), "HEAD"],
    );
    assert!(sync_checkout(
        &client,
        &copy,
        &mut report,
        &sender,
        state(resolved.clone()),
        Some(desktop)
    )
    .await
    .unwrap());
    assert_eq!(report.phase, project_sync::TargetPhase::Current);
    assert_eq!(checkout::current(path).unwrap(), Some(resolved));
    assert_eq!(
        std::fs::read_to_string(target.path().join("file")).unwrap(),
        "Factory\nlocal\n"
    );
    assert_eq!(
        std::fs::read_to_string(target.path().join("draft")).unwrap(),
        "preserved untracked work\n"
    );
    assert_eq!(
        std::fs::read_to_string(target.path().join("secret")).unwrap(),
        "never publish"
    );
    assert_eq!(
        uploads.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "One immutable snapshot, one accepted upload"
    );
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
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "core.hooksPath=/dev/null",
            "commit",
            "--allow-empty",
            "-m",
            "test"
        ])
        .output()
        .unwrap()
        .status
        .success());
    let head = personal_checkout::current(path).unwrap().unwrap();
    let state = || project_sync::CheckoutState {
        head: Some(head.clone()),
        branch: "main".into(),
        conflicted: false,
    };
    let copy = crate::persistence::LocalCopy {
        import_existing: false,
        server: "http://127.0.0.1:1".into(),
        project: ProjectId::new(),
        path: path.into(),
    };
    let client =
        FactoryClient::new(&copy.server, "desktop-sync-test-token-at-least-32-bytes").unwrap();
    let (tx, rx) = mpsc::channel();
    let sender = Sender {
        wake: Default::default(),
        id: RequestId::new(),
        tx,
        ctx: egui::Context::default(),
        generation: 0,
        local_readers: None,
    };
    let mut report = project_sync::TargetReport {
        auto_submit_at_ms: None,
        name: "Desktop".into(),
        path: copy.path.clone(),
        commit: None,
        phase: TargetPhase::Waiting,
    };

    let submission = personal_checkout::lock(path).unwrap();
    assert!(
        !sync_checkout(&client, &copy, &mut report, &sender, state(), None)
            .await
            .unwrap()
    );
    assert_eq!(report.phase, TargetPhase::Waiting);
    assert!(report.commit.is_none());
    assert!(rx.try_recv().is_err());

    drop(submission);
    let active_chat = personal_checkout::lock(path).unwrap();
    factory_platform::checkout_claims::reconcile(&active_chat, "runner-journal", true).unwrap();
    drop(active_chat);
    std::fs::write(dir.path().join("partial.txt"), "Unfinished Runner Chat").unwrap();
    assert!(
        sync_checkout(&client, &copy, &mut report, &sender, state(), None)
            .await
            .unwrap()
    );
    assert_eq!(
        report.phase,
        TargetPhase::LocalChanges,
        "Desktop must not stage unfinished files"
    );
    assert_eq!(
        personal_checkout::current(path).unwrap(),
        Some(head.clone())
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("partial.txt")).unwrap(),
        "Unfinished Runner Chat"
    );
    let ended_chat = personal_checkout::lock(path).unwrap();
    factory_platform::checkout_claims::reconcile(&ended_chat, "runner-journal", false).unwrap();
    drop(ended_chat);
    std::fs::remove_file(dir.path().join("partial.txt")).unwrap();
    assert!(
        sync_checkout(&client, &copy, &mut report, &sender, state(), None)
            .await
            .unwrap()
    );
    assert_eq!(report.phase, TargetPhase::Current);
    assert_eq!(report.commit, Some(head.clone()));

    let lock_path = dir.path().join(".git/factory-local-sync.lock");
    std::fs::remove_file(&lock_path).unwrap();
    std::fs::create_dir(&lock_path).unwrap();
    assert!(
        sync_checkout(&client, &copy, &mut report, &sender, state(), None)
            .await
            .is_err(),
        "A lock file that cannot be opened is a real error, not contention"
    );
}
