use crate::{CommandId, ProjectId, RunnerId, StreamId};

fn direct_turn(state: CommandState) -> (RunnerCommand, Workstream) {
    let command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":7, "kind":"run_agent", "state":state, "created_unix_ms":1
    }))
    .unwrap();
    let owner = serde_json::from_value(serde_json::json!({
        "id":command.stream_id, "project_id":ProjectId::new(), "runner_id":command.runner_id,
        "ownership_epoch":command.ownership_epoch, "revision":1, "goal":"Chat", "branch":"chat",
        "status":"running", "created_unix_ms":1, "ticket_ids":[]
    }))
    .unwrap();
    (command, owner)
}

#[test]
fn stateless_direct_finished_receipt_repairs_command_and_stream_without_replaying_the_turn() {
    let (mut command, mut owner) = direct_turn(CommandState::Accepted);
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

#[test]
fn stateless_direct_queue_only_admits_after_the_current_turn() {
    use CommandKind::*;
    use CommandState::*;
    use NextPrompt::*;
    for kind in [PrepareWorkspace, RunAgent] {
        for state in [Pending, Accepted] {
            assert_eq!(next_prompt(kind, state, true, false), Wait);
        }
    }
    assert_eq!(
        next_prompt(PrepareWorkspace, Succeeded, true, false),
        StartFirst
    );
    assert_eq!(next_prompt(PrepareWorkspace, Failed, false, false), Wait);
    assert_eq!(
        next_prompt(PrepareWorkspace, Failed, true, false),
        RetryPreparation
    );
    assert_eq!(next_prompt(RunAgent, Succeeded, false, true), Wait);
    assert_eq!(
        next_prompt(RunAgent, Succeeded, false, false),
        StartFollowup
    );
    assert_eq!(next_prompt(RunAgent, Failed, false, false), StartFollowup);
}

#[test]
fn stateless_direct_terminal_receipt_clears_stale_thinking_without_reexecution() {
    let (mut command, mut owner) = direct_turn(CommandState::Succeeded);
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

#[test]
fn stateless_direct_terminal_stream_reconciliation_preserves_active_turns_and_ownership() {
    let (mut command, mut owner) = direct_turn(CommandState::Succeeded);
    command.agent_progress = Some(AgentProgress {
        session_id: command.session_id(),
        message_id: agent_message_id(command.id),
        phase: AgentPhase::Succeeded,
        summary: "Visible final answer is not a command-result receipt".into(),
    });
    use CommandKind::{PrepareWorkspace, RunAgent};
    use CommandState::{Accepted, Failed, Pending, Succeeded};
    use StreamState::{Blocked, Idle, Review};
    for (kind, state, outcome) in [
        (PrepareWorkspace, Pending, None),
        (PrepareWorkspace, Accepted, None),
        (PrepareWorkspace, Succeeded, Some(Idle)),
        (PrepareWorkspace, Failed, Some(Blocked)),
        (RunAgent, Pending, None),
        (RunAgent, Accepted, None),
        (RunAgent, Succeeded, Some(Review)),
        (RunAgent, Failed, Some(Blocked)),
    ] {
        command.kind = kind;
        command.state = state;
        for (status, expected) in [
            (StreamState::Queued, outcome),
            (StreamState::Running, outcome),
            (StreamState::WaitingInput, outcome),
            (StreamState::Pausing, None),
            (StreamState::Paused, None),
            (Blocked, None),
            (Review, None),
            (Idle, None),
            (StreamState::Completed, None),
            (StreamState::Failed, None),
        ] {
            owner.status = status;
            assert_eq!(terminal_stream_state(&command, &owner, false), expected);
            if let Some(reconciled) = expected {
                let mut settled = owner.clone();
                settled.status = reconciled;
                assert_eq!(
                    terminal_stream_state(&command, &settled, false),
                    None,
                    "A second scheduler pass must not emit another correction"
                );
            }
            assert_eq!(
                terminal_stream_state(&command, &owner, true),
                None,
                "A newer pending/accepted command protects the stream"
            );
            owner.ownership_epoch += 1;
            assert_eq!(terminal_stream_state(&command, &owner, false), None);
            owner.ownership_epoch -= 1;
            let runner = owner.runner_id;
            owner.runner_id = RunnerId::new();
            assert_eq!(terminal_stream_state(&command, &owner, false), None);
            owner.runner_id = runner;
        }
    }
    command.state = CommandState::Succeeded;
    owner.status = StreamState::Running;
    owner.id = StreamId::new();
    assert_eq!(terminal_stream_state(&command, &owner, false), None);
}
