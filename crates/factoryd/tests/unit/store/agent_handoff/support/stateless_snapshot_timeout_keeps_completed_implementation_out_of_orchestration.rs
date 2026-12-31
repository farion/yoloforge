#[test]
fn stateless_snapshot_timeout_keeps_completed_implementation_out_of_orchestration() {
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"succeeded", "created_unix_ms":1,
        "agent_spec":{"prompt":"Implement", "profile":ExecutionProfile::default(), "defer_publication":true},
        "result":{"agent":{
            "session_id":"session", "message_id":"message", "phase":"succeeded",
            "summary":format!("{PUBLICATION_BLOCKED_PREFIX}\nGit write-tree timed out after 30s\n\nAgentenergebnis:\nImplemented")
        }}
    })).unwrap();
    // Both handoff paths and command completion use this production decision.
    for _ in 0..3 {
        assert!(review_snapshot_retry_pending(&command));
        assert_eq!(
            TicketState::SnapshotRetry.overview(),
            IntentOverviewColumn::Validation
        );
        assert_eq!(
            TicketState::SnapshotRetry.lifecycle(),
            TicketState::InProgress
        );
        assert!(!TicketState::SnapshotRetry.permits("retry"));
        assert!(!TicketState::SnapshotRetry.permits("implement"));
        command = serde_json::from_slice(&serde_json::to_vec(&command).unwrap()).unwrap();
    }
    for state in [
        CommandState::Pending,
        CommandState::Accepted,
        CommandState::Failed,
    ] {
        let mut unfinished = command.clone();
        unfinished.state = state;
        assert!(!review_snapshot_retry_pending(&unfinished));
    }
    for role in ["reviewer", MERGER_ROLE] {
        let mut other = command.clone();
        other.agent_spec.as_mut().unwrap().role = role.into();
        assert!(!review_snapshot_retry_pending(&other));
    }
    let mut read_only = command.clone();
    read_only.agent_spec.as_mut().unwrap().read_only = true;
    assert!(!review_snapshot_retry_pending(&read_only));
    let Some(CommandOutput::Agent { agent }) = &mut command.result else {
        panic!()
    };
    agent.summary =
        format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot secured\n\nAgentenergebnis:\nImplemented");
    assert!(!review_snapshot_retry_pending(&command));
    assert!(recovered_handoff_ready(
        TicketState::ValidationQueued,
        command.state,
        true,
        true
    ));
    command.state = CommandState::Failed;
    assert!(!review_snapshot_retry_pending(&command));
}
