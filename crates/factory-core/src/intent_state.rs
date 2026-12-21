//! The one Intent state contract consumed by Rust and Android.
//! Free-text diagnostics are deliberately not an input.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all="snake_case")]
pub enum IntentOverviewColumn { Orchestrator, Implementer, Validation, Completed, Hidden }

include!(concat!(env!("OUT_DIR"),"/intent_states.rs"));

#[cfg(test)]
mod wait_presentation_tests {
    use super::TicketState::*;
    use super::TicketState;

    #[test]
    fn every_wait_uses_the_requested_boundary_without_changing_work_semantics() {
        let groups: &[(u64, &[TicketState])] = &[
            (60_000, &[WaitingRunner, DiscussionWaitingRunner, ImplementationWaitingRunner,
                ExecutionReconnecting, IntegrationReconnecting, ExecutionWaitingPromptReceipt,
                ExecutionWaitingRuntime, ExecutionPaused, ValidationPaused]),
            (300_000, &[WaitingSource, WaitingSynchronization, DispatchRetry, RecoveryQueued,
                IntegrationQueued, ExecutionCompactionQueued, ValidationCompactionQueued]),
            (900_000, &[Backlog, DiscussionQueued, ImplementationQueued, Review, ValidationQueued,
                ValidationManualQueued, ReworkQueued, WaitingCapacity, DispatchWaiting,
                ExecutionWaitingCapacity, WaitingSession, ExecutionWaitingTurn, ValidationWaitingTurn,
                WaitingRelease, WaitingWorktree, ValidationWaitingWorktree]),
        ];
        let since = 1_000_000;
        let mut covered = Vec::new();
        for &(limit, states) in groups {
            for &state in states {
                assert_eq!(state.wait_yellow_after_ms(), Some(limit), "{state:?}");
                assert_eq!(state.presentation_status(since, since - 1), "waiting");
                assert_eq!(state.presentation_status(since, since), "waiting");
                assert_eq!(state.presentation_status(since, since + limit - 1), "waiting");
                assert_eq!(state.presentation_status(since, since + limit), "technical");
                assert_eq!(state.presentation_status(since, u64::MAX), "technical");
                assert!(!state.milestone_working(), "{state:?}");
                assert!(!state.requires_attention(), "{state:?}");
                // Repeated status delivery and unrelated edits retain the persisted
                // transition time; neither a read nor a render starts a local timer.
                for _ in 0..3 {
                    assert_eq!(state.presentation_status(since, since + limit), "technical");
                }
                covered.push(state);
            }
        }
        for state in [ExecutionCompactionReconciling, ValidationCompactionReconciling] {
            assert_eq!(state.wait_yellow_after_ms(), None);
            assert_eq!(state.presentation_status(since, u64::MAX), "waiting");
            covered.push(state);
        }
        for &state in TicketState::ALL {
            assert_eq!(covered.contains(&state), state.pill_status() == "technical", "{state:?}");
            if !covered.contains(&state) {
                assert_eq!(state.presentation_status(since, since), state.pill_status());
                assert_eq!(state.presentation_status(since, u64::MAX), state.pill_status());
            }
        }
    }

    #[test]
    fn grouped_display_text_does_not_merge_technical_states() {
        for (states, de, en) in [
            (&[ReworkQueued, WaitingCapacity][..], "Wartet auf Implementer", "Waiting for Implementer"),
            (&[DiscussionWaitingRunner, ImplementationWaitingRunner, ExecutionReconnecting,
                IntegrationReconnecting][..], "Verbinde …", "Connecting …"),
            (&[ExecutionWaitingRuntime, ExecutionWaitingPromptReceipt][..], "Wartet auf OpenCode", "Waiting for OpenCode"),
            (&[ExecutionPaused, ValidationPaused][..], "Wartet auf Fortsetzung", "Waiting for resumption"),
        ] {
            for &state in states {
                assert_eq!(state.label_de(), de);
                assert_eq!(state.label_en(), en);
                assert_eq!(TicketState::parse(state.code()), Some(state));
            }
        }
    }
}

// V3 only removes a state. Every state emitted by this server is readable by
// V2 clients; accepting their capability does not admit removed state values.
pub const PREVIOUS_INTENT_STATE_CAPABILITY: &str = "typed-intent-state-v3";

pub fn supports_intent_state_capability(capability: &str) -> bool {
    capability == INTENT_STATE_CAPABILITY
}

impl TicketState {
    pub const fn allows_runner_reassignment(self, has_execution:bool, has_session:bool)->bool {
        !has_execution && !has_session && matches!(self,
            Self::RunnerIncompatible|Self::RunnerUnavailable|Self::WaitingRunner|Self::ModelProblem|Self::McpProblem)
    }
    pub fn permits(self,action:&str)->bool {self.actions().split(',').any(|allowed|allowed==action)}
    pub fn visible_overview_column(self) -> Option<IntentOverviewColumn> {
        match self.overview() {
            IntentOverviewColumn::Hidden => None,
            IntentOverviewColumn::Completed if !self.permits("accept") => None,
            column => Some(column),
        }
    }
    pub const fn is_discussion(self)->bool {
        matches!(self,Self::DiscussionQueued|Self::DiscussionPreparing|Self::DiscussionRunning
            |Self::DiscussionNeedsReply|Self::DiscussionNeedsDecision|Self::DiscussionWaitingRunner|Self::DiscussionNeedsApproval)
    }
    pub const fn is_execution_recovery(self)->bool {
        matches!(self,Self::ExecutionReconnecting|Self::ExecutionRestoringSession|Self::ExecutionDeliveringPrompt
            |Self::ExecutionDeliveringFollowup|Self::ExecutionModelMissing|Self::ExecutionModelMismatch|Self::ExecutionWaitingSession
             |Self::ExecutionWaitingPromptReceipt|Self::ExecutionWaitingRuntime)
            || matches!(self,Self::ExecutionMcpProblem|Self::StorageFull|Self::PermissionDenied
                 |Self::FileMissing|Self::GitFailure|Self::ServiceUnavailable|Self::InternalFailure
                 |Self::WaitingWorktree|Self::ExecutionWaitingTurn
                 |Self::ExecutionCompactionQueued|Self::ExecutionCompacting|Self::ExecutionCompactionReconciling
                 |Self::ExecutionPausing|Self::ExecutionPaused|Self::ExecutionResuming|Self::ExecutionControlFailure)
    }
    pub const fn is_session_operation(self)->bool {
        matches!(self,Self::ExecutionCompactionQueued|Self::ExecutionCompacting|Self::ExecutionCompactionReconciling
            |Self::ExecutionPausing|Self::ExecutionPaused|Self::ExecutionResuming
            |Self::ValidationCompactionQueued|Self::ValidationCompacting|Self::ValidationCompactionReconciling
            |Self::ValidationPausing|Self::ValidationPaused|Self::ValidationResuming)
    }
    pub const fn completed(self)->bool {matches!(self.lifecycle(),Self::Done)}
    pub const fn blocks_implementation_prompt(self) -> bool {
        matches!(self.overview(), IntentOverviewColumn::Validation)
            && !matches!(self.lifecycle(), Self::RecoveryQueued)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exhausted_review_is_automatically_resumed_without_becoming_approval() {
        let state = TicketState::ValidationExhausted;
        assert!(!state.requires_attention());
        assert_eq!(state.pill_status(), "working");
        assert!(state.permits("handoff"));
        assert!(!state.completed());
        for state in [TicketState::InProgress, TicketState::ManualHeld,
            TicketState::ValidationBlocked, TicketState::HandoffBlocked] {
            assert!(state.permits("handoff"));
        }
        for state in [TicketState::Validating, TicketState::ValidationQueued,
            TicketState::HandoffPending, TicketState::WaitingAcceptance, TicketState::Cancelled] {
            assert!(!state.permits("handoff"), "Do not duplicate review or replace acceptance");
        }
    }

    #[test]
    fn implementation_queues_name_the_implementer_and_remain_automatic_waits() {
        for state in [TicketState::WaitingCapacity,TicketState::ReworkQueued] {
            assert!(state.label_de().contains("Wartet auf"));
            assert!(state.label_de().contains("Implementer"));
            assert!(state.label_en().contains("Implementer"));
            assert_eq!(state.pill_status(),"technical");
            assert!(!state.requires_attention());
            assert!(state.explanation(true).contains("automatisch"));
        }
    }

    #[test]
    fn every_state_has_localized_explanation_and_errors_do_not_look_like_waits() {
        for &state in TicketState::ALL {
            for german in [true,false] {
                let detail=state.explanation(german);
                assert!(!detail.trim().is_empty(),"{state:?}");
                assert!(!detail.contains('\n'),"{state:?}");
                assert!(detail.ends_with('.'),"{state:?}");
            }
        }
        for state in [TicketState::TokenLimit,TicketState::McpProblem,TicketState::ModelProblem,
            TicketState::RunnerIncompatible,TicketState::StorageFull,TicketState::PermissionDenied,
            TicketState::InternalFailure,TicketState::ValidationGitFailure] {
            assert_eq!(state.pill_status(),"error","{state:?}");
            assert_eq!(state.tone(),"error","{state:?}");
        }
        assert_eq!(TicketState::ModelProblem.label_de(),TicketState::ExecutionModelMissing.label_de());
        assert_eq!(TicketState::McpProblem.label_de(),TicketState::ExecutionMcpProblem.label_de());
        for state in [TicketState::WaitingRunner,TicketState::WaitingWorktree,TicketState::WaitingSynchronization] {
            assert_eq!(state.pill_status(),"technical");
            assert!(!state.requires_attention());
        }
    }

    #[test]
    fn changing_runner_never_migrates_an_existing_execution_or_native_session() {
        for state in [TicketState::RunnerIncompatible,TicketState::RunnerUnavailable,
            TicketState::WaitingRunner,TicketState::ModelProblem,TicketState::McpProblem] {
            assert!(state.allows_runner_reassignment(false,false));
            assert!(!state.allows_runner_reassignment(true,false));
            assert!(!state.allows_runner_reassignment(false,true));
        }
        assert!(!TicketState::InProgress.allows_runner_reassignment(false,false));
    }
    #[test]
    fn removing_a_state_does_not_lock_existing_clients_out_of_updates() {
        assert!(supports_intent_state_capability(INTENT_STATE_CAPABILITY));
        assert!(!supports_intent_state_capability(PREVIOUS_INTENT_STATE_CAPABILITY));
        assert!(!supports_intent_state_capability("typed-intent-state-v1"));
        assert!(!supports_intent_state_capability(""));
        assert_eq!(TicketState::parse("blocked"), None);
    }
    #[test]
    fn every_state_has_one_column_and_round_trips_without_text_notes() {
        assert!(TicketState::ALL.len()>9);
        for &state in TicketState::ALL {
            assert_eq!(TicketState::parse(state.code()),Some(state));
            assert_eq!(serde_json::from_str::<TicketState>(&serde_json::to_string(&state).unwrap()).unwrap(),state);
            assert!(!state.label_de().is_empty() && !state.label_en().is_empty());
            assert_eq!(state.overview()==IntentOverviewColumn::Completed,state.completed());
        }
        assert_eq!(TicketState::parse("a newly invented state"),None);
    }
    #[test]
    fn runner_wait_states_use_only_canonical_names() {
        assert!(TicketState::HandoffPending.permits("prompt"));
        assert!(TicketState::HandoffPending.permits("manual"));
        for &state in TicketState::ALL {
            assert!(!state.code().ends_with("_uncertain"));
            assert!(!state.label_de().contains("Nachweis"));
            assert!(!state.label_en().contains("proof missing"));
        }
        assert!(!TicketState::DiscussionWaitingRunner.requires_attention());
        assert!(!TicketState::ImplementationWaitingRunner.requires_attention());
    }

    #[test]
    fn removed_state_aliases_are_rejected_by_both_parsers() {
        for removed in ["blocked", "target_main_blocked", "discussion_uncertain", "implementation_uncertain"] {
            assert_eq!(TicketState::parse(removed), None);
            assert!(serde_json::from_value::<TicketState>(serde_json::json!(removed)).is_err());
            assert!(!TicketState::ALL.iter().any(|state| state.code() == removed));
        }
        assert_eq!(TicketState::parse("target_main_pending"), Some(TicketState::TargetMainPending));
        assert!(!TicketState::TargetMainPending.requires_attention());
    }

    #[test]
    fn queued_recovery_is_automatic_and_keeps_manual_recovery_actions() {
        let state = TicketState::RecoveryQueued;
        assert_eq!(state.lifecycle(), state);
        assert_eq!(state.overview(), IntentOverviewColumn::Orchestrator);
        assert_eq!(state.pill_status(), "technical");
        assert!(!state.requires_attention());
        for action in ["retry", "prompt", "manual", "cancel"] {
            assert!(state.permits(action), "{action}");
        }
        assert!(!state.permits("answer"));
        assert!(!TicketState::ValidationBlocked.blocks_implementation_prompt());
        assert!(TicketState::Validating.blocks_implementation_prompt());
    }

    #[test]
    fn release_wait_is_automatic_orchestrator_work_not_a_user_question() {
        let state=TicketState::WaitingRelease;
        assert_eq!(state.label_de(),"Wartet auf Release");
        assert_eq!(state.label_en(),"Waiting for release");
        assert_eq!(state.lifecycle(),TicketState::Backlog);
        assert_eq!(state.overview(),IntentOverviewColumn::Orchestrator);
        assert!(!state.requires_attention());
        assert!(state.permits("cancel"));
        assert!(!state.permits("answer"));
    }

    #[test]
    fn only_a_discussion_decision_permits_both_exits() {
        for &state in TicketState::ALL {
            assert_eq!(state.permits("implement") && state.permits("close"),
                state==TicketState::DiscussionNeedsDecision);
        }
    }
}
