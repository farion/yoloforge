use factory_core::{AgentPhase, CommandState};
use factory_protocol::PromptDelivery;

/// Intents accept requirements at the next model boundary, never after the
/// implementation has finished. The wire default remains Queue for direct Chats.
pub(super) fn effective_delivery(delivery: PromptDelivery, implementation: bool) -> PromptDelivery {
    if implementation && delivery == PromptDelivery::Queue { PromptDelivery::Steer } else { delivery }
}

#[test]
fn stateless_intent_delivery_defaults_to_next_model_step_without_changing_chats() {
    for delivery in [PromptDelivery::Queue, PromptDelivery::Steer, PromptDelivery::Interrupt, PromptDelivery::Cancel] {
        assert_eq!(effective_delivery(delivery, false), delivery);
        assert_eq!(effective_delivery(delivery, true),
            if delivery == PromptDelivery::Queue { PromptDelivery::Steer } else { delivery });
    }
}

pub(super) fn native_inbox_open(state: CommandState, phase: Option<AgentPhase>, supported: bool, sealed: bool) -> bool {
    // Admission does not require OpenCode to have received the initial prompt.
    // The durable inbox is also safe while the Runner prepares the command.
    matches!(state, CommandState::Pending | CommandState::Accepted)
        && matches!(phase, None | Some(AgentPhase::Starting | AgentPhase::Running | AgentPhase::WaitingInput))
        && supported && !sealed
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PromptAdmission { Native, DirectContinuation, Other }

pub(super) fn prompt_admission(native: bool, direct: bool, delivery: PromptDelivery) -> PromptAdmission {
    // Steering/interruption must never silently become a queued execution.
    if native { PromptAdmission::Native }
    else if direct && delivery == PromptDelivery::Queue { PromptAdmission::DirectContinuation }
    else { PromptAdmission::Other }
}

#[test]
fn stateless_direct_prompt_recovers_across_seal_completion_and_stale_client_snapshots() {
    for state in [CommandState::Pending, CommandState::Accepted, CommandState::Succeeded, CommandState::Failed] {
        for phase in [None, Some(AgentPhase::Starting), Some(AgentPhase::Running), Some(AgentPhase::WaitingInput),
            Some(AgentPhase::Finalizing), Some(AgentPhase::Succeeded), Some(AgentPhase::Failed)] {
            for sealed in [false, true] {
                for deferred in [false, true] {
                    for supported in [false, true] {
                        let native = !deferred && native_inbox_open(state, phase, supported, sealed);
                        let decision = prompt_admission(native, true, PromptDelivery::Queue);
                        assert_eq!(decision, if native { PromptAdmission::Native }
                            else { PromptAdmission::DirectContinuation },
                            "state={state:?} phase={phase:?} sealed={sealed} deferred={deferred} supported={supported}");
                        if sealed || deferred || !matches!(state, CommandState::Pending | CommandState::Accepted) {
                            assert_eq!(decision, PromptAdmission::DirectContinuation,
                                "Never reopen the old inbox or overtake an accepted continuation");
                        }
                        for delivery in [PromptDelivery::Steer, PromptDelivery::Interrupt, PromptDelivery::Cancel] {
                            assert_eq!(prompt_admission(native, true, delivery),
                                if native { PromptAdmission::Native } else { PromptAdmission::Other });
                        }
                        assert_eq!(prompt_admission(native, false, PromptDelivery::Queue),
                            if native { PromptAdmission::Native } else { PromptAdmission::Other },
                            "Do not grant Direct continuation semantics to supervised sessions");
                    }
                }
            }
        }
    }
}

#[test]
fn stateless_native_prompt_admission_respects_the_turn_boundary() {
    for state in [CommandState::Pending, CommandState::Accepted] {
        for phase in [None, Some(AgentPhase::Starting), Some(AgentPhase::Running), Some(AgentPhase::WaitingInput)] {
            assert!(native_inbox_open(state, phase, true, false), "{state:?} {phase:?}");
            assert!(!native_inbox_open(state, phase, false, false));
            assert!(!native_inbox_open(state, phase, true, true));
        }
        for phase in [AgentPhase::Finalizing, AgentPhase::Unknown, AgentPhase::Succeeded,
            AgentPhase::Failed, AgentPhase::Interrupted] {
            assert!(!native_inbox_open(state, Some(phase), true, false));
        }
    }
    for state in [CommandState::Succeeded, CommandState::Failed] {
        assert!(!native_inbox_open(state, None, true, false));
        assert!(!native_inbox_open(state, Some(AgentPhase::Starting), true, false));
    }
    assert!(native_inbox_open(CommandState::Accepted, Some(AgentPhase::Running), true, false));
    assert!(native_inbox_open(CommandState::Accepted, Some(AgentPhase::WaitingInput), true, false));
    assert!(!native_inbox_open(CommandState::Accepted, Some(AgentPhase::Running), true, true));
    assert!(!native_inbox_open(CommandState::Accepted, Some(AgentPhase::Finalizing), true, false));
    assert!(!native_inbox_open(CommandState::Succeeded, Some(AgentPhase::Running), true, false));
    assert!(!native_inbox_open(CommandState::Accepted, Some(AgentPhase::Running), false, false));
}
