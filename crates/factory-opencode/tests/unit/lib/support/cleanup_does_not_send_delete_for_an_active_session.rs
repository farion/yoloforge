#[tokio::test]
async fn cleanup_does_not_send_delete_for_an_active_session() {
    use axum::{routing::get, Json, Router};
    use serde_json::json;
    let server = Router::new()
        .route("/api/session/ses_owner", get(|| async { Json(json!({"data": {
            "id":"ses_owner", "metadata":{"factory_command":"owner"}, "location":{"directory":"/owned"}
        }})) }))
        .route("/api/session/active", get(|| async { Json(json!({"data":{"ses_owner":{}}})) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url, "cleanup-test".into()).unwrap();
    let error = client
        .delete_idle_factory_session("ses_owner", "owner", |session| {
            session["location"]["directory"] == "/owned"
        })
        .await
        .unwrap_err();
    server.abort();
    assert_eq!(error.to_string(), "OpenCode-Session ist noch aktiv");
}
