#[test]
fn stateless_handoff_resumes_the_same_saved_turn_without_replaying_work() {
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"accepted", "created_unix_ms":1,
        "agent_spec":{"role":"implementer", "factory_handoff":true, "defer_publication":true,
            "prompt":"Projekt pausieren/fortsetzen und Verbrauch, nicht Verlauf",
            "profile":ExecutionProfile::default()},
        "result":{"agent":{"session_id":"session", "message_id":"message", "phase":"succeeded",
            "summary":format!("{PUBLICATION_BLOCKED_PREFIX}\nSnapshot write timed out\n\nAgentenergebnis:\nExternal action already completed once")}}
    })).unwrap();
    let original = (command.id, command.stream_id, command.session_id(), command.agent_spec.clone());
    assert_eq!(snapshot_state(&command), SnapshotState::TurnRunning);
    command.state = CommandState::Succeeded;
    for _ in 0..3 {
        command = serde_json::from_slice(&serde_json::to_vec(&command).unwrap()).unwrap();
        assert_eq!(snapshot_state(&command), SnapshotState::Retry);
        assert_eq!((command.id, command.stream_id, command.session_id(), command.agent_spec.clone()), original);
    }
    let Some(CommandOutput::Agent { agent }) = &mut command.result else { panic!() };
    agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved\n\nAgentenergebnis:\nExternal action already completed once");
    command = serde_json::from_slice(&serde_json::to_vec(&command).unwrap()).unwrap();
    assert_eq!(snapshot_state(&command), SnapshotState::Ready);
    assert_eq!((command.id, command.stream_id, command.session_id(), command.agent_spec.clone()), original);
    assert!(!recovered_handoff_ready(TicketState::ValidationQueued, command.state, true, false),
        "A saved snapshot cannot substitute for acknowledgement");
    assert!(recovered_handoff_ready(TicketState::ValidationQueued, command.state, true, true));

    // The production release is a compare-and-set. Replayed scheduler passes
    // cannot emit a second handoff or create a new implementation command.
    let source = include_str!("../../../../../src/store/agent_handoff.rs");
    let advance = source.split("\npub(super) fn advance(").nth(1).unwrap()
        .split("fn handoff_answered(").next().unwrap();
    assert!(advance.contains("review_source=$2 AND held=1"));
    assert!(advance.contains("if released != 1 { continue; }"));
    assert!(!advance.contains("enqueue"));
    assert!(!advance.contains("queue_command"));
    assert!(advance.find("handoff_answered(tx").unwrap() < advance.find("SET held=0").unwrap());
}
