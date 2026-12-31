#[tokio::test]
async fn archive_and_excerpt_timeouts_are_retryable_observations_not_runner_failures() {
    use axum::{routing::get, Router};
    let app = Router::new().route(
        "/api/session/ses_test/message",
        get(|| async {
            std::future::pending::<()>().await;
            StatusCode::OK
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut client = OpenCodeClient::from_credentials(url, "test".into()).unwrap();
    client.client = Client::builder()
        .timeout(Duration::from_millis(50))
        .build()
        .unwrap();
    let errors = [
        client
            .archive_page("ses_test", Some("next-page"))
            .await
            .err()
            .unwrap(),
        client.excerpt("ses_test", "msg_test").await.err().unwrap(),
    ];
    server.abort();
    for error in errors {
        assert!(
            error.downcast_ref::<ObservationReadFailed>().is_some(),
            "{error:#}"
        );
    }
}
