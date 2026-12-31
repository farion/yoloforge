use super::*;

#[test]
fn stateless_navigation_notifications_use_the_same_session_root_as_shell_storage() {
    let root = CommandId::new();
    let command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"prompt":"next","profile":ExecutionProfile::default(),"continuation":{
            "root_command_id":root,"previous_command_id":CommandId::new()}}
    }))
    .unwrap();
    let mut child = Subagent {
        session_id: "child".into(),
        parent_session_id: command.session_id(),
        title: "task".into(),
        complete: false,
        status: None,
        started_unix_ms: None,
        ended_unix_ms: None,
    };
    let (owner, sessions) =
        navigation_scope(command.session_root(), std::slice::from_ref(&child)).unwrap();
    assert_eq!(owner, root.to_string());
    assert!(sessions.contains("child") && sessions.contains(&command.session_id()));
    assert!(navigation_scope(command.session_root(), &[child.clone(), child.clone()]).is_err());
    child.parent_session_id = "other".into();
    assert!(navigation_scope(command.session_root(), &[child]).is_err());
}

#[test]
fn stateless_navigation_rejects_invented_end_times_and_foreign_statuses() {
    let mut body = NavigationReport {
        ownership_epoch: 1,
        observed_unix_ms: 20,
        sessions: vec![Subagent {
            session_id: "ses_child".into(),
            parent_session_id: "ses_main".into(),
            title: "Task".into(),
            complete: true,
            status: Some("working".into()),
            started_unix_ms: Some(1),
            ended_unix_ms: None,
        }],
        shells: vec![NativeShell {
            id: "sh_test".into(),
            session_id: "ses_child".into(),
            status: "running".into(),
            ..Default::default()
        }],
    };
    assert!(
        validate(&body).is_ok(),
        "Archive completeness is independent of working"
    );
    body.sessions[0].ended_unix_ms = Some(20);
    assert!(validate(&body).is_err());
    body.sessions[0].status = Some("succeeded".into());
    assert!(validate(&body).is_ok());
    body.shells[0].ended_unix_ms = Some(20);
    assert!(
        validate(&body).is_err(),
        "Agent completion cannot end a running shell"
    );
}

#[test]
fn stateless_navigation_output_pages_are_idempotent_contiguous_and_preserve_the_native_cursor() {
    let mut shell = NativeShell {
        output: "first".into(),
        output_cursor: 9,
        output_size: 30,
        ..Default::default()
    };
    assert_eq!(shell_delta(None, &shell).unwrap(), ("first", 9));
    assert_eq!(
        shell_delta(Some(9), &shell).unwrap(),
        ("", 9),
        "A retried receipt does not duplicate text"
    );
    shell.output_start = 9;
    shell.output_cursor = 22;
    shell.output = "second".into();
    assert_eq!(shell_delta(Some(9), &shell).unwrap(), ("second", 22));
    assert!(
        shell_delta(Some(5), &shell).is_err(),
        "Missing bytes cannot be silently skipped"
    );
    assert!(
        shell_delta(None, &shell).is_err(),
        "A restarted importer resumes from the saved cursor"
    );
}

#[test]
fn stateless_navigation_output_retries_are_fenced_inside_the_sql_write_and_nul_is_lossless() {
    assert!(include_str!("../../../postgres/189_session_navigation.sql")
        .contains("output BYTEA NOT NULL"));
    let shell = NativeShell {
        output: "before\0after".into(),
        output_cursor: 100,
        output_size: 100,
        ..Default::default()
    };
    assert_eq!(
        shell_delta(None, &shell).unwrap().0.as_bytes(),
        b"before\0after"
    );
}
