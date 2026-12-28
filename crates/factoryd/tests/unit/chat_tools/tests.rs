use super::*;

#[test]
fn stateless_server_logs_only_accept_bounded_log_query_fields() {
    let tool: Tool = serde_json::from_value(serde_json::json!({
        "action":"server_logs", "lines":20, "since_ms":1, "until_ms":2, "cursor":"boot:0"
    })).unwrap();
    assert!(matches!(tool, Tool::ServerLogs {lines:Some(20),..}));
    for field in ["project", "runner", "path", "command", "token"] {
        assert!(serde_json::from_value::<Tool>(serde_json::json!({
            "action":"server_logs", field:"not-allowed"
        })).is_err());
    }
    assert!(serde_json::from_value::<Tool>(serde_json::json!({"action":"server_logs"})).is_ok());
}

#[test]
fn stateless_chat_analysis_authentication_is_independent_of_runner_transport_availability() {
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let mut registry = Registry::default();
    registry.entries.insert(runner, Entry {
        input: RegisterRunner {
            id: runner, instance_id: InstanceId::new(), name: "Laptop".into(),
            location: RunnerLocation::Local, version: "test".into(),
            opencode: OpenCodeStatus::NotConfigured, capabilities: vec![],
        },
        registration, presence: Default::default(), departed: false,
        seen: Instant::now() - UNREACHABLE_AFTER, unix_ms: 0, registered_unix_ms: 0,
        issues: vec![], resources: None, claude_usage: None, ip: None, ping_ms: None,
        sync_activity: Default::default(), checkout_verification: Default::default(),
        sync_storage: Default::default(),
    });
    assert_eq!(registry.entries[&runner].connection(), ConnectionState::Unreachable);
    assert_eq!(analysis_registration(&registry, runner), Some(registration),
        "A valid grant must still reach Chat authentication while presence reconnects");
    assert_eq!(analysis_registration(&registry, RunnerId::new()), None);
    registry.entries.get_mut(&runner).unwrap().departed = true;
    assert_eq!(analysis_registration(&registry, runner), None);
    // Transport independence must not bypass the existing grant/project check.
    let route = include_str!("../../../src/chat_tools.rs");
    assert!(route.contains("store.chat_tool_project(runner,registration,command,&scope_token)"));
    assert!(route.contains("Ok(Err(e))=>return db_error(e,RequestId::new())"));
}
