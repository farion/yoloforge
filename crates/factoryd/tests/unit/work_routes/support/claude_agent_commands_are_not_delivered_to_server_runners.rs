fn agent_command() -> RunnerCommand {
    RunnerCommand {
        id: CommandId::new(),
        intent_key: None,
        stream_id: StreamId::new(),
        runner_id: RunnerId::new(),
        ownership_epoch: 1,
        kind: CommandKind::RunAgent,
        state: CommandState::Pending,
        result: None,
        workspace_spec: None,
        agent_progress: None,
        created_unix_ms: 1,
        agent_spec: Some(
            serde_json::from_value(serde_json::json!({
                "role":"reviewer", "prompt":"review", "profile": {
                    "toolchain":"", "start_command":"", "test_command":"",
                    "provider_id":factory_protocol::models::CLAUDE_AGENT_ACCESS, "model_id":"sonnet"
                }
            }))
            .unwrap(),
        ),
    }
}

#[test]
fn claude_agent_commands_are_not_delivered_to_server_runners() {
    let mut command = agent_command();
    assert!(runner_can_use_model(RunnerLocation::Local, &command));
    assert!(!runner_can_use_model(RunnerLocation::Server, &command));
    command.agent_spec.as_mut().unwrap().profile.provider_id = "factory-anthropic-example".into();
    assert!(runner_can_use_model(RunnerLocation::Server, &command));
}

#[test]
fn stateless_interrupts_revalidate_before_reusing_an_unchanged_inbox() {
    let wakes = crate::work_wakeup::Wakeups::default();
    let runner = RunnerId::new();
    let id = CommandId::new();
    let cached = crate::work_wakeup::RevisionRead::default();
    let revision = || wakes.interrupts.revision(runner);
    assert_eq!(
        interrupt_snapshot(&cached, revision(), true, || Ok(vec![id])).unwrap(),
        vec![id]
    );
    wakes.wake(runner);
    assert_eq!(
        interrupt_snapshot(&cached, revision(), true, || panic!("unrelated")).unwrap(),
        vec![id]
    );
    assert!(matches!(
        interrupt_snapshot(&cached, revision(), false, || panic!("revoked")),
        Err(StoreError::Forbidden(_))
    ));
    wakes.interrupts.wake(runner);
    assert!(interrupt_snapshot(&cached, revision(), true, || Ok(vec![]))
        .unwrap()
        .is_empty());
}
