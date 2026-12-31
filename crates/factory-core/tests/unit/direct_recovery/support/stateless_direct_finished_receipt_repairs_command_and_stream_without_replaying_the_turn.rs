#[test]
fn stateless_direct_finished_receipt_repairs_command_and_stream_without_replaying_the_turn() {
    use crate::{AgentProgress, CommandId, ProjectId, RunnerId, StreamId};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":7, "kind":"run_agent", "state":"accepted", "created_unix_ms":1
    }))
    .unwrap();
    let mut owner: Workstream = serde_json::from_value(serde_json::json!({
        "id":command.stream_id, "project_id":ProjectId::new(), "runner_id":command.runner_id,
        "ownership_epoch":7, "revision":1, "goal":"Performance", "branch":"chat",
        "status":"running", "created_unix_ms":1, "ticket_ids":[]
    }))
    .unwrap();
    let identity = (
        command.id,
        command.stream_id,
        command.runner_id,
        command.ownership_epoch,
    );
    for phase in [
        AgentPhase::Starting,
        AgentPhase::Running,
        AgentPhase::WaitingInput,
        AgentPhase::Finalizing,
        AgentPhase::Unknown,
        AgentPhase::Interrupted,
        AgentPhase::Succeeded,
        AgentPhase::Failed,
    ] {
        let receipt = AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase,
            summary: "Visible answer".into(),
        };
        command.agent_progress = Some(receipt.clone());
        command.result = None;
        assert_eq!(
            terminal_command_state(&command, &owner, false),
            None,
            "Neither a visible answer nor terminal progress releases an active command"
        );
        command.result = Some(CommandOutput::Agent {
            agent: receipt.clone(),
        });
        let expected = match phase {
            AgentPhase::Succeeded => Some(CommandState::Succeeded),
            AgentPhase::Failed => Some(CommandState::Failed),
            _ => None,
        };
        assert_eq!(terminal_command_state(&command, &owner, false), expected);
        assert_eq!(terminal_command_state(&command, &owner, true), None,
            "A newer command, native question, incomplete archive or lifecycle operation protects execution");
        owner.ownership_epoch += 1;
        assert_eq!(terminal_command_state(&command, &owner, false), None);
        owner.ownership_epoch -= 1;
        let runner = owner.runner_id;
        owner.runner_id = RunnerId::new();
        assert_eq!(terminal_command_state(&command, &owner, false), None);
        owner.runner_id = runner;
        let stream = owner.id;
        owner.id = StreamId::new();
        assert_eq!(terminal_command_state(&command, &owner, false), None);
        owner.id = stream;
        for foreign_session in [false, true] {
            let mut foreign = receipt.clone();
            if foreign_session {
                foreign.session_id.push_str("_foreign");
            } else {
                foreign.message_id.push_str("_foreign");
            }
            command.result = Some(CommandOutput::Agent { agent: foreign });
            assert_eq!(terminal_command_state(&command, &owner, false), None);
        }
        command.result = Some(CommandOutput::Agent { agent: receipt });
        if let Some(state) = expected {
            assert_eq!(
                next_prompt(command.kind, command.state, false, false),
                NextPrompt::Wait
            );
            command.state = terminal_command_state(&command, &owner, false).unwrap();
            assert_eq!(command.state, state);
            assert_eq!(
                next_prompt(command.kind, command.state, false, false),
                NextPrompt::StartFollowup
            );
            let settled = terminal_stream_state(&command, &owner, false).unwrap();
            assert_eq!(
                settled,
                if state == CommandState::Succeeded {
                    StreamState::Review
                } else {
                    StreamState::Blocked
                }
            );
            owner.status = settled;
            assert_eq!(terminal_command_state(&command, &owner, false), None,
                "Repeated scheduler/admission passes must not execute or complete the old turn again");
            assert_eq!(terminal_stream_state(&command, &owner, false), None);
            assert_eq!(
                (
                    command.id,
                    command.stream_id,
                    command.runner_id,
                    command.ownership_epoch
                ),
                identity
            );
            command.state = CommandState::Accepted;
            owner.status = StreamState::Running;
        }
    }
}
