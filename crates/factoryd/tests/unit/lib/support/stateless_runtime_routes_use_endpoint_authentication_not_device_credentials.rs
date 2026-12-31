#[test]
fn stateless_runtime_routes_use_endpoint_authentication_not_device_credentials() {
    for prefix in [
        "mcp-runtime",
        "project-knowledge-runtime",
        "values-runtime",
        "runner-diagnostics-runtime",
        "chat-runtime",
    ] {
        assert!(
            uses_endpoint_authentication(&format!("/{prefix}/runner/command")),
            "{prefix} must reach its scoped grant authentication"
        );
        assert!(!uses_endpoint_authentication(&format!(
            "/{prefix}-other/runner/command"
        )));
    }
    for path in [
        "/v1/projects",
        "/v1/runners",
        "/v1/projects/project/releases",
        "/v1/projects/project/project-engineer",
        "/engineer-runtime",
    ] {
        assert!(
            !uses_endpoint_authentication(path),
            "{path} must retain device authentication"
        );
    }
}
