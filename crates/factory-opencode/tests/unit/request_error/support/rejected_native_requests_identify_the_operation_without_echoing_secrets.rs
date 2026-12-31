#[test]
fn rejected_native_requests_identify_the_operation_without_echoing_secrets() {
    let error = RequestFailure::new(StatusCode::BAD_REQUEST, Method::POST,
        "/api/session/ses_test/agent?location[directory]=private",
        br#"{"message":"secret","issues":[{"path":["agent"],"code":"invalid_type","input":"secret","message":"secret"}]}"#);
    let text = error.to_string();
    assert!(text.contains("400 POST /api/session/ses_test/agent"));
    assert!(text.contains("agent: invalid_type"));
    assert!(!text.contains("secret") && !text.contains("private"));
    assert!(error.permanent());
    for status in [408, 409, 425, 429, 500, 502, 503] {
        assert!(!RequestFailure::new(
            StatusCode::from_u16(status).unwrap(),
            Method::POST,
            "/api/session",
            b""
        )
        .permanent());
    }
}
