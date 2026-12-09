//! The one Intent state contract consumed by Rust and Android.
//! Free-text diagnostics are deliberately not an input.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all="snake_case")]
pub enum IntentOverviewColumn { Orchestrator, Implementer, Validation, Completed, Hidden }

include!(concat!(env!("OUT_DIR"),"/intent_states.rs"));

impl TicketState {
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
            |Self::DiscussionNeedsReply|Self::DiscussionNeedsDecision|Self::DiscussionWaitingRunner)
    }
    pub const fn is_execution_recovery(self)->bool {
        matches!(self,Self::ExecutionReconnecting|Self::ExecutionRestoringSession|Self::ExecutionDeliveringPrompt
            |Self::ExecutionDeliveringFollowup|Self::ExecutionModelMissing|Self::ExecutionModelMismatch|Self::ExecutionWaitingSession
            |Self::ExecutionWaitingPromptReceipt|Self::ExecutionWaitingRuntime)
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
