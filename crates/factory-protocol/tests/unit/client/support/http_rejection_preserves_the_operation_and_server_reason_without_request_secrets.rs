#[tokio::test]
async fn http_rejection_preserves_the_operation_and_server_reason_without_request_secrets() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/v1/runners/runner/commands/command/observe?private=not-for-logs",
        listener.local_addr().unwrap()
    );
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut request = [0; 4096];
        stream.read(&mut request).unwrap();
        let body = serde_json::to_string(&ApiError {
            code: ErrorCode::WorkConflict,
            message: "Command is already succeeded; reconcile current command state".into(),
            request_id: RequestId::new(),
            current_revision: None,
        })
        .unwrap();
        write!(stream, "HTTP/1.1 409 Conflict\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    });
    let response = reqwest::Client::new()
        .post(url)
        .bearer_auth("private-token")
        .body("private-request-body")
        .send()
        .await;
    let error = FactoryClient::decode::<serde_json::Value>(response)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ClientError::Http {
            code: Some(ErrorCode::WorkConflict),
            ..
        }
    ));
    let text = error.to_string();
    assert!(text.contains("/commands/command/observe"));
    assert!(text.contains("Command is already succeeded"));
    for secret in [
        "not-for-logs",
        "private-token",
        "private-request-body",
        "?private=",
    ] {
        assert!(!text.contains(secret));
    }
    let large = ApiError {
        code: ErrorCode::WorkConflict,
        message: "界".repeat(4096),
        request_id: RequestId::new(),
        current_revision: None,
    };
    let bounded = http_failure_detail("/operation", Some(&large));
    assert!(bounded.len() <= 3072);
    assert!(bounded.ends_with('…'));
    server.join().unwrap();
}
