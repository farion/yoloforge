#[test]
fn mcp_registration_retries_transient_http_errors_but_not_permissions() {
    for (status, retry) in [
        (408, true),
        (429, true),
        (500, true),
        (503, true),
        (400, false),
        (401, false),
        (403, false),
        (404, false),
    ] {
        let error = anyhow::Error::new(McpRegistrationRejected(
            StatusCode::from_u16(status).unwrap(),
        ));
        assert_eq!(retryable_mcp_registration(&error), retry);
        assert!(error.to_string().contains(&status.to_string()));
    }
}
