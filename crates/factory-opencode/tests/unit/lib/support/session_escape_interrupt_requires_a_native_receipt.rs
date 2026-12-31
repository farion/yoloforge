#[tokio::test]
async fn session_escape_interrupt_requires_a_native_receipt() {
    use axum::{routing::post, Json, Router};
    for router in [
        Router::new(),
        Router::new().route(
            "/api/session/ses_test/interrupt",
            post(|| async { Json(serde_json::json!({"data":{}})) }),
        ),
    ] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = OpenCodeClient::from_credentials(
            format!("http://{}", listener.local_addr().unwrap()),
            "test".into(),
        )
        .unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        assert!(
            client.interrupt_turn("ses_test").await.is_err(),
            "A missing endpoint or malformed receipt must not silently settle ESC"
        );
        server.abort();
    }
}
