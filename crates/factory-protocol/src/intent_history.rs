//! Intent input is owned by the Intent, independently of any execution session.
use factory_core::{CommandId, RequestId, TicketId, PromptImage, PromptFile};
use serde::{Deserialize, Serialize};

pub const CAPABILITY: &str = "intent-history-input-v1";

/// Keep the original result as a fallback whenever the visible history
/// lacks the full diagnostic for this particular command.
pub fn workspace_error_shown<'a>(mut events: impl Iterator<Item=&'a crate::TaskHistoryEntry>,
    command: CommandId, result: &factory_core::CommandOutput) -> bool {
    let factory_core::CommandOutput::WorkspaceError { workspace_error } = result else { return false; };
    !workspace_error.is_empty() && events.any(|event| event.command_id == Some(command)
        && event.level == crate::TaskHistoryLevel::Error && event.message.ends_with(workspace_error))
}

/// Insert external facts into an authoritative native sequence. Clocks select
/// gaps only; they must never sort the native messages themselves. A command
/// scope prevents a delayed receipt from attaching to an earlier execution.
pub fn causal_slot(times: &[u64], scope: std::ops::Range<usize>, at: u64) -> usize {
    scope.clone().find(|&index| times[index] > at).unwrap_or(scope.end)
}

/// A deterministic result belongs to its terminal command event, never its
/// dispatch. Later validation/publication facts are not completion timestamps.
pub fn completion_time<'a>(events: impl Iterator<Item=&'a crate::TaskHistoryEntry>, command: CommandId,
    state: factory_core::CommandState) -> Option<u64> {
    let level=match state {
        factory_core::CommandState::Succeeded=>crate::TaskHistoryLevel::Success,
        factory_core::CommandState::Failed=>crate::TaskHistoryLevel::Error,_=>return None,
    };
    events.filter(|event|event.command_id==Some(command) && event.factory_order.is_none() && event.level==level)
        .min_by_key(|event|event.sequence).map(|event|event.created_unix_ms)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmitInput {
    pub request_id: RequestId,
    pub prompt: String,
    #[serde(default)]
    pub images: Vec<PromptImage>,
    #[serde(default)]
    pub files: Vec<PromptFile>,
    #[serde(default = "next_step")]
    pub delivery: crate::PromptDelivery,
}
fn next_step() -> crate::PromptDelivery { crate::PromptDelivery::Steer }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InputReceipt {
    pub sequence: u64,
    pub request_id: RequestId,
    pub ticket_id: TicketId,
    pub accepted_unix_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Input {
    pub sequence: u64,
    pub request_id: RequestId,
    pub command_id: Option<CommandId>,
    pub accepted_unix_ms: u64,
    pub delivered_unix_ms: Option<u64>,
    pub processed_unix_ms: Option<u64>,
    pub prompt: String,
    pub attachments: Vec<String>,
    #[serde(default)]
    pub images: Vec<PromptImage>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InputPage {
    pub entries: Vec<Input>,
    pub next_before: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerMode { Supplement, Discussion, Interject, Answer, Locked, Rework }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission { Initial, Inbox, Reject }

/// A tail refresh may open a gap ahead of an older window. Retain every cursor
/// frontier, rather than resetting the oldest cursor or fetching all prefixes.
#[derive(Default)]
pub struct CursorFrontier {
    pending: std::collections::BTreeSet<u64>,
    seen: std::collections::BTreeSet<u64>,
}
impl CursorFrontier {
    pub fn observe(&mut self,requested:Option<u64>,next:Option<u64>,entries:impl IntoIterator<Item=u64>) {
        if let Some(requested)=requested {self.pending.remove(&requested);}
        if let Some(next)=next.filter(|n|!self.seen.contains(n)) {self.pending.insert(next);}
        self.seen.extend(entries);
    }
    pub fn next(&self)->Option<u64> {self.pending.last().copied()}
}

pub fn admission(state:factory_core::TicketState, command:Option<factory_core::CommandState>, sealed:bool)->Admission {
    use factory_core::{TicketState,CommandState};
    if !matches!(composer_mode(state),ComposerMode::Supplement|ComposerMode::Interject|ComposerMode::Discussion) {
        return Admission::Reject;
    }
    match command {
        Some(CommandState::Pending|CommandState::Accepted) => if sealed {Admission::Reject} else {Admission::Inbox},
        Some(CommandState::Succeeded|CommandState::Failed) if state.lifecycle()==TicketState::InProgress => Admission::Reject,
        _=>Admission::Initial,
    }
}

/// One phase policy for both API admission and desktop presentation. Questions
/// are answered by identity, not converted into another free-form requirement.
pub fn composer_mode(state: factory_core::TicketState) -> ComposerMode {
    use factory_core::TicketState;
    if state.permits("answer") { return ComposerMode::Answer; }
    if state.is_discussion() { return ComposerMode::Discussion; }
    if matches!(state,TicketState::TargetMainConfirmed|TicketState::WaitingAcceptance) { return ComposerMode::Rework; }
    if state.blocks_implementation_prompt() || state.completed() || state == TicketState::Draft {
        return ComposerMode::Locked;
    }
    if matches!(state, TicketState::ImplementationPreparing | TicketState::ImplementationStarting | TicketState::ImplementationQueued) {
        return ComposerMode::Supplement;
    }
    if matches!(state.lifecycle(), TicketState::InProgress | TicketState::ReworkQueued) { return ComposerMode::Interject; }
    if matches!(state.lifecycle(), TicketState::Backlog | TicketState::Ready | TicketState::RecoveryQueued) {
        return ComposerMode::Supplement;
    }
    ComposerMode::Locked
}

#[cfg(test)]
#[path = "../tests/unit/intent_history/tests.rs"]
mod tests;
