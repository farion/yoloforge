#[test]
fn all_interactive_roles_keep_accepted_work_visible_until_factory_completion() {
    use serde_json::json;
    for role in [directs::ROLE, releases::AGENT_ROLE, "implementer"] {
        let mut command: RunnerCommand = serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"role":role,"prompt":"continue","profile":ExecutionProfile::default()}
        }))
        .unwrap();
        assert_eq!(state(&command, false, false), InteractiveState::Delivering);
        for phase in [
            AgentPhase::Running,
            AgentPhase::Succeeded,
            AgentPhase::Unknown,
            AgentPhase::Finalizing,
        ] {
            command.agent_progress = Some(AgentProgress {
                session_id: command.session_id(),
                message_id: agent_message_id(command.id),
                phase,
                summary: String::new(),
            });
            assert_ne!(state(&command, false, false), InteractiveState::Idle);
            assert_ne!(state(&command, true, false), InteractiveState::Idle);
            assert_eq!(state(&command, true, true), InteractiveState::NeedsInput);
        }
        command.state = CommandState::Succeeded;
        assert_eq!(state(&command, false, false), InteractiveState::Idle);
        assert_eq!(state(&command, true, false), InteractiveState::Delivering);
        for value in [
            state(&command, true, false),
            InteractiveState::Retry("HTTP 503".into()),
        ] {
            let wire = serde_json::to_value(&value).unwrap();
            assert_eq!(
                serde_json::from_value::<InteractiveState>(wire).unwrap(),
                value
            );
        }
    }
}
