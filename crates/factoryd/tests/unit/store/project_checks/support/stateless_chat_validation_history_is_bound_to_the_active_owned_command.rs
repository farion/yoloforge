#[test]
fn stateless_chat_validation_history_is_bound_to_the_active_owned_command() {
    let runner = RunnerId::new();
    let owner = Workstream {
        id: StreamId::new(),
        project_id: ProjectId::new(),
        runner_id: runner,
        ownership_epoch: 3,
        revision: Revision(1),
        checkpoint: None,
        goal: String::new(),
        branch: String::new(),
        ticket_ids: vec![],
        status: StreamState::Running,
        created_unix_ms: 1,
    };
    let command=RunnerCommand {id:CommandId::new(),stream_id:owner.id,runner_id:runner,
        ownership_epoch:3,kind:CommandKind::RunAgent,state:CommandState::Accepted,intent_key:None,
        result:None,workspace_spec:None,agent_progress:None,created_unix_ms:1,
        agent_spec:Some(serde_json::from_value(serde_json::json!({
            "role":factory_protocol::directs::ROLE,"prompt":"","profile":ExecutionProfile::default()
        })).unwrap())};
    assert!(chat_validation_reader(runner, &command, &owner));
    assert!(!chat_validation_reader(RunnerId::new(), &command, &owner));
    let mut transferred = owner.clone();
    transferred.runner_id = RunnerId::new();
    assert!(!chat_validation_reader(runner, &command, &transferred));
    transferred = owner.clone();
    transferred.ownership_epoch += 1;
    assert!(!chat_validation_reader(runner, &command, &transferred));
    let mut finished = command.clone();
    finished.state = CommandState::Succeeded;
    assert!(!chat_validation_reader(runner, &finished, &owner));
    let mut worker = command.clone();
    worker.agent_spec.as_mut().unwrap().role.clear();
    assert!(!chat_validation_reader(runner, &worker, &owner));
    worker.agent_spec.as_mut().unwrap().role = factory_protocol::releases::AGENT_ROLE.into();
    assert!(!chat_validation_reader(runner, &worker, &owner));
}
