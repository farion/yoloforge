#[tokio::test]
async fn management_timeout_is_not_reported_as_an_unreachable_factory() {
    // Keep an HTTP connection open without answering; no Factory service or DB.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let client = FactoryClient {
        gzip_reports: Default::default(),
        reports: std::sync::Arc::new(crate::client::report_stream::Streams::new(
            reqwest::Client::new(),
        )),
        command_changes: Default::default(),
        intent_documents: moka::sync::Cache::new(1),
        queue_wait_seconds: 0,
        queue_observer: None,
        http: Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(30))
            .build()
            .unwrap(),
        streams: Client::new(),
        bundles: Client::new(),
        base: format!("http://{}", listener.local_addr().unwrap()),
        ping_ms: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
        snapshot_uploads: Default::default(),
        git_headers: Default::default(),
    };
    let failure = client
        .management_request_detailed(
            "GET",
            "/v1/tasks/test/agent-log/orchestrator",
            &serde_json::Value::Null,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(failure.error, ClientError::RequestTimeout),
        "{failure:?}"
    );
    assert!(!failure.error.to_string().contains("nicht erreichbar"));
}
