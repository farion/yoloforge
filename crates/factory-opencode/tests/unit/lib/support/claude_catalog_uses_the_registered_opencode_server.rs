#[tokio::test]
async fn claude_catalog_uses_the_registered_opencode_server() {
    use axum::{
        http::{HeaderMap, StatusCode},
        routing::get,
        Json, Router,
    };
    let server = Router::new().route("/api/model", get(|headers: HeaderMap| async move {
        if headers.get("authorization").and_then(|value| value.to_str().ok())
            != Some("Basic b3BlbmNvZGU6Y2F0YWxvZy10ZXN0") {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(Json(serde_json::json!({"data":[{"providerID":"claude-agent","id":"runner-model","enabled":true}]})))
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url, "catalog-test".into()).unwrap();
    let result = client.claude_agent_models(None).await;
    server.abort();
    assert_eq!(result.unwrap(), ["runner-model"]);
}
