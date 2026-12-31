#[test]
fn stateless_failed_implementer_continuation_does_not_wait_for_archive_delivery() {
    let mut parent: RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
        "agent_spec":{"role":"implementer","prompt":"Implement","profile":ExecutionProfile::default()}
    })).unwrap();
    assert!(
        !continuation_requires_archive(&parent, true, false, false),
        "Automatic recovery must not reintroduce the archive gate at final admission"
    );
    assert!(continuation_requires_archive(&parent, false, false, false));
    parent.agent_spec.as_mut().unwrap().manual_turn = true;
    assert!(!continuation_requires_archive(&parent, true, true, false));
    for role in ["reviewer", "orchestrator", MERGER_ROLE] {
        let spec = parent.agent_spec.as_mut().unwrap();
        spec.role = role.into();
        spec.manual_turn = false;
        spec.read_only = true;
        assert!(
            continuation_requires_archive(&parent, true, false, false),
            "Recovery does not bypass automatic review/integration requirements: {role}"
        );
    }
}
