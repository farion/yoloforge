//! Receipt-based chat recovery and continuation admission. No I/O.
use crate::{
    agent_message_id, AgentPhase, AgentProgress, CommandKind, CommandOutput, CommandState,
    RunnerCommand, StreamState, Workstream,
};

/// Only a durable result receipt can repair a nonterminal command. Progress,
/// transcript excerpts and attention metadata are not execution receipts.
pub fn terminal_command_state(
    command: &RunnerCommand,
    owner: &Workstream,
    protected: bool,
) -> Option<CommandState> {
    if command.state != CommandState::Accepted {
        return None;
    }
    let agent = terminal_receipt(command, owner, protected)?;
    match agent.phase {
        AgentPhase::Succeeded => Some(CommandState::Succeeded),
        AgentPhase::Failed => Some(CommandState::Failed),
        _ => None,
    }
}

fn terminal_receipt<'a>(
    command: &'a RunnerCommand,
    owner: &Workstream,
    protected: bool,
) -> Option<&'a AgentProgress> {
    if protected
        || command.kind != CommandKind::RunAgent
        || owner.id != command.stream_id
        || owner.runner_id != command.runner_id
        || owner.ownership_epoch != command.ownership_epoch
    {
        return None;
    }
    let Some(CommandOutput::Agent { agent }) = &command.result else {
        return None;
    };
    if agent.session_id != command.session_id() || agent.message_id != agent_message_id(command.id)
    {
        return None;
    }
    matches!(agent.phase, AgentPhase::Succeeded | AgentPhase::Failed).then_some(agent)
}

/// A terminal command can still carry an old running/finalizing projection.
/// Repair only that projection, never the result, assignment or native session.
pub fn terminal_agent_progress<'a>(
    command: &'a RunnerCommand,
    owner: &Workstream,
    protected: bool,
) -> Option<&'a AgentProgress> {
    let agent = terminal_receipt(command, owner, protected)?;
    let compatible = matches!(
        (command.state, agent.phase),
        (CommandState::Succeeded, AgentPhase::Succeeded)
            | (CommandState::Failed, AgentPhase::Failed)
    );
    if compatible && command.agent_progress.as_ref() != Some(agent) {
        Some(agent)
    } else {
        None
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum NextPrompt {
    Wait,
    RetryPreparation,
    StartFirst,
    StartFollowup,
}

pub fn terminal_stream_state(
    command: &RunnerCommand,
    owner: &Workstream,
    active: bool,
) -> Option<StreamState> {
    if active
        || owner.id != command.stream_id
        || owner.runner_id != command.runner_id
        || owner.ownership_epoch != command.ownership_epoch
        || !matches!(
            owner.status,
            StreamState::Queued | StreamState::Running | StreamState::WaitingInput
        )
    {
        return None;
    }
    match command.state {
        CommandState::Succeeded => Some(if command.kind == CommandKind::PrepareWorkspace {
            StreamState::Idle
        } else {
            StreamState::Review
        }),
        CommandState::Failed => Some(StreamState::Blocked),
        CommandState::Pending | CommandState::Accepted => None,
    }
}

pub fn next_prompt(
    kind: CommandKind,
    state: CommandState,
    retry: bool,
    awaiting_publication: bool,
) -> NextPrompt {
    match (kind, state) {
        (_, CommandState::Pending | CommandState::Accepted) => NextPrompt::Wait,
        (CommandKind::PrepareWorkspace, CommandState::Succeeded) => NextPrompt::StartFirst,
        (CommandKind::PrepareWorkspace, CommandState::Failed) if retry => {
            NextPrompt::RetryPreparation
        }
        (CommandKind::RunAgent, CommandState::Succeeded) if awaiting_publication => {
            NextPrompt::Wait
        }
        (CommandKind::RunAgent, _) => NextPrompt::StartFollowup,
        _ => NextPrompt::Wait,
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/direct_recovery/support/stateless_direct_terminal_receipt_clears_stale_thinking_without_reexecution.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/direct_recovery/support/stateless_direct_queue_only_admits_after_the_current_turn.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/direct_recovery/support/stateless_direct_terminal_stream_reconciliation_preserves_active_turns_and_ownership.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/direct_recovery/support/stateless_direct_finished_receipt_repairs_command_and_stream_without_replaying_the_turn.rs"));
