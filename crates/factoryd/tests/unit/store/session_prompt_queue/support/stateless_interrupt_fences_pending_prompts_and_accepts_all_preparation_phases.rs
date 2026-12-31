#[test]
fn stateless_interrupt_fences_pending_prompts_and_accepts_all_preparation_phases() {
    for state in [CommandState::Pending, CommandState::Accepted] {
        for phase in [
            None,
            Some(AgentPhase::Starting),
            Some(AgentPhase::Unknown),
            Some(AgentPhase::Running),
            Some(AgentPhase::WaitingInput),
            Some(AgentPhase::Finalizing),
        ] {
            let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
                "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
                "ownership_epoch":1,"kind":"run_agent","state":state,"created_unix_ms":1,
                "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"keep this input",
                    "profile":ExecutionProfile::default()}
            }))
            .unwrap();
            command.agent_progress = phase.map(|phase| AgentProgress {
                phase,
                session_id: command.session_id(),
                message_id: agent_message_id(command.id),
                summary: "preparing".into(),
            });
            let input = serde_json::to_value(&command.agent_spec).unwrap();
            assert!(session_interruptible(&command));
            assert_eq!(
                cancel_pending_prompt(&mut command),
                state == CommandState::Pending
            );
            assert_eq!(serde_json::to_value(&command.agent_spec).unwrap(), input);
            if state == CommandState::Pending {
                assert_eq!(command.state, CommandState::Failed);
                assert!(!session_interruptible(&command));
                assert!(!cancel_pending_prompt(&mut command));
            }
        }
    }
}
