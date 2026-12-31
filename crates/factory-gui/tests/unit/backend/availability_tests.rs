use super::*;
use axum::{extract::OriginalUri, http::StatusCode, response::IntoResponse, Json, Router};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[test]
fn presence_uses_idle_cadence_for_confirmed_projects_and_blocked_copies() {
    let app = crate::tests::fixture();
    let mut runner = app.snapshot.as_ref().unwrap().runners[0].clone();
    runner.connection = ConnectionState::Online;
    runner.release_running = false;
    runner.project_sync_status.clear();
    runner.project_sync = Some(project_sync::RunnerStatus {
        projects: 4,
        ..Default::default()
    });
    let mut state = DesktopPresence {
        connected_desktops: None,
        runners: vec![runner],
        server_resources: None,
        runner_activity: None,
        runner_work: None,
        instances: vec![],
        clients: vec![],
        project_sync: None,
    };
    assert_eq!(availability::presence_interval(&state), 10);
    state.runner_activity = Some(
        [(
            state.runners[0].id,
            factory_protocol::RunnerActivity {
                running: 2,
                queued: 1,
                waiting: 0,
            },
        )]
        .into(),
    );
    assert_eq!(availability::presence_interval(&state), 10);
    state.runners[0].project_sync.as_mut().unwrap().behind = 1;
    assert_eq!(availability::presence_interval(&state), 2);
    state.runners[0].project_sync.as_mut().unwrap().blocked = 1;
    assert_eq!(availability::presence_interval(&state), 10);
    state.runners[0].release_running = true;
    assert_eq!(availability::presence_interval(&state), 2);
}

#[test]
fn offline_start_loss_and_reconnect_gate_all_windows_and_checkout_wakes() {
    let mut backend = Backend::new(egui::Context::default());
    let reachable = Arc::new(AtomicBool::new(false));
    let up = reachable.clone();
    let (tx, requests) = mpsc::channel();
    let mut snapshot = crate::scroll_window::tests::snapshot();
    snapshot.server_capabilities = vec![
        factory_core::INTENT_STATE_CAPABILITY.into(),
        desktop_reads::SCROLL_CAPABILITY.into(),
        DESKTOP_PRESENCE_CAPABILITY.into(),
    ];
    let view = crate::scroll_window::tests::page(&snapshot, 25);
    let app = Router::new().fallback(move |OriginalUri(uri): OriginalUri| {
        let view = view.clone();
        let online = up.load(Ordering::SeqCst);
        let path = uri.path().to_string();
        tx.send(path.clone()).unwrap();
        async move {
            if !online {
                return StatusCode::BAD_GATEWAY.into_response();
            }
            match path.as_str() {
                "/v1/desktop/presence" => Json(DesktopPresence {
                    connected_desktops: None,
                    runners: vec![],
                    server_resources: None,
                    runner_activity: None,
                    runner_work: None,
                    instances: vec![],
                    clients: vec![],
                    project_sync: None,
                })
                .into_response(),
                "/v1/desktop/view" => Json(view).into_response(),
                "/v1/desktop/events/stream" => std::future::pending().await,
                path if path.ends_with("/local-sync") => Json(project_sync::CheckoutState {
                    head: None,
                    branch: "main".into(),
                    conflicted: false,
                })
                .into_response(),
                _ => Json(()).into_response(),
            }
        }
    });
    let listener = backend
        .runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = backend
        .runtime
        .spawn(async move { axum::serve(listener, app).await.unwrap() });
    let desktop = RequestId::new();
    let client = FactoryClient::new_desktop(&url, &"x".repeat(32), desktop).unwrap();
    {
        let mut shared = backend.shared.borrow_mut();
        shared.client = Some(client);
        shared.desktop_id = Some(desktop);
        shared.revision += 1;
    }
    backend.sync_connection();
    let project = ProjectId::new();
    let second = backend.project_window(egui::Context::default(), project);
    let dir = tempfile::tempdir().unwrap();
    backend.configure_local_copies(
        &url,
        &[crate::persistence::LocalCopy {
            server: url.clone(),
            project,
            path: dir.path().join("checkout").to_string_lossy().into(),
            import_existing: false,
        }],
    );
    let common = backend.shared.borrow().reads.clone();
    let offline = || {
        for window in [&backend, &second] {
            loop {
                match window
                    .rx
                    .recv_timeout(Duration::from_secs(3))
                    .unwrap()
                    .event
                {
                    Event::PresenceFailure(_) => break,
                    Event::LocalSyncFailure(_, reason) => panic!("{reason}"),
                    Event::DesktopViewFailed(_, reason) => panic!("{reason}"),
                    _ => {}
                }
            }
        }
        assert!(!*common.online.borrow());
        let tasks = common.tasks.lock().unwrap();
        assert!(
            tasks.feed.is_none()
                && tasks.models.is_none()
                && tasks.metadata.is_none()
                && tasks.usage.is_none()
        );
    };
    offline();
    assert_eq!(requests.recv().unwrap(), "/v1/desktop/presence");
    for pass in 0..2 {
        common.sync.project(project);
        second.project_sync_status(project, pass, false);
        common.models_changed.send_replace(());
        common.usage_changed.send_replace(());
        each_reader(&common.subscribers, |reader| {
            reader.dirty.send_modify(|n| *n += 1)
        });
        let unexpected = requests.recv_timeout(Duration::from_millis(350));
        assert!(
            matches!(unexpected, Err(mpsc::RecvTimeoutError::Timeout)),
            "Offline pass {pass}: {unexpected:?}"
        );
        reachable.store(true, Ordering::SeqCst);
        common.presence_changed.send_replace(());
        assert_eq!(
            requests.recv_timeout(Duration::from_secs(3)).unwrap(),
            "/v1/desktop/presence"
        );
        let mut expected = vec![
            "/desktop/view",
            "/desktop/view",
            "/local-sync",
            "/local-targets",
            "/models/usage",
            "/model-settings/setup",
            "/sync-status",
        ];
        let end = std::time::Instant::now() + Duration::from_secs(4);
        while !expected.is_empty() {
            let path = requests
                .recv_timeout(end.saturating_duration_since(std::time::Instant::now()))
                .unwrap_or_else(|_| panic!("missing requests: {expected:?}"));
            if let Some(i) = expected.iter().position(|suffix| path.ends_with(suffix)) {
                expected.swap_remove(i);
            }
        }
        if pass == 0 {
            reachable.store(false, Ordering::SeqCst);
            common.presence_changed.send_replace(());
            offline();
            requests.try_iter().for_each(drop);
        }
    }
    server.abort();
}

#[test]
fn offline_manual_takeover_survives_worker_shutdown() {
    let mut backend = Backend::new(egui::Context::default());
    let desktop = RequestId::new();
    let project = ProjectId::new();
    let dir = tempfile::tempdir().unwrap();
    crate::personal_checkout::git(dir.path(), &["init", "-b", "main"]).unwrap();
    let path = dir.path().to_str().unwrap();
    let server = "http://127.0.0.1:1";
    backend.desktop_id = Some(desktop);
    backend.client = Some(FactoryClient::new_desktop(server, &"x".repeat(32), desktop).unwrap());
    backend.configure_local_copies(
        server,
        &[crate::persistence::LocalCopy {
            server: server.into(),
            project,
            path: path.into(),
            import_existing: false,
        }],
    );
    let saved = backend.take_over_local(project, path.into(), desktop);
    backend.disconnect();
    backend.runtime.block_on(saved).unwrap();
    assert!(backend.rx.try_recv().is_err());
    let mut restarted = crate::personal_checkout::QuietPeriod::default();
    let now = std::time::Instant::now();
    restarted
        .observe_saved(path, &format!("{project}/{desktop}"), Some(42), now, 100)
        .unwrap();
    assert_eq!(restarted.wake_at(), Some(now));
}
