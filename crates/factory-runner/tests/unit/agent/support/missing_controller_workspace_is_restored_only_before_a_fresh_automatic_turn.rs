#[test]
fn missing_controller_workspace_is_restored_only_before_a_fresh_automatic_turn() {
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
        "ownership_epoch": 1, "kind": "run_agent", "state": "accepted", "created_unix_ms": 1,
        "agent_spec": {"role": "reviewer", "read_only": true, "prompt": "review",
            "profile": ExecutionProfile::default()}
    }))
    .unwrap();
    assert!(restore_controller_workspace(&command, false, false));
    assert!(!restore_controller_workspace(&command, true, false));
    assert!(!restore_controller_workspace(&command, false, true));
    for role in ["direct", "implementer", ""] {
        command.agent_spec.as_mut().unwrap().role = role.into();
        assert!(!restore_controller_workspace(&command, false, false));
    }
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = "reviewer".into();
    spec.continuation = Some(SessionContinuation {
        root_command_id: CommandId::new(),
        previous_command_id: CommandId::new(),
    });
    assert!(!restore_controller_workspace(&command, false, false));
    command.agent_spec.as_mut().unwrap().continuation = None;
    command.agent_spec.as_mut().unwrap().manual_turn = true;
    assert!(!restore_controller_workspace(&command, false, false));
    command.agent_spec.as_mut().unwrap().manual_turn = false;
    command.agent_spec.as_mut().unwrap().discussion = true;
    assert!(!restore_controller_workspace(&command, false, false));
    command.agent_spec.as_mut().unwrap().discussion = false;
    command.agent_spec.as_mut().unwrap().read_only = false;
    assert!(!restore_controller_workspace(&command, false, false));
}
