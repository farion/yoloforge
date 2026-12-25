#[test]
fn claude_agent_commands_are_not_delivered_to_server_runners() {
    let mut command = RunnerCommand {
        id: CommandId::new(), intent_key: None, stream_id: StreamId::new(), runner_id: RunnerId::new(),
        ownership_epoch: 1, kind: CommandKind::RunAgent, state: CommandState::Pending,
        result: None, workspace_spec: None, agent_progress: None, created_unix_ms: 1,
        agent_spec: Some(serde_json::from_value(serde_json::json!({
            "role":"reviewer", "prompt":"review", "profile": {
                "toolchain":"", "start_command":"", "test_command":"",
                "provider_id":factory_protocol::models::CLAUDE_AGENT_ACCESS, "model_id":"sonnet"
            }
        })).unwrap()),
    };
    assert!(runner_can_use_model(RunnerLocation::Local, &command));
    assert!(!runner_can_use_model(RunnerLocation::Server, &command));
    command.agent_spec.as_mut().unwrap().profile.provider_id = "factory-anthropic-example".into();
    assert!(runner_can_use_model(RunnerLocation::Server, &command));
}
