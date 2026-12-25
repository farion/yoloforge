#[test]
fn stateless_failed_implementation_recovery_never_waits_for_archive_delivery() {
    let source=include_str!("../../../../../src/store/workspace_recovery.rs");
    let selection=source.split("pub(super) fn tick").nth(1).unwrap()
        .split("let rows = stmt").next().unwrap();
    assert!(selection.contains("c.state='failed'"));
    assert!(selection.contains("cr.agent_phase='failed'"));
    assert!(!selection.contains("archive_status") && !selection.contains("final_scan_complete"),
        "A terminal failure already authorizes diagnosis; native history delivery is independent");
    let mut command:RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
        "agent_spec":{"role":"implementer","manual_turn":true,"prompt":"continue","profile":ExecutionProfile::default()},
        "result":{"agent":{"session_id":"ses_test","message_id":"msg_test","phase":"failed","summary":"Step interrupted"}}
    })).unwrap();
    assert!(diagnosable_agent_failure(&command),"A failed manual continuation is eligible before archive delivery");
    for state in [CommandState::Pending,CommandState::Accepted,CommandState::Succeeded] {
        command.state=state;
        assert!(!diagnosable_agent_failure(&command));
    }
    command.state=CommandState::Failed;
    command.agent_spec.as_mut().unwrap().read_only=true;
    assert!(!diagnosable_agent_failure(&command));
}
