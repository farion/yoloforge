#[tokio::test]
async fn unchanged_session_permissions_are_read_only() {
    use axum::{routing::get, Json, Router};
    let rules = serde_json::json!([{"action":"read","resource":"*","decision":"allow"}]);
    let persisted = rules.clone();
    // No PATCH route: an unnecessary write would fail with HTTP 405.
    let app = Router::new().route(
        "/api/session/ses_permissions",
        get(move || {
            let permissions = persisted.clone();
            async move {
                Json(serde_json::json!({"data":{"id":"ses_permissions","permissions":permissions}}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(
        format!("http://{}", listener.local_addr().unwrap()),
        "test".into(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    client
        .ensure_session_permissions("ses_permissions", &rules)
        .await
        .unwrap();
    client
        .ensure_session_permissions("ses_permissions", &rules)
        .await
        .unwrap();
    server.abort();
}
