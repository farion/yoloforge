use super::*;

#[tokio::test]
async fn stateless_presence_recovers_a_missed_project_head_without_repeated_git_work() {
    let common = CommonReads::default();
    let project = ProjectId::new();
    let wake = common.sync.register(project, "/checkout".into());
    let mut cache = CommonReadCache::default();
    cache.local_targets.insert(
        project,
        project_sync::TargetReport {
            name: "Desktop".into(),
            path: "/checkout".into(),
            commit: Some("old".into()),
            phase: project_sync::TargetPhase::Current,
            auto_submit_at_ms: None,
        },
    );
    let state = DesktopPresence {
        connected_desktops: None,
        runners: vec![],
        server_resources: None,
        runner_activity: None,
        runner_work: None,
        instances: vec![],
        clients: vec![],
        project_sync: Some(BTreeMap::from([(
            project,
            project_sync::HeaderProject {
                head: Some("new".into()),
                ..Default::default()
            },
        )])),
    };
    cache.observe_heads(&state, &common.sync);
    tokio::time::timeout(Duration::from_millis(100), wake.notified())
        .await
        .unwrap();
    cache.presence = Some(state.clone());
    cache.observe_heads(&state, &common.sync);
    assert!(
        tokio::time::timeout(Duration::from_millis(10), wake.notified())
            .await
            .is_err()
    );
}
use factory_protocol::provider_usage::ProviderUsage;

fn subscribe(common: &CommonReads, backend: &Backend) -> std::sync::Arc<ReadSubscriber> {
    let (dirty, _) = tokio::sync::watch::channel(0);
    common.subscribe(ReadSubscriber {
        sender: backend.sender(),
        scope: backend.desktop_scope.subscribe(),
        dirty,
    })
}

fn models() -> GlobalModels {
    let mut app = crate::tests::fixture();
    crate::model_settings::seed(&mut app, true);
    GlobalModels {
        setup: Ok(serde_json::json!({"managed":true})),
        settings: Some(Ok(app.models.factory.value.clone().unwrap())),
        statuses: BTreeMap::from([(
            "factory-test".into(),
            Ok(serde_json::json!({"state":"ready"})),
        )]),
        errors: BTreeMap::new(),
    }
}

#[test]
fn global_observations_replay_last_values_and_errors_to_new_windows() {
    let first = Backend::new(egui::Context::default());
    let second = first.project_window(egui::Context::default(), ProjectId::new());
    let common = CommonReads::default();
    let boot = BootId::new();
    let _a = subscribe(&common, &first);
    common.publish_models(boot, models());
    common.publish_usage(
        boot,
        Ok(vec![ProviderUsage {
            access_id: "account".into(),
            checked_unix_ms: Some(100),
            ..Default::default()
        }]),
    );
    let error = || Failure {
        message: "HTTP 503".into(),
        uncertain: false,
    };
    common.publish_usage(boot, Err(error()));
    let mut failed = models();
    failed.settings = Some(Err(error()));
    failed.statuses.clear();
    common.publish_models(boot, failed);
    let _b = subscribe(&common, &second);
    let Event::GlobalModels(observed_boot, data) = second.rx.try_recv().unwrap().event else {
        panic!("shared models");
    };
    assert_eq!(observed_boot, boot);
    assert_eq!(data.settings.unwrap().unwrap().revision, Revision(1));
    assert_eq!(
        data.statuses["factory-test"].as_ref().unwrap()["state"],
        "ready"
    );
    assert_eq!(data.errors["settings"], "HTTP 503");
    let Event::ProviderUsage(_, Ok(rows)) = second.rx.try_recv().unwrap().event else {
        panic!("last rows");
    };
    assert_eq!(rows[0].checked_unix_ms, Some(100));
    assert!(matches!(second.rx.try_recv().unwrap().event,
        Event::ProviderUsage(_, Err(error)) if error.message=="HTTP 503"));
    common.publish_usage(boot, Ok(Vec::new()));
    assert!(matches!(second.rx.try_recv().unwrap().event,
        Event::ProviderUsage(_, Ok(rows)) if rows.is_empty()));
    let third = first.project_window(egui::Context::default(), ProjectId::new());
    let _c = subscribe(&common, &third);
    let _ = third.rx.try_recv().unwrap();
    assert!(matches!(third.rx.try_recv().unwrap().event,
        Event::ProviderUsage(_, Ok(rows)) if rows.is_empty()));
    assert!(
        third.rx.try_recv().is_err(),
        "Successful empty observations replace old values and errors"
    );
}

#[test]
fn late_project_responses_cannot_overwrite_shared_infrastructure() {
    let first = Backend::new(egui::Context::default());
    let second = first.project_window(egui::Context::default(), ProjectId::new());
    let app = crate::tests::fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let common = CommonReads::default();
    let presence = DesktopPresence {
        connected_desktops: None,
        runners: Vec::new(),
        server_resources: None,
        runner_activity: Some(BTreeMap::new()),
        runner_work: Some(BTreeMap::new()),
        instances: Vec::new(),
        clients: Vec::new(),
        project_sync: None,
    };
    common.cached.lock().unwrap().presence = Some(presence);
    for backend in [&first, &second] {
        let view = crate::scroll_window::tests::page(&snapshot, 25);
        assert!(!view.snapshot.runners.is_empty());
        common.send_view(
            &backend.sender(),
            desktop_reads::ViewQuery::default(),
            view,
            Vec::new(),
        );
        let Event::DesktopView(_, view, _) = backend.rx.try_recv().unwrap().event else {
            panic!("view");
        };
        assert!(
            view.snapshot.runners.is_empty(),
            "The shared observation wins even when a view arrives later"
        );
        assert_eq!(view.rows.len(), 25, "Window-specific rows are preserved");
    }
}

#[test]
fn global_workers_are_single_per_connection_and_survive_the_originating_window() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let first = Backend::new(egui::Context::default());
    let second = first.project_window(egui::Context::default(), ProjectId::new());
    let common = first.shared.borrow().reads.clone();
    let a = subscribe(&common, &first);
    let _b = subscribe(&common, &second);
    let boot = BootId::new();
    let counts = std::sync::Arc::new(std::sync::Mutex::new(BTreeMap::<String, usize>::new()));
    let (endpoint, server) = first.runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let counts = counts.clone();
        let settings = serde_json::to_string(&models().settings.unwrap().unwrap()).unwrap();
        let server = tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut header = Vec::new();
                while !header.ends_with(b"\r\n\r\n") {
                    header.push(stream.read_u8().await.unwrap());
                    assert!(header.len() < 16384);
                }
                let text = String::from_utf8(header).unwrap();
                let path = text.split_whitespace().nth(1).unwrap();
                *counts.lock().unwrap().entry(path.into()).or_default() += 1;
                let body = match path {
                    "/v1/model-settings/setup" => r#"{"managed":true}"#,
                    "/v1/model-settings" => &settings,
                    "/v1/model-settings/accesses/factory-test/status" => r#"{"state":"ready"}"#,
                    "/v1/models/usage" => "[]",
                    _ => panic!("Unexpected global read: {path}"),
                };
                let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        (endpoint, AbortTask(server))
    });
    let client = FactoryClient::new(&endpoint, &"t".repeat(32)).unwrap();
    {
        let _entered = first.runtime.enter();
        let mut tasks = common.tasks.lock().unwrap();
        common.start_globals(&mut tasks, boot, &client);
        let ids = (
            tasks.models.as_ref().unwrap().0.id(),
            tasks.usage.as_ref().unwrap().0.id(),
        );
        common.start_globals(&mut tasks, boot, &client);
        assert_eq!(
            ids,
            (
                tasks.models.as_ref().unwrap().0.id(),
                tasks.usage.as_ref().unwrap().0.id()
            )
        );
    }
    for backend in [&first, &second] {
        let mut ready = (false, false);
        while !ready.0 || !ready.1 {
            match backend
                .rx
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .event
            {
                Event::GlobalModels(_, _) => ready.0 = true,
                Event::ProviderUsage(_, Ok(_)) => ready.1 = true,
                Event::ProviderUsage(_, Err(error)) => {
                    panic!("Initial quota read: {}", error.message)
                }
                _ => {}
            }
        }
    }
    assert_eq!(counts.lock().unwrap().values().copied().sum::<usize>(), 4);
    drop(a);
    drop(first);
    common.usage_changed.send_replace(());
    match second
        .rx
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .event
    {
        Event::ProviderUsage(_, Ok(_)) => {}
        Event::ProviderUsage(_, Err(error)) => panic!(
            "Quota read after closing the first window: {}",
            error.message
        ),
        event => panic!("Unexpected event: {:?}", std::mem::discriminant(&event)),
    }
    assert_eq!(counts.lock().unwrap()["/v1/models/usage"], 2);
    assert_eq!(counts.lock().unwrap()["/v1/model-settings"], 1);
    drop(server);
}

#[test]
fn factory_outages_are_shared_and_late_views_cannot_mark_one_window_online() {
    let first = Backend::new(egui::Context::default());
    let common = CommonReads::default();
    common.cached.lock().unwrap().presence_error = Some("HTTP 503".into());
    let _a = subscribe(&common, &first);
    assert!(matches!(first.rx.try_recv().unwrap().event,
        Event::PresenceFailure(error) if error=="HTTP 503"));
    let snapshot = crate::scroll_window::tests::snapshot();
    common.send_view(
        &first.sender(),
        desktop_reads::ViewQuery::default(),
        crate::scroll_window::tests::page(&snapshot, 25),
        Vec::new(),
    );
    assert!(
        first.rx.try_recv().is_err(),
        "a late view must not trigger online work while disconnected"
    );
}

#[test]
fn old_boot_reads_cannot_replace_the_active_connections_global_cache() {
    let common = CommonReads::default();
    let active = BootId::new();
    common.tasks.lock().unwrap().boot = Some(active);
    common.publish_models(active, models());
    common.publish_usage(active, Ok(Vec::new()));
    let old = BootId::new();
    common.publish_models(old, models());
    common.publish_usage(
        old,
        Err(Failure {
            message: "old server".into(),
            uncertain: false,
        }),
    );
    let cache = common.cached.lock().unwrap();
    assert_eq!(cache.models.as_ref().unwrap().0, active);
    assert_eq!(cache.usage.as_ref().unwrap().0, active);
    assert!(cache.usage.as_ref().unwrap().1.is_ok());
}

#[test]
fn provider_configuration_invalidates_all_windows_even_after_a_read_error() {
    let first = Backend::new(egui::Context::default());
    let second = first.project_window(egui::Context::default(), ProjectId::new());
    let common = first.shared.borrow().reads.clone();
    let _a = subscribe(&common, &first);
    let _b = subscribe(&common, &second);
    let boot = BootId::new();
    common.publish_usage(
        boot,
        Ok(vec![ProviderUsage {
            access_id: "changed".into(),
            ..Default::default()
        }]),
    );
    common.publish_usage(
        boot,
        Err(Failure {
            message: "HTTP 503".into(),
            uncertain: false,
        }),
    );
    for backend in [&first, &second] {
        while backend.rx.try_recv().is_ok() {}
    }
    first.invalidate_provider_usage("changed");
    for backend in [&first, &second] {
        assert!(matches!(backend.rx.try_recv().unwrap().event,
            Event::ProviderUsage(_, Ok(rows)) if rows.is_empty()));
        assert!(matches!(
            backend.rx.try_recv().unwrap().event,
            Event::ProviderUsage(_, Err(_))
        ));
    }
}

#[test]
fn view_errors_do_not_change_factory_reachability_but_shared_presence_does() {
    let mut app = crate::tests::fixture();
    app.online = true;
    app.backend.emit_for_test(Event::DesktopViewFailed(
        Default::default(),
        ClientError::InvalidResponse,
    ));
    app.receive();
    assert!(
        app.online,
        "A failed project query does not mean the Factory is offline"
    );
    app.backend
        .emit_for_test(Event::PresenceFailure("Factory HTTP 503".into()));
    app.receive();
    assert!(!app.online);
    assert!(app.header_presence.is_none());
    app.backend.emit_for_test(Event::Presence(DesktopPresence {
        connected_desktops: None,
        runners: Vec::new(),
        server_resources: None,
        runner_activity: Some(BTreeMap::new()),
        runner_work: Some(BTreeMap::new()),
        instances: Vec::new(),
        clients: Vec::new(),
        project_sync: None,
    }));
    app.receive();
    assert!(app.online);
    assert!(app.error.is_none());
}
