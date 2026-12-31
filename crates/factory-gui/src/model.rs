use factory_core::*;
use factory_protocol::{
    IntentProblem, IntentSolution, Snapshot, TaskHistoryEntry, TaskHistoryLevel,
    DISCARDED_SESSION_REASON,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub(crate) fn server_supports(snapshot: &Snapshot, capability: &str) -> bool {
    snapshot.protocol_version == factory_protocol::PROTOCOL_VERSION
        && snapshot
            .server_capabilities
            .iter()
            .any(|cap| cap == capability)
}

pub fn hash_of(value: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

pub fn timestamp(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d.%m.%Y %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| crate::tr!("unbekannt").into())
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum Page {
    #[serde(alias = "Questions", alias = "Notifications")]
    Tasks,
    #[serde(alias = "Directs")]
    Sessions,
    Releases,
    ProjectActivity,
    Synchronization,
    Reviewer,
    Orchestrator,
    Supervisor,
    Memorizer,
    Merger,
    Diagnostics,
    Settings,
    // Preserve the former saved Overview destination.
    #[serde(rename = "Overview", alias = "Infrastructure", alias = "Runners")]
    Infrastructure,
    #[default]
    #[serde(rename = "FactoryOverview")]
    Overview,
}
impl Page {
    pub fn available_offline(self) -> bool {
        matches!(self, Self::Tasks | Self::Diagnostics)
    }

    pub fn icon(self) -> &'static str {
        use egui_phosphor::regular as icons;
        match self {
            Self::Tasks => icons::LIST_CHECKS,
            Self::Sessions => icons::TERMINAL_WINDOW,
            Self::Releases => icons::PACKAGE,
            Self::ProjectActivity => icons::ROBOT,
            Self::Synchronization => icons::ARROWS_CLOCKWISE,
            Self::Reviewer => icons::CLIPBOARD_TEXT,
            Self::Orchestrator => icons::FLOW_ARROW,
            Self::Supervisor => icons::EYE,
            Self::Memorizer => icons::BRAIN,
            Self::Merger => icons::GIT_MERGE,
            Self::Diagnostics => icons::CHART_LINE,
            Self::Settings => icons::GEAR,
            Self::Overview => icons::SQUARES_FOUR,
            Self::Infrastructure => icons::HARD_DRIVES,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Tasks => crate::tr!("Intents"),
            Self::Sessions => crate::tr!("Chats"),
            Self::Releases => crate::tr!("Releases"),
            Self::ProjectActivity => crate::tr!("Agenten"),
            Self::Synchronization => crate::tr!("Synchronisierung"),
            Self::Reviewer => "Reviewer",
            Self::Orchestrator => "Orchestrator",
            Self::Supervisor => "Supervisor",
            Self::Memorizer => "Memorizer",
            Self::Merger => "Integrator",
            Self::Diagnostics => "Log",
            Self::Settings => crate::tr!("Factory-Einstellungen"),
            Self::Overview => "Overview",
            Self::Infrastructure => "Infrastructure",
        }
    }
    pub fn global(self) -> bool {
        matches!(
            self,
            Self::Infrastructure | Self::Diagnostics | Self::Settings
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Target {
    Task(ProjectId, TicketId),
    Questions(ProjectId, String),
    IntentProblem(ProjectId, TicketId),
    Session(ProjectId, CommandId),
    RunDetails(CommandId),
    Release(ProjectId, RequestId),
    Diagnose(Option<ProjectId>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskBucket {
    #[default]
    Current,
    Draft,
    Archive,
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/question_field_count.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/question_summary.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/command_waits_for_answer.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/question_groups.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/session_intents.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/question_groups_for_tab.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/QuestionTaskGroup.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/question_task_groups.rs"
));

const ORCHESTRATOR_FAILURE_ARCHIVE_DELAY_MS: u64 = 60 * 60 * 1000;

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/assignable_sessions.rs"
));

/// Build once per session-list frame, never from a sort comparator or a row.
/// Snapshot-wide joins are linear; row metadata is then a constant-time lookup.
pub(crate) struct SessionListIndex<'a> {
    commands: HashMap<CommandId, &'a RunnerCommand>,
    created: HashMap<CommandId, u64>,
    changed: HashMap<CommandId, u64>,
    tickets: HashMap<TicketId, (usize, &'a Ticket)>,
    assigned: HashMap<CommandId, (&'a Ticket, (u64, u64, usize))>,
    unassigned: HashMap<StreamId, (&'a Ticket, usize)>,
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/session_last_activity.rs"
));

#[cfg(test)]
#[path = "../tests/unit/model/tests.rs"]
mod tests;

#[path = "model/intents.rs"]
mod intents;
#[path = "model/questions.rs"]
mod questions;
#[path = "model/sessions.rs"]
mod sessions;
pub use intents::command_project;
pub use intents::command_status;
pub(crate) use intents::current_intent_run;
pub(crate) use intents::discussion_turn_needs_decision;
pub use intents::execution_was_published;
pub(crate) use intents::implementation_startup_label;
pub(crate) use intents::intent_analyzing;
pub(crate) use intents::intent_analyzing_state;
pub(crate) use intents::intent_blocker_detail;
pub(crate) use intents::intent_has_blocker;
pub(crate) use intents::intent_runner_wait_description;
pub(crate) use intents::intent_runs;
pub(crate) use intents::intent_status_description;
pub(crate) use intents::intent_status_label;
#[cfg(test)]
pub(crate) use intents::intent_waiting_runner;
pub(crate) use intents::live_intent_command;
pub(crate) use intents::publication_session_source;
pub use intents::question_intent;
pub use intents::runner_offline_for_command;
pub use intents::task_bucket;
pub use intents::task_command;
pub use intents::task_display_status;
pub use intents::task_intent_source;
pub use intents::task_intent_text;
pub use intents::task_preview_source;
pub use intents::task_runner_blocker;
pub use intents::task_session_command;
pub use intents::task_status;
pub use intents::task_summary;
pub use intents::task_text;
pub use intents::task_tokens;
pub(crate) use intents::visible_routing_note;
pub use questions::active_intent_problems;
pub(crate) use questions::automatic_answer_details;
pub(crate) use questions::factory_handoff_receipt;
#[cfg(test)]
pub(crate) use questions::factory_handoff_status;
pub(crate) use questions::has_saved_answer;
pub(crate) use questions::intent_clarification;
#[cfg(test)]
pub use questions::intent_problems_for_status;
pub use questions::needs_answer;
pub use questions::question_blocks_prompt;
pub(crate) use questions::question_metadata_only;
pub use questions::question_under_automation;
pub use questions::visible_question;

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model/support/can_offer_handoff.rs"
));
pub use questions::generic_question_title;
pub use questions::question_description;
pub use questions::question_status;
pub use questions::retryable_task;
pub use questions::session_status;
#[cfg(test)]
use questions::waits_for_answer;
#[cfg(test)]
pub use sessions::can_prompt_session;
pub use sessions::can_take_over_session;
#[cfg(test)]
pub use sessions::controller_archived;
pub(crate) use sessions::intent_merge_receipt;
pub(crate) use sessions::intent_run_role;
pub(crate) use sessions::intent_run_stage;
pub(crate) use sessions::intent_run_summary;
pub(crate) use sessions::intent_stage_attempt;
#[cfg(test)]
pub use sessions::is_direct;
pub use sessions::is_merger;
pub(crate) use sessions::merger_pending_status;
pub(crate) use sessions::merger_ticket;
pub use sessions::orchestrator_failure_archive_at;
pub use sessions::session_archived_for_page;
pub use sessions::session_closed;
pub use sessions::session_last_task;
pub(crate) use sessions::session_role_page;
pub use sessions::session_row_status;
pub use sessions::session_title;
#[cfg(test)]
pub use sessions::sessions;
pub use sessions::sessions_for_page;
pub use sessions::viewed_execution;
