#[test]
fn stateless_direct_terminal_receipt_clears_stale_thinking_without_reexecution() {
    use crate::{CommandId, ProjectId, RunnerId, StreamId};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":7, "kind":"run_agent", "state":"succeeded", "created_unix_ms":1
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
    for (state, phase) in [
        (CommandState::Succeeded, AgentPhase::Succeeded),
        (CommandState::Failed, AgentPhase::Failed),
    ] {
        command.state = state;
        let receipt = AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase,
            summary: "Completed response".into(),
        };
        command.result = Some(CommandOutput::Agent {
            agent: receipt.clone(),
        });
        for stale_phase in [
            AgentPhase::Starting,
            AgentPhase::Running,
            AgentPhase::WaitingInput,
            AgentPhase::Finalizing,
            AgentPhase::Unknown,
        ] {
            command.agent_progress = Some(AgentProgress {
                phase: stale_phase,
                ..receipt.clone()
            });
            let before = command.clone();
            assert_eq!(
                terminal_agent_progress(&command, &owner, false),
                Some(&receipt)
            );
            assert_eq!(
                terminal_agent_progress(&command, &owner, true),
                None,
                "Active successors, pauses and compactions must remain protected"
            );
            owner.ownership_epoch += 1;
            assert_eq!(terminal_agent_progress(&command, &owner, false), None);
            owner.ownership_epoch -= 1;
            let runner = owner.runner_id;
            owner.runner_id = RunnerId::new();
            assert_eq!(terminal_agent_progress(&command, &owner, false), None);
            owner.runner_id = runner;
            let stream = owner.id;
            owner.id = StreamId::new();
            assert_eq!(terminal_agent_progress(&command, &owner, false), None);
            owner.id = stream;
            for foreign_session in [false, true] {
                let mut foreign = receipt.clone();
                if foreign_session {
                    foreign.session_id.push_str("_foreign");
                } else {
                    foreign.message_id.push_str("_foreign");
                }
                command.result = Some(CommandOutput::Agent { agent: foreign });
                assert_eq!(terminal_agent_progress(&command, &owner, false), None);
            }
            command.result = before.result;
            command.agent_progress = terminal_agent_progress(&command, &owner, false).cloned();
            assert_eq!(command.agent_progress, Some(receipt.clone()));
            assert_eq!(
                terminal_agent_progress(&command, &owner, false),
                None,
                "Repeated scheduler and prompt-admission passes emit no further correction"
            );
            assert_eq!(command.state, state);
            assert_eq!(
                (
                    command.id,
                    command.stream_id,
                    command.runner_id,
                    command.ownership_epoch
                ),
                identity
            );
            assert_eq!(
                next_prompt(command.kind, command.state, false, false),
                NextPrompt::StartFollowup
            );
        }
        command.agent_progress = None;
        assert_eq!(
            terminal_agent_progress(&command, &owner, false),
            Some(&receipt)
        );
        command.result = None;
        assert_eq!(terminal_agent_progress(&command, &owner, false), None);
        for other_state in [
            CommandState::Pending,
            CommandState::Accepted,
            if state == CommandState::Succeeded {
                CommandState::Failed
            } else {
                CommandState::Succeeded
            },
        ] {
            command.state = other_state;
            command.result = Some(CommandOutput::Agent {
                agent: receipt.clone(),
            });
            assert_eq!(
                terminal_agent_progress(&command, &owner, false),
                None,
                "Progress repair cannot complete an active command or contradict its result"
            );
        }
    }
}
