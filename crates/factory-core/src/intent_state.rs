//! The one Intent state contract consumed by Rust and Android.
//! Free-text diagnostics are deliberately not an input.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all="snake_case")]
pub enum IntentOverviewColumn { Orchestrator, Implementer, Validation, Completed, Hidden }

include!(concat!(env!("OUT_DIR"),"/intent_states.rs"));

impl TicketState {
    pub fn permits(self,action:&str)->bool {self.actions().split(',').any(|allowed|allowed==action)}
    pub const fn is_discussion(self)->bool {
        matches!(self,Self::DiscussionQueued|Self::DiscussionPreparing|Self::DiscussionRunning
            |Self::DiscussionNeedsReply|Self::DiscussionNeedsDecision|Self::DiscussionUncertain)
    }
    pub const fn completed(self)->bool {matches!(self.lifecycle(),Self::Done)}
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
