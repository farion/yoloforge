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
            if timeout { std::future::pending::<()>().await; }
        });
        let client = OpenCodeClient::with_credentials(url, "test".into(), Duration::from_millis(100)).unwrap();
        let error = client.connect_local_mcp("/prepared", "yf-test", &["test".into()]).await.unwrap_err();
        assert!(retryable_mcp_registration(&error), "{error:#}");
        let cause = error.downcast_ref::<reqwest::Error>().expect("typed transport cause preserved");
        assert_eq!(cause.is_timeout(), timeout);
        assert!(format!("{error:#}").contains("yf-test"));
        assert!(error.chain().count() > 1);
        server.abort();
    }
}
