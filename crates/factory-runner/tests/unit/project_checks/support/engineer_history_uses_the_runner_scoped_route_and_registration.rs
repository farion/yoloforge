#[tokio::test]
async fn engineer_history_uses_the_runner_scoped_route_and_registration() {
    use axum::{
        http::{HeaderMap, StatusCode},
        routing::get,
        Json, Router,
    };
    let runner = RunnerId::new();
    let command = CommandId::new();
    let registration = RegistrationId::new();
    let expected = registration.to_string();
    let app = Router::new()
        .route(
            &format!("/v1/runners/{runner}/commands/{command}/validations"),
            get(move |headers: HeaderMap| {
                let expected = expected.clone();
                async move {
                    assert_eq!(
                        headers.get(factory_protocol::RUNNER_HEADER).unwrap(),
                        expected.as_str()
                    );
                    assert!(headers.get("authorization").is_some());
                    Json(serde_json::json!([]))
                }
            }),
        )
        .fallback(|| async { StatusCode::FORBIDDEN });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        &"t".repeat(32),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    assert!(client
        .runner_project_check_runs(runner, registration, command)
        .await
        .unwrap()
        .is_empty());
    server.abort();
}
