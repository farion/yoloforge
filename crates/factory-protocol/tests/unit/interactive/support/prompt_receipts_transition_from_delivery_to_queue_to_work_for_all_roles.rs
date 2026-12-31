#[test]
fn prompt_receipts_transition_from_delivery_to_queue_to_work_for_all_roles() {
    for role in [directs::ROLE, releases::AGENT_ROLE, "implementer"] {
        let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"role":role,"prompt":"continue","profile":ExecutionProfile::default()}
        }))
        .unwrap();
        for (phase, summary, expected) in [
            (
                AgentPhase::Starting,
                "direct-start:send:",
                InteractiveState::Delivering,
            ),
            (
                AgentPhase::Starting,
                directs::PROMPT_DELIVERY_WAIT,
                InteractiveState::Delivering,
            ),
            (
                AgentPhase::Starting,
                directs::PROMPT_QUEUED_WAIT,
                InteractiveState::WaitingTurn,
            ),
            (
                AgentPhase::Running,
                "OpenCode execution active",
                InteractiveState::Working,
            ),
            (
                AgentPhase::Starting,
                directs::PROMPT_HISTORY_WAIT,
                InteractiveState::Delivering,
            ),
        ] {
            command.agent_progress = Some(AgentProgress {
                session_id: command.session_id(),
                message_id: agent_message_id(command.id),
                phase,
                summary: summary.into(),
            });
            assert_eq!(state(&command, false, false), expected, "{role}: {summary}");
            assert_eq!(state(&command, false, true), InteractiveState::NeedsInput);
        }
    }
}
