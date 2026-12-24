//! Intent input is owned by the Intent, independently of any execution session.
use factory_core::{CommandId, RequestId, TicketId, PromptImage, PromptFile};
use serde::{Deserialize, Serialize};

pub const CAPABILITY: &str = "intent-history-input-v1";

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

#[derive(Clone, Debug, Serialize, Deserialize)]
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
mod tests {
    use super::*;
    #[test]
    fn external_clocks_choose_gaps_without_sorting_native_positions() {
        let native=[100,300,200,500];
        assert_eq!(causal_slot(&native,0..4,250),1);
        assert_eq!(causal_slot(&native,2..4,250),3);
        assert_eq!(causal_slot(&native,0..4,900),4);
        assert_eq!(causal_slot(&native,0..0,0),0);
    }
    #[test]
    fn result_anchor_uses_the_first_terminal_event_not_dispatch_or_later_validation() {
        use crate::{TaskHistoryEntry,TaskHistoryLevel,FactoryOrderKind};
        let command=CommandId::new();
        let event=|sequence,at,level,factory_order|TaskHistoryEntry {sequence,created_unix_ms:at,level,factory_order,
            command_id:Some(command),message:String::new(),log:None};
        let events=vec![event(1,100,TaskHistoryLevel::Info,Some(FactoryOrderKind::Deterministic)),
            event(3,500,TaskHistoryLevel::Success,None),event(2,300,TaskHistoryLevel::Success,None)];
        assert_eq!(completion_time(events.iter(),command,factory_core::CommandState::Succeeded),Some(300));
        assert_eq!(completion_time(events.iter(),command,factory_core::CommandState::Accepted),None);
    }
    #[test]
    fn phase_locks_and_questions_do_not_depend_on_the_selected_history_section() {
        use factory_core::TicketState::*;
        assert_eq!(composer_mode(Ready), ComposerMode::Supplement);
        assert_eq!(composer_mode(ImplementationPreparing), ComposerMode::Supplement);
        assert_eq!(composer_mode(InProgress), ComposerMode::Interject);
        assert_eq!(composer_mode(ImplementationNeedsReply), ComposerMode::Answer);
        assert_eq!(composer_mode(Validating), ComposerMode::Locked);
        assert_eq!(composer_mode(DiscussionRunning), ComposerMode::Discussion);
    }

    #[test]
    fn input_history_preserves_images_and_accepts_older_name_only_responses() {
        let legacy=serde_json::json!({"sequence":1,"request_id":RequestId::new(),
            "command_id":null,"accepted_unix_ms":1,"delivered_unix_ms":null,
            "processed_unix_ms":null,"prompt":"More images","attachments":["notes.txt"]});
        let mut input:Input=serde_json::from_value(legacy).unwrap();
        assert!(input.images.is_empty());
        input.images.push(PromptImage {name:"clipboard.png".into(),mime:"image/png".into(),data:"aW1hZ2U=".into()});
        let restored:Input=serde_json::from_value(serde_json::to_value(&input).unwrap()).unwrap();
        assert_eq!(restored.images,input.images);
        assert_eq!(restored.attachments,vec!["notes.txt"]);
    }

    #[test]
    fn shared_phase_contract() {
        for line in include_str!("../../../shared/intent-prompt-modes.tsv").lines().filter(|l|!l.starts_with('#')&&!l.is_empty()) {
            let (code,expected)=line.split_once('\t').unwrap();
            let state=serde_json::from_value(serde_json::json!(code)).unwrap();
            assert_eq!(format!("{:?}",composer_mode(state)).to_lowercase(),expected,"{code}");
        }
    }

    #[test]
    fn both_start_race_orders_keep_accepted_input_with_the_implementation() {
        use factory_core::{TicketState::*,CommandState};
        // Writer order A: admission precedes immutable command creation.
        assert_eq!(admission(Ready,None,false),Admission::Initial);
        // Writer order B: command creation wins, even before Runner ACK.
        for phase in [ImplementationStarting,InProgress] {
            for command in [CommandState::Pending,CommandState::Accepted] {
                assert_eq!(admission(phase,Some(command),false),Admission::Inbox);
                assert_eq!(admission(phase,Some(command),true),Admission::Reject);
            }
        }
        for phase in [Validating,ValidationStarting,IntegrationQueued,IntegrationRetry,TargetMainPending,WaitingAcceptance] {
            for command in [None,Some(CommandState::Pending),Some(CommandState::Accepted),Some(CommandState::Succeeded)] {
                assert_eq!(admission(phase,command,false),Admission::Reject,"{phase:?} {command:?}");
            }
        }
        assert_eq!(admission(InProgress,Some(CommandState::Succeeded),true),Admission::Reject);
        assert_eq!(admission(ReworkQueued,Some(CommandState::Succeeded),true),Admission::Initial);
    }

    #[test]
    fn pagination_keeps_older_frontiers_when_a_new_tail_opens_a_gap() {
        let mut pages=CursorFrontier::default();
        pages.observe(None,Some(10),10..=34);
        pages.observe(None,Some(10),10..=34);
        assert_eq!(pages.next(),Some(10));
        pages.observe(Some(10),Some(5),5..10);
        pages.observe(None,Some(100),100..=124);
        assert_eq!(pages.next(),Some(100));
        pages.observe(Some(100),Some(30),30..100);
        assert_eq!(pages.next(),Some(5));
        pages.observe(Some(5),None,1..5);
        assert_eq!(pages.next(),None);
        pages.observe(None,Some(100),100..=124);
        assert_eq!(pages.next(),None,"Repeated tail reads cannot resurrect a consumed cursor");
    }
}
