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
            && !matches!(self.lifecycle(), Self::Blocked)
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
    fn retired_generic_execution_states_are_read_aliases_not_emitted_statuses() {
        assert!(TicketState::HandoffPending.permits("prompt"));
        assert!(TicketState::HandoffPending.permits("manual"));
        assert_eq!(TicketState::parse("discussion_uncertain"),Some(TicketState::DiscussionWaitingRunner));
        assert_eq!(TicketState::parse("implementation_uncertain"),Some(TicketState::ImplementationWaitingRunner));
        for &state in TicketState::ALL {
            assert!(!state.code().ends_with("_uncertain"));
            assert!(!state.label_de().contains("Nachweis"));
            assert!(!state.label_en().contains("proof missing"));
        }
        assert!(!TicketState::DiscussionWaitingRunner.requires_attention());
        assert!(!TicketState::ImplementationWaitingRunner.requires_attention());
    }

    #[test]
    fn retired_checkout_blocker_is_only_a_read_compatibility_alias() {
        assert_eq!(TicketState::parse("target_main_blocked"),Some(TicketState::TargetMainPending));
        let state:TicketState=serde_json::from_str("\"target_main_blocked\"").unwrap();
        assert_eq!(state,TicketState::TargetMainPending);
        assert_eq!(serde_json::to_string(&state).unwrap(),"\"target_main_pending\"");
        assert!(!state.requires_attention());
        assert!(!TicketState::ALL.iter().any(|state|state.code()=="target_main_blocked"));
    }

    #[test]
    fn only_a_discussion_decision_permits_both_exits() {
        for &state in TicketState::ALL {
            assert_eq!(state.permits("implement") && state.permits("close"),
                state==TicketState::DiscussionNeedsDecision);
        }
    }
}
