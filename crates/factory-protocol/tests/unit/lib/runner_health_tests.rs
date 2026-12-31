use super::*;

#[test]
fn retry_policy_comes_only_from_the_producer() {
    for operation in [
        "Result delivery 123",
        "Command receive",
        "Command wait 123",
        "Command 123",
        "Original input cleanup",
        "Agent session deletion",
        "Direct cleanup",
        "Input file cleanup",
        "Session archive import",
        "Runner maintenance",
        "Workspace storage",
    ] {
        for message in [
            "Uploading snapshot bundle for command 123: Factory nicht erreichbar",
            "Reading session: OpenCode read transport unavailable",
            "HTTP 503",
        ] {
            for retrying in [None, Some(false), Some(true)] {
                let issue = RunnerIssue {
                    operation: operation.into(),
                    message: message.into(),
                    retrying,
                };
                assert_eq!(issue.automatically_retried(), retrying == Some(true));
                assert_eq!(
                    issue.is_result_delivery(),
                    operation == "Result delivery 123"
                );
                let encoded = serde_json::to_value(&issue).unwrap();
                assert_eq!(
                    serde_json::from_value::<RunnerIssue>(encoded).unwrap(),
                    issue
                );
            }
        }
    }
}

#[test]
fn runner_health_reports_are_bounded() {
    let issue = RunnerIssue {
        retrying: Some(false),
        operation: "Snapshot upload".into(),
        message: "HTTP 500".into(),
    };
    assert!(issue.valid());
    assert!(!RunnerIssue {
        message: String::new(),
        ..issue.clone()
    }
    .valid());
    assert!(!RunnerIssue {
        message: "x".repeat(4097),
        ..issue
    }
    .valid());
}

#[test]
fn registration_has_no_feature_negotiation_or_downgrade_schema() {
    let current = serde_json::json!({
        "registration_id": RegistrationId::new(), "boot_id": BootId::new(), "heartbeat_seconds": 10
    });
    let registration: Registration = serde_json::from_value(current.clone()).unwrap();
    assert_eq!(serde_json::to_value(registration).unwrap(), current);
    for field in [
        "runner_presence",
        "runner_health",
        "runner_health_retrying",
        "claude_catalog",
        "claude_usage",
        "resource_telemetry",
    ] {
        for enabled in [false, true] {
            let mut old = current.clone();
            old[field] = serde_json::json!(enabled);
            assert!(
                serde_json::from_value::<Registration>(old).is_err(),
                "{field}"
            );
        }
    }
    for required in ["registration_id", "boot_id", "heartbeat_seconds"] {
        let mut incomplete = current.clone();
        incomplete.as_object_mut().unwrap().remove(required);
        assert!(
            serde_json::from_value::<Registration>(incomplete).is_err(),
            "{required}"
        );
    }
}
