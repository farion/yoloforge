#[test]
fn engineer_cleanup_skips_native_delete_only_for_an_unstarted_root() {
    use factory_core::{CommandId, ExecutionProfile, RunnerId, SessionContinuation, StreamId};
    use serde_json::json;

    let mut command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"failed", "created_unix_ms":1,
        "agent_spec":{"role":factory_protocol::releases::AGENT_ROLE,"prompt":"Engineer", "profile":ExecutionProfile::default()}
    })).unwrap();
    assert!(engineer_session_never_created(&command, None));
    assert!(engineer_session_never_created(&command, Some(false)));
    assert!(!engineer_session_never_created(&command, Some(true)));

    let root = command.id;
    command.id = CommandId::new();
    command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root,
        previous_command_id: root,
    });
    assert!(!engineer_session_never_created(&command, None));
    assert!(!engineer_session_never_created(&command, Some(false)));
}
