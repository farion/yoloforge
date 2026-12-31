#[test]
fn stateless_chat_retries_after_directory_failure_without_continuing_a_missing_session() {
    use factory_core::{AgentPhase, CommandId, CommandOutput, RunnerId, StreamId};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
        "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"hello",
            "profile":factory_core::ExecutionProfile::default()}
    }))
    .unwrap();
    command.result = Some(CommandOutput::Agent {
        agent: factory_core::AgentProgress {
            session_id: command.session_id(),
            message_id: factory_core::agent_message_id(command.id),
            phase: AgentPhase::Failed,
            summary: format!(
                "{}missing-project",
                factory_protocol::directs::DIRECTORY_START_FAILED
            ),
        },
    });
    assert!(factory_protocol::directs::unsent_chat_turn(&command));
    assert_eq!(predecessor_after_unsent_turn(&command, false), None);
    if let Some(CommandOutput::Agent { agent }) = command.result.as_mut() {
        agent.summary = "Native model call failed".into();
    }
    assert!(
        !factory_protocol::directs::unsent_chat_turn(&command),
        "Ordinary failures must retain their native session"
    );
    assert_eq!(
        predecessor_after_unsent_turn(&command, false),
        Some(command.id)
    );
}
