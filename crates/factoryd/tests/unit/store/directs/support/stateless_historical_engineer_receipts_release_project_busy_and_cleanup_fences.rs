#[test]
fn stateless_historical_engineer_receipts_release_project_busy_and_cleanup_fences() {
    // Regression: the visible Direct has moved to another stream, while an old
    // accepted Engineer still has its durable terminal result. Neither clearing
    // nor follow-up admission may have to revisit that old Direct in the UI.
    assert!(RECONCILE_SCOPE.contains("OR d.release_agent"));
    assert!(RECONCILE_SCOPE.contains("agent.command_id=c.id AND agent.role='release-agent'"));
    assert!(RECONCILE_SCOPE.contains("NOT d.deleted AND d.current_command_id=c.id"));
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"accepted", "created_unix_ms":1
    }))
    .unwrap();
    let owner: Workstream = serde_json::from_value(serde_json::json!({
        "id":command.stream_id, "project_id":ProjectId::new(), "runner_id":command.runner_id,
        "ownership_epoch":1, "revision":1, "goal":"Old Engineer", "branch":"engineer",
        "status":"running", "created_unix_ms":1, "ticket_ids":[]
    }))
    .unwrap();
    for (phase, state) in [
        (AgentPhase::Succeeded, CommandState::Succeeded),
        (AgentPhase::Failed, CommandState::Failed),
    ] {
        command.state = CommandState::Accepted;
        let receipt = AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase,
            summary: "Old native turn completed".into(),
        };
        command.agent_progress = Some(receipt.clone());
        command.result = None;
        assert_eq!(terminal_command_state(&command, &owner, false), None);
        command.result = Some(CommandOutput::Agent { agent: receipt });
        assert_eq!(
            terminal_command_state(&command, &owner, true),
            None,
            "Native questions, incomplete archives and active work remain protected"
        );
        command.state = terminal_command_state(&command, &owner, false).unwrap();
        assert_eq!(command.state, state);
        assert!(
            !matches!(
                command.state,
                CommandState::Pending | CommandState::Accepted
            ),
            "A reconciled historical turn no longer blocks project admission or clearing"
        );
        assert!(terminal_stream_state(&command, &owner, false).is_some());
        assert_eq!(terminal_command_state(&command, &owner, false), None);
    }
}
