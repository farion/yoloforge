//! Receipt-based chat recovery and continuation admission. No I/O.
use crate::{agent_message_id, AgentPhase, AgentProgress, CommandKind, CommandOutput, CommandState, RunnerCommand, StreamState, Workstream};

/// Only a durable result receipt can repair a nonterminal command. Progress,
/// transcript excerpts and attention metadata are not execution receipts.
pub fn terminal_command_state(command: &RunnerCommand, owner: &Workstream, protected: bool) -> Option<CommandState> {
    if command.state != CommandState::Accepted { return None; }
    let agent = terminal_receipt(command, owner, protected)?;
    match agent.phase {
        AgentPhase::Succeeded => Some(CommandState::Succeeded),
        AgentPhase::Failed => Some(CommandState::Failed),
        _ => None,
    }
}

fn terminal_receipt<'a>(command: &'a RunnerCommand, owner: &Workstream, protected: bool) -> Option<&'a AgentProgress> {
    if protected || command.kind != CommandKind::RunAgent
        || owner.id != command.stream_id || owner.runner_id != command.runner_id
        || owner.ownership_epoch != command.ownership_epoch {
        return None;
    }
    let Some(CommandOutput::Agent { agent }) = &command.result else { return None; };
    if agent.session_id != command.session_id() || agent.message_id != agent_message_id(command.id) {
        return None;
    }
    matches!(agent.phase, AgentPhase::Succeeded | AgentPhase::Failed).then_some(agent)
}

/// A terminal command can still carry an old running/finalizing projection.
/// Repair only that projection, never the result, assignment or native session.
pub fn terminal_agent_progress<'a>(command: &'a RunnerCommand, owner: &Workstream, protected: bool) -> Option<&'a AgentProgress> {
    let agent = terminal_receipt(command, owner, protected)?;
    let compatible = matches!((command.state, agent.phase),
        (CommandState::Succeeded, AgentPhase::Succeeded) | (CommandState::Failed, AgentPhase::Failed));
    if compatible && command.agent_progress.as_ref() != Some(agent) {
        Some(agent)
    } else {
        None
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum NextPrompt { Wait, RetryPreparation, StartFirst, StartFollowup }

pub fn terminal_stream_state(command: &RunnerCommand, owner: &Workstream, active: bool) -> Option<StreamState> {
    if active || owner.id != command.stream_id || owner.runner_id != command.runner_id
        || owner.ownership_epoch != command.ownership_epoch
        || !matches!(owner.status, StreamState::Queued | StreamState::Running | StreamState::WaitingInput) {
        return None;
    }
    match command.state {
        CommandState::Succeeded => Some(if command.kind == CommandKind::PrepareWorkspace {
            StreamState::Idle
        } else { StreamState::Review }),
        CommandState::Failed => Some(StreamState::Blocked),
        CommandState::Pending | CommandState::Accepted => None,
    }
}

pub fn next_prompt(kind: CommandKind, state: CommandState, retry: bool, awaiting_publication: bool) -> NextPrompt {
    match (kind, state) {
        (_, CommandState::Pending | CommandState::Accepted) => NextPrompt::Wait,
        (CommandKind::PrepareWorkspace, CommandState::Succeeded) => NextPrompt::StartFirst,
        (CommandKind::PrepareWorkspace, CommandState::Failed) if retry => NextPrompt::RetryPreparation,
        (CommandKind::RunAgent, CommandState::Succeeded) if awaiting_publication => NextPrompt::Wait,
        (CommandKind::RunAgent, _) => NextPrompt::StartFollowup,
        _ => NextPrompt::Wait,
    }
}

#[test]
fn stateless_direct_terminal_receipt_clears_stale_thinking_without_reexecution() {
    use crate::{CommandId, ProjectId, RunnerId, StreamId};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":7, "kind":"run_agent", "state":"succeeded", "created_unix_ms":1
    })).unwrap();
    let mut owner: Workstream = serde_json::from_value(serde_json::json!({
        "id":command.stream_id, "project_id":ProjectId::new(), "runner_id":command.runner_id,
        "ownership_epoch":7, "revision":1, "goal":"Performance", "branch":"chat",
        "status":"running", "created_unix_ms":1, "ticket_ids":[]
    })).unwrap();
    let identity = (command.id, command.stream_id, command.runner_id, command.ownership_epoch);
    for (state, phase) in [(CommandState::Succeeded, AgentPhase::Succeeded),
        (CommandState::Failed, AgentPhase::Failed)] {
        command.state = state;
        let receipt = AgentProgress { session_id: command.session_id(),
            message_id: agent_message_id(command.id), phase, summary: "Completed response".into() };
        command.result = Some(CommandOutput::Agent { agent: receipt.clone() });
        for stale_phase in [AgentPhase::Starting, AgentPhase::Running, AgentPhase::WaitingInput,
            AgentPhase::Finalizing, AgentPhase::Unknown] {
            command.agent_progress = Some(AgentProgress { phase: stale_phase, ..receipt.clone() });
            let before = command.clone();
            assert_eq!(terminal_agent_progress(&command, &owner, false), Some(&receipt));
            assert_eq!(terminal_agent_progress(&command, &owner, true), None,
                "Active successors, pauses and compactions must remain protected");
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
                if foreign_session { foreign.session_id.push_str("_foreign"); }
                else { foreign.message_id.push_str("_foreign"); }
                command.result = Some(CommandOutput::Agent { agent: foreign });
                assert_eq!(terminal_agent_progress(&command, &owner, false), None);
            }
            command.result = before.result;
            command.agent_progress = terminal_agent_progress(&command, &owner, false).cloned();
            assert_eq!(command.agent_progress, Some(receipt.clone()));
            assert_eq!(terminal_agent_progress(&command, &owner, false), None,
                "Repeated scheduler and prompt-admission passes emit no further correction");
            assert_eq!(command.state, state);
            assert_eq!((command.id, command.stream_id, command.runner_id, command.ownership_epoch), identity);
            assert_eq!(next_prompt(command.kind, command.state, false, false), NextPrompt::StartFollowup);
        }
        command.agent_progress = None;
        assert_eq!(terminal_agent_progress(&command, &owner, false), Some(&receipt));
        command.result = None;
        assert_eq!(terminal_agent_progress(&command, &owner, false), None);
        for other_state in [CommandState::Pending, CommandState::Accepted,
            if state == CommandState::Succeeded { CommandState::Failed } else { CommandState::Succeeded }] {
            command.state = other_state;
            command.result = Some(CommandOutput::Agent { agent: receipt.clone() });
            assert_eq!(terminal_agent_progress(&command, &owner, false), None,
                "Progress repair cannot complete an active command or contradict its result");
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
    assert_eq!(next_prompt(PrepareWorkspace, Succeeded, true, false), StartFirst);
    assert_eq!(next_prompt(PrepareWorkspace, Failed, false, false), Wait);
    assert_eq!(next_prompt(PrepareWorkspace, Failed, true, false), RetryPreparation);
    assert_eq!(next_prompt(RunAgent, Succeeded, false, true), Wait);
    assert_eq!(next_prompt(RunAgent, Succeeded, false, false), StartFollowup);
    assert_eq!(next_prompt(RunAgent, Failed, false, false), StartFollowup);
}

#[test]
fn stateless_direct_terminal_stream_reconciliation_preserves_active_turns_and_ownership() {
    use crate::{agent_message_id, AgentPhase, AgentProgress, CommandId, ProjectId, RunnerId, StreamId};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"succeeded", "created_unix_ms":1
    })).unwrap();
    let mut owner: Workstream = serde_json::from_value(serde_json::json!({
        "id":command.stream_id, "project_id":ProjectId::new(), "runner_id":command.runner_id,
        "ownership_epoch":1, "revision":1, "goal":"Chat", "branch":"chat",
        "status":"running", "created_unix_ms":1, "ticket_ids":[]
    })).unwrap();
    command.agent_progress = Some(AgentProgress { session_id: command.session_id(),
        message_id: agent_message_id(command.id), phase: AgentPhase::Succeeded,
        summary: "Visible final answer is not a command-result receipt".into() });
    for kind in [CommandKind::PrepareWorkspace, CommandKind::RunAgent] {
        command.kind = kind;
        for state in [CommandState::Pending, CommandState::Accepted, CommandState::Succeeded, CommandState::Failed] {
            command.state = state;
            for status in [StreamState::Queued, StreamState::Running, StreamState::WaitingInput,
                StreamState::Pausing, StreamState::Paused, StreamState::Blocked, StreamState::Review,
                StreamState::Idle, StreamState::Completed, StreamState::Failed] {
                owner.status = status;
                let expected = if matches!(status, StreamState::Queued | StreamState::Running | StreamState::WaitingInput) {
                    match state {
                        CommandState::Succeeded => Some(if kind == CommandKind::PrepareWorkspace {
                            StreamState::Idle
                        } else { StreamState::Review }),
                        CommandState::Failed => Some(StreamState::Blocked),
                        _ => None,
                    }
                } else { None };
                assert_eq!(terminal_stream_state(&command, &owner, false), expected);
                if let Some(reconciled) = expected {
                    let mut settled = owner.clone();
                    settled.status = reconciled;
                    assert_eq!(terminal_stream_state(&command, &settled, false), None,
                        "A second scheduler pass must not emit another correction");
                }
                assert_eq!(terminal_stream_state(&command, &owner, true), None,
                    "A newer pending/accepted command protects the stream");
                owner.ownership_epoch += 1;
                assert_eq!(terminal_stream_state(&command, &owner, false), None);
                owner.ownership_epoch -= 1;
                let runner = owner.runner_id;
                owner.runner_id = RunnerId::new();
                assert_eq!(terminal_stream_state(&command, &owner, false), None);
                owner.runner_id = runner;
            }
        }
    }
    command.state = CommandState::Succeeded;
    owner.status = StreamState::Running;
    owner.id = StreamId::new();
    assert_eq!(terminal_stream_state(&command, &owner, false), None);
}

#[test]
fn stateless_direct_finished_receipt_repairs_command_and_stream_without_replaying_the_turn() {
    use crate::{AgentProgress, CommandId, ProjectId, RunnerId, StreamId};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":7, "kind":"run_agent", "state":"accepted", "created_unix_ms":1
    })).unwrap();
    let mut owner: Workstream = serde_json::from_value(serde_json::json!({
        "id":command.stream_id, "project_id":ProjectId::new(), "runner_id":command.runner_id,
        "ownership_epoch":7, "revision":1, "goal":"Performance", "branch":"chat",
        "status":"running", "created_unix_ms":1, "ticket_ids":[]
    })).unwrap();
    let identity = (command.id, command.stream_id, command.runner_id, command.ownership_epoch);
    for phase in [AgentPhase::Starting, AgentPhase::Running, AgentPhase::WaitingInput,
        AgentPhase::Finalizing, AgentPhase::Unknown, AgentPhase::Interrupted,
        AgentPhase::Succeeded, AgentPhase::Failed] {
        let receipt = AgentProgress { session_id: command.session_id(),
            message_id: agent_message_id(command.id), phase, summary: "Visible answer".into() };
        command.agent_progress = Some(receipt.clone());
        command.result = None;
        assert_eq!(terminal_command_state(&command, &owner, false), None,
            "Neither a visible answer nor terminal progress releases an active command");
        command.result = Some(CommandOutput::Agent { agent: receipt.clone() });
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
            if foreign_session { foreign.session_id.push_str("_foreign"); }
            else { foreign.message_id.push_str("_foreign"); }
            command.result = Some(CommandOutput::Agent { agent: foreign });
            assert_eq!(terminal_command_state(&command, &owner, false), None);
        }
        command.result = Some(CommandOutput::Agent { agent: receipt });
        if let Some(state) = expected {
            assert_eq!(next_prompt(command.kind, command.state, false, false), NextPrompt::Wait);
            command.state = terminal_command_state(&command, &owner, false).unwrap();
            assert_eq!(command.state, state);
            assert_eq!(next_prompt(command.kind, command.state, false, false), NextPrompt::StartFollowup);
            let settled = terminal_stream_state(&command, &owner, false).unwrap();
            assert_eq!(settled, if state == CommandState::Succeeded { StreamState::Review } else { StreamState::Blocked });
            owner.status = settled;
            assert_eq!(terminal_command_state(&command, &owner, false), None,
                "Repeated scheduler/admission passes must not execute or complete the old turn again");
            assert_eq!(terminal_stream_state(&command, &owner, false), None);
            assert_eq!((command.id, command.stream_id, command.runner_id, command.ownership_epoch), identity);
            command.state = CommandState::Accepted;
            owner.status = StreamState::Running;
        }
    }
}
