#[test]
fn stateless_queued_chat_prompts_skip_only_cancelled_predecessors_without_a_session() {
    use factory_core::{CommandId, ExecutionProfile, RunnerId, SessionContinuation, StreamId};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
        "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"cancelled",
            "profile":ExecutionProfile::default()}
    }))
    .unwrap();
    assert_eq!(predecessor_after_unsent_turn(&command,true),None,
        "The next queued prompt starts its own session when the first prompt was cancelled before startup");
    assert_eq!(
        predecessor_after_unsent_turn(&command, false),
        Some(command.id),
        "Never discard an existing native conversation based on a failure phase"
    );
    let previous = CommandId::new();
    command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: previous,
        previous_command_id: previous,
    });
    assert_eq!(
        predecessor_after_unsent_turn(&command, true),
        Some(previous),
        "A cancelled unsent continuation cannot become a missing journal prerequisite"
    );
}
