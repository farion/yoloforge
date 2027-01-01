use super::*;

#[test]
fn client_operating_system_is_optional_and_validated() {
    let mut headers = HeaderMap::new();
    assert_eq!(reported_operating_system(&headers), None);
    for os in ["Linux", "Windows", "macOS", "FreeBSD"] {
        headers.insert("x-factory-client-os", os.parse().unwrap());
        assert_eq!(reported_operating_system(&headers).as_deref(), Some(os));
    }
    for os in ["", "   ", "<script>", &"a".repeat(81)] {
        headers.insert("x-factory-client-os", os.parse().unwrap());
        assert_eq!(reported_operating_system(&headers), None);
    }
}

#[tokio::test]
async fn client_registry_is_bounded_expires_and_excludes_runner_credentials() {
    let app = App {
        runner_background: Default::default(),
        runner_catalog_background: Default::default(),
        runner_mutations: Default::default(),
        releases: Default::default(),
        snapshot_work: crate::snapshot_work::Gate::new(2),
        live_pages: Default::default(),
        bundle_uploads: Arc::new(tokio::sync::Semaphore::new(1)),
        file_previews: Default::default(),
        runner_diagnostics: Default::default(),
        sync_cli: Default::default(),
        registry: Arc::default(),
        token_hash: None,
        boot_id: BootId::new(),
        store: Store::open_test(std::path::Path::new(":memory:")).unwrap(),
        stopping: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        mcp_probes: Default::default(),
    };
    let operator = Principal {
        role: DeviceRole::Operator,
        runner_id: None,
        device_id: Some(DeviceId::new()),
    };
    let mut headers = HeaderMap::new();
    headers.insert("x-factory-client-id", "invalid".parse().unwrap());
    observe_client(&app, &operator, &headers, None).await;
    assert!(app.registry.read().await.clients.is_empty());
    for _ in 0..520 {
        headers.insert(
            "x-factory-client-id",
            RequestId::new().to_string().parse().unwrap(),
        );
        observe_client(
            &app,
            &operator,
            &headers,
            Some("192.0.2.10".parse().unwrap()),
        )
        .await;
    }
    assert_eq!(app.registry.read().await.clients.len(), 512);
    assert!(app
        .registry
        .read()
        .await
        .clients
        .values()
        .all(|client| client.ip == Some("192.0.2.10".parse().unwrap())));
    {
        let mut registry = app.registry.write().await;
        for client in registry.clients.values_mut() {
            client.observed_unix_ms = 0;
        }
    }
    observe_client(&app, &operator, &headers, None).await;
    assert_eq!(app.registry.read().await.clients.len(), 1);
    let runner = Principal {
        role: DeviceRole::Runner,
        runner_id: Some(RunnerId::new()),
        device_id: Some(DeviceId::new()),
    };
    observe_client(&app, &runner, &headers, None).await;
    assert_eq!(app.registry.read().await.clients.len(), 1);
}

#[test]
fn observed_client_ip_comes_from_the_socket_not_untrusted_forwarded_headers() {
    let mut request = axum::http::Request::builder()
        .header("x-real-ip", "1.1.1.1")
        .header("x-forwarded-for", "1.0.0.1")
        .header("forwarded", "for=8.8.4.4")
        .body(axum::body::Body::empty())
        .unwrap();
    request
        .extensions_mut()
        .insert(TrustedClientProxy("10.0.0.5".parse().unwrap()));
    assert_eq!(
        ObservedAddresses::from_request(&request).observed_client,
        None
    );
    request.extensions_mut().insert(axum::extract::ConnectInfo(
        "[::ffff:8.8.8.8]:1234".parse::<SocketAddr>().unwrap(),
    ));
    assert_eq!(
        ObservedAddresses::from_request(&request).observed_client,
        "8.8.8.8".parse().ok()
    );
    request.extensions_mut().insert(axum::extract::ConnectInfo(
        "[2606:4700::42]:1234".parse::<SocketAddr>().unwrap(),
    ));
    assert_eq!(
        ObservedAddresses::from_request(&request).observed_client,
        "2606:4700::42".parse().ok()
    );
    request.extensions_mut().insert(axum::extract::ConnectInfo(
        "10.0.0.6:1234".parse::<SocketAddr>().unwrap(),
    ));
    let observed = ObservedAddresses::from_request(&request);
    assert_eq!(observed.observed_client, "10.0.0.6".parse().ok());
    assert_eq!(observed.peer, "10.0.0.6".parse().ok());
}
#[test]
fn stateless_one_shared_instance_can_host_the_whole_runner_inventory() {
    let runner = RunnerId::new();
    let mut report = ReportInstances {
        instances: vec![factory_protocol::OpenCodeInstance {
            runner_id: runner,
            id: "a".repeat(64),
            observed_unix_ms: 0,
            commands: (0..8192).map(|_| CommandId::new()).collect(),
        }],
    };
    assert!(valid_instances(runner, &report));
    assert!(!valid_instances(RunnerId::new(), &report));
    report.instances[0].commands.push(CommandId::new());
    assert!(!valid_instances(runner, &report));
}
