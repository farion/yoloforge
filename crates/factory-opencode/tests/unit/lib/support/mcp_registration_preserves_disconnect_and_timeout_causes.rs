#[tokio::test]
async fn mcp_registration_preserves_disconnect_and_timeout_causes() {
    for timeout in [false, true] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            // Read the request, then either drop the connection or hold it open.
            use tokio::io::AsyncReadExt;
            let mut buffer = [0; 4096];
            let _ = socket.read(&mut buffer).await;
            if timeout {
                std::future::pending::<()>().await;
            }
        });
        let client =
            OpenCodeClient::with_credentials(url, "test".into(), Duration::from_millis(100))
                .unwrap();
        let error = client
            .connect_mcp(
                "/prepared",
                "yf-test",
                serde_json::json!({"type":"local","command":["test"]}),
                Duration::from_millis(50),
            )
            .await
            .unwrap_err();
        assert!(retryable_mcp_registration(&error), "{error:#}");
        let cause = error
            .downcast_ref::<reqwest::Error>()
            .expect("typed transport cause preserved");
        assert_eq!(cause.is_timeout(), timeout);
        assert!(format!("{error:#}").contains("yf-test"));
        assert!(error.chain().count() > 1);
        server.abort();
    }
}

#[tokio::test]
async fn mcp_registration_bounds_tool_execution_for_both_transports() {
    use axum::{routing::put, Json, Router};
    use serde_json::{json, Value};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (tx, mut requests) = tokio::sync::mpsc::channel(2);
    let app = Router::new().route(
        "/api/experimental/mcp/{name}",
        put(move |Json(body): Json<Value>| async move {
            tx.send(body).await.unwrap();
            StatusCode::NO_CONTENT
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client =
        OpenCodeClient::with_credentials(url, "test".into(), Duration::from_secs(1)).unwrap();
    client
        .connect_local_mcp("/prepared", "yf-local", &["blender-mcp".into()])
        .await
        .unwrap();
    client
        .connect_remote_mcp(
            "/prepared",
            "yfr-remote",
            "https://example.invalid/mcp",
            "test",
        )
        .await
        .unwrap();
    for (transport, phase) in [("local", 5000), ("remote", 8000)] {
        let body = requests.try_recv().unwrap();
        assert_eq!(body["config"]["type"], transport);
        assert_eq!(
            body["config"]["timeout"],
            json!({"startup": phase, "catalog": phase, "execution": 300_000})
        );
    }
    server.abort();
}

#[tokio::test]
async fn remote_mcp_registration_outlives_the_session_read_timeout() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buffer = [0; 4096];
        assert!(socket.read(&mut buffer).await.unwrap() > 0);
        tokio::time::sleep(Duration::from_millis(180)).await;
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
    });
    let client =
        OpenCodeClient::with_credentials(url, "test".into(), Duration::from_millis(80)).unwrap();
    client
        .connect_remote_mcp(
            "/prepared",
            "yfr-test-4",
            "https://example.invalid/mcp",
            "test",
        )
        .await
        .unwrap();
    server.await.unwrap();
}
