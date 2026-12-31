use factory_core::{AgentPhase, CommandState};
use factory_protocol::PromptDelivery;

/// Intents accept requirements at the next model boundary, never after the
/// implementation has finished. The wire default remains Queue for direct Chats.
pub(super) fn effective_delivery(delivery: PromptDelivery, implementation: bool) -> PromptDelivery {
    if implementation && delivery == PromptDelivery::Queue {
        PromptDelivery::Steer
    } else {
        delivery
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/session_prompt_queue/logic/support/stateless_intent_delivery_defaults_to_next_model_step_without_changing_chats.rs"));

pub(super) fn native_inbox_open(
    state: CommandState,
    phase: Option<AgentPhase>,
    supported: bool,
    sealed: bool,
) -> bool {
    // Admission does not require OpenCode to have received the initial prompt.
    // The durable inbox is also safe while the Runner prepares the command.
    matches!(state, CommandState::Pending | CommandState::Accepted)
        && matches!(
            phase,
            None | Some(AgentPhase::Starting | AgentPhase::Running | AgentPhase::WaitingInput)
        )
        && supported
        && !sealed
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PromptAdmission {
    Native,
    DirectContinuation,
    Other,
}

pub(super) fn queued_chat_admission(
    current: &factory_core::AgentSpec,
    selected: Option<&factory_core::McpProfile>,
) -> PromptAdmission {
    prompt_admission(
        selected.is_none_or(|profile| profile.matches(current)),
        true,
        PromptDelivery::Queue,
    )
}

pub(super) fn prompt_admission(
    native: bool,
    direct: bool,
    delivery: PromptDelivery,
) -> PromptAdmission {
    // Steering/interruption must never silently become a queued execution.
    if native {
        PromptAdmission::Native
    } else if direct && delivery == PromptDelivery::Queue {
        PromptAdmission::DirectContinuation
    } else {
        PromptAdmission::Other
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/session_prompt_queue/logic/support/stateless_direct_prompt_recovers_across_seal_completion_and_stale_client_snapshots.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/session_prompt_queue/logic/support/stateless_native_prompt_admission_respects_the_turn_boundary.rs"));
