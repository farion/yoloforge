use super::*;

#[tokio::test]
async fn missing_current_routes_are_errors_not_legacy_success_values() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let settings = format!("/v1/tasks/{}/settings", TicketId::new());
    let oauth = "/v1/model-settings/accesses/factory-test/openai/oauth/complete";
    let expected = [settings.clone(), format!("{oauth}/attempt-1")];
    let server = tokio::spawn(async move {
        for path in expected {
            let (mut stream, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
                assert!(request.len() < 16384);
            }
            assert!(String::from_utf8_lossy(&request).starts_with(&format!("GET {path} HTTP/1.1")));
            let body = serde_json::json!({
                "code": "not_found", "message": "Route not found",
                "request_id": RequestId::new(), "current_revision": null,
            })
            .to_string();
            let response = format!("HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let client = FactoryClient::new(&endpoint, &"t".repeat(32)).unwrap();
    assert!(perform_request(&client, "GET", &settings, &Value::Null)
        .await
        .is_err());
    assert!(oauth_completion_status(
        &client,
        oauth,
        &serde_json::json!({"attempt_id":"attempt-1"})
    )
    .await
    .is_err());
    server.await.unwrap();
}
