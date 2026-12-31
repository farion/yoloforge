use super::*;

#[test]
fn diagnostics_preserve_all_structured_issues_and_retry_policy() {
    let issues = vec![
        RunnerIssue {
            operation: "Workspace".into(),
            message: "Disk full".into(),
            retrying: Some(true),
        },
        RunnerIssue {
            operation: "Result delivery".into(),
            message: "Connection refused".into(),
            retrying: Some(false),
        },
        RunnerIssue {
            operation: "Startup".into(),
            message: "Executable missing".into(),
            retrying: None,
        },
    ];
    let value = serde_json::to_value(diagnostic_issues(&issues)).unwrap();
    assert_eq!(value, serde_json::to_value(&issues).unwrap());
    assert_eq!(diagnostic_issues(&[]), Vec::<RunnerIssue>::new());
}

#[test]
fn diagnostics_mask_issue_credentials_without_dropping_issues() {
    let issues = [RunnerIssue {
        operation: "Authorization failure".into(),
        message: "Bearer sensitive-value".into(),
        retrying: Some(true),
    }];
    let result = diagnostic_issues(&issues);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].retrying, Some(true));
    assert_eq!(
        result[0].operation,
        factory_protocol::runner_diagnostics::redact(&issues[0].operation)
    );
    assert_eq!(
        result[0].message,
        factory_protocol::runner_diagnostics::redact(&issues[0].message)
    );
    assert!(!serde_json::to_string(&result)
        .unwrap()
        .contains("sensitive-value"));
}
