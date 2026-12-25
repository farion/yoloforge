use super::*;

#[test]
fn runner_retries_include_legacy_delivery_but_not_unrelated_execution_failures() {
    for operation in ["Result delivery 123", "Command 123"] {
        let issue = RunnerIssue { retrying: None, operation: operation.into(),
            message: "Uploading snapshot bundle for command 123: Factory nicht erreichbar".into() };
        assert!(issue.is_result_delivery());
        assert!(issue.automatically_retried());
    }
    for operation in ["Original input cleanup", "Agent session deletion", "Direct cleanup",
        "Input file cleanup", "Session archive import", "Runner maintenance"] {
        assert!(RunnerIssue { retrying: None, operation: operation.into(), message: "HTTP 503".into() }.automatically_retried());
    }
    assert!(RunnerIssue { retrying: None, operation: "Command 123".into(),
        message: "Reading session: OpenCode read transport unavailable".into() }.automatically_retried());
    for (operation, message) in [
        ("Workspace storage", "Workspace storage full"),
        ("Snapshot upload", "HTTP 500: bundle rejected"),
    ] {
        let issue = RunnerIssue { retrying: None, operation: operation.into(), message: message.into() };
        assert!(!issue.is_result_delivery());
        assert!(!issue.automatically_retried());
    }
}

#[test]
fn explicit_retry_state_overrides_legacy_names_and_error_messages() {
    for operation in ["New maintenance operation", "Command receive", "Command wait 123", "Command 123"] {
        for message in ["Factory nicht erreichbar", "Workspace storage full", "HTTP 503"] {
            let mut issue = RunnerIssue { operation: operation.into(), message: message.into(), retrying: Some(true) };
            assert!(issue.automatically_retried());
            let encoded = serde_json::to_value(&issue).unwrap();
            assert_eq!(serde_json::from_value::<RunnerIssue>(encoded).unwrap(), issue);
            issue.retrying = Some(false);
            assert!(!issue.automatically_retried());
        }
    }
    for operation in ["Command receive", "Command wait 123", "Command 123"] {
        let issue = RunnerIssue { operation: operation.into(),
            message: "Factory nicht erreichbar".into(), retrying: None };
        assert!(issue.automatically_retried());
    }
}

#[test]
fn runner_health_reports_are_bounded_and_optional_for_old_servers() {
    let issue = RunnerIssue { retrying: None, operation: "Snapshot upload".into(), message: "HTTP 500".into() };
    assert!(issue.valid());
    assert!(!RunnerIssue { message: String::new(), ..issue.clone() }.valid());
    assert!(!RunnerIssue { message: "x".repeat(4097), ..issue }.valid());
    let heartbeat = Heartbeat {
        issues: None, claude_catalog: None, claude_usage: None, resources: None,
        registration_id: RegistrationId::new(), opencode: OpenCodeStatus::NotConfigured,
    };
    assert!(serde_json::to_value(&heartbeat).unwrap().get("issues").is_none());
    assert!(serde_json::to_value(&heartbeat).unwrap().get("claude_usage").is_none());
    let registration: Registration = serde_json::from_value(serde_json::json!({
        "registration_id": RegistrationId::new(), "boot_id": BootId::new(), "heartbeat_seconds": 10
    })).unwrap();
    assert!(!registration.runner_health);
    assert!(!registration.runner_health_retrying);
    assert!(!registration.claude_usage);
}
