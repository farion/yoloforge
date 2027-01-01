#[test]
fn conversational_archive_delivery_is_not_a_native_turn_gate() {
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"role":directs::ROLE,"prompt":"continue","profile":ExecutionProfile::default()}
    })).unwrap();
    assert!(background_archive(&command));
    for role in [
        "implementer",
        "reviewer",
        releases::AGENT_ROLE,
        "orchestrator",
        MERGER_ROLE,
    ] {
        let spec = command.agent_spec.as_mut().unwrap();
        spec.role = role.into();
        assert!(
            !background_archive(&command),
            "{role}: automatic work retains its publication gate"
        );
    }
    command.agent_spec.as_mut().unwrap().role = "implementer".into();
    command.agent_spec.as_mut().unwrap().defer_publication = true;
    command.agent_spec.as_mut().unwrap().factory_handoff = true;
    assert!(background_archive(&command));
    command.agent_spec.as_mut().unwrap().factory_handoff = false;
    assert!(!background_archive(&command));
    command.agent_spec.as_mut().unwrap().discussion = true;
    assert!(background_archive(&command));
    command.agent_spec.as_mut().unwrap().discussion = false;
    command.agent_spec.as_mut().unwrap().manual_turn = true;
    assert!(background_archive(&command));
    command.kind = CommandKind::PrepareWorkspace;
    assert!(!background_archive(&command));
}
