//! List contracts deliberately cannot carry execution bodies or attachment bytes.
use factory_core::{CommandId, ProjectId, Revision, RunnerId, TicketId, TicketState};
use serde::{Deserialize, Serialize};

pub const PAGE_SIZE: usize = 25;
pub const RESPONSE_LIMIT: usize = 200_000;
pub const CAPABILITY: &str = "indexed-desktop-reads-v1";
pub const SCROLL_CAPABILITY: &str = "bidirectional-desktop-scroll-v1";
pub const TAB_ACTIVITY_CAPABILITY: &str = "desktop-tab-activity-v1";
pub const TAB_STATUS_CAPABILITY: &str = "desktop-tab-status-v1";
pub const SHARED_METADATA_CAPABILITY: &str = "shared-desktop-metadata-v1";
pub const SHARED_UNCHANGED: &str = "shared-desktop-metadata-unchanged-v1";

/// Stored integration activity for a tile; never triggers Git or OpenCode work.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationPreview {
    pub command: Option<CommandId>,
    pub git_commands: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner: Option<RunnerId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabActivityQuery {
    pub roots: Vec<CommandId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TabStatusTarget {
    pub project: ProjectId,
    pub root: CommandId,
    pub intent: Option<TicketId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabStatusQuery {
    pub tabs: Vec<TabStatusTarget>,
}

/// A compact status summary, returned in the order of the requested tabs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner_id: Option<RunnerId>,
    pub intent_status: Option<TicketState>,
    #[serde(default)]
    pub intent_state_changed_unix_ms: u64,
    pub awaiting_title: bool,
    pub session: TabSessionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct: Option<DirectTabActivity>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectTabActivity {
    pub command_id: Option<CommandId>,
    pub state: crate::interactive::InteractiveState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabSessionStatus {
    Idle,
    Queued,
    Working,
    NeedsAnswer,
    Paused,
    Closed,
    Stopped,
    Stopping,
    WaitingRunner,
    Done,
    Failed,
}

/// Bounded CLI metadata. Original inputs and execution results use detail routes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResourceListRow {
    pub id: String,
    pub label: String,
    pub state: String,
    pub revision: Option<u64>,
    pub parent_id: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResourceListPage {
    pub entries: Vec<ResourceListRow>,
    /// Exclusive ID cursor in descending, unique ID order.
    pub next: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    #[default]
    Active,
    Draft,
    Archive,
}
impl Bucket {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Draft => "draft",
            Self::Archive => "archive",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntentQuery {
    pub bucket: Bucket,
    #[serde(default)]
    pub q: String,
    pub before_time: Option<u64>,
    pub before_id: Option<TicketId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentRow {
    #[serde(default)]
    pub keep_active: bool,
    pub id: TicketId,
    pub project_id: ProjectId,
    pub revision: Revision,
    pub key: String,
    pub title: String,
    pub intent_title: Option<String>,
    pub has_prompt: bool,
    pub preview: String,
    /// Canonical business state. Explanations and execution previews cannot
    /// override it, including when a list row has no execution detail loaded.
    pub status: TicketState,
    pub draft: bool,
    pub execution_command: Option<CommandId>,
    pub requested_session: Option<CommandId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_runner: Option<RunnerId>,
    /// Display-only explanation; never a status, permission or routing signal.
    pub routing_note: String,
    pub priority: u8,
    #[serde(default)]
    pub depends_on: Vec<TicketId>,
    pub created_unix_ms: u64,
    pub updated_unix_ms: u64,
    /// Timestamp of the last canonical state transition, not a title/note edit.
    pub state_changed_unix_ms: u64,
    pub attachment_count: usize,
}
impl IntentRow {
    /// Explicit conversion to bounded display metadata, never an input record.
    pub fn from_ticket(ticket: &factory_core::Ticket) -> Self {
        fn preview(text: &str, limit: usize) -> String {
            if text.chars().count() > limit {
                text.chars()
                    .take(limit - 1)
                    .chain(std::iter::once('…'))
                    .collect()
            } else {
                text.into()
            }
        }
        Self {
            keep_active: false,
            id: ticket.id,
            project_id: ticket.project_id,
            revision: ticket.revision,
            key: ticket.key.clone(),
            title: preview(&ticket.title, 160),
            intent_title: ticket.intent_title.as_ref().map(|text| preview(text, 160)),
            has_prompt: ticket.prompt.is_some(),
            preview: preview(ticket.prompt.as_deref().unwrap_or(&ticket.description), 320),
            status: ticket.status,
            draft: ticket.draft,
            execution_command: ticket.execution_command,
            requested_session: ticket.requested_session,
            requested_runner: ticket.requested_runner,
            routing_note: preview(&ticket.routing_note, 320),
            priority: ticket.priority,
            depends_on: ticket.depends_on.clone(),
            created_unix_ms: ticket.created_unix_ms,
            updated_unix_ms: ticket.updated_unix_ms,
            state_changed_unix_ms: ticket.state_changed_unix_ms,
            attachment_count: ticket.images.len() + ticket.files.len(),
        }
    }

    /// Compatibility with existing render helpers, not a fully loaded intent.
    pub fn list_ticket(&self) -> factory_core::Ticket {
        factory_core::Ticket {
            id: self.id,
            project_id: self.project_id,
            revision: self.revision,
            key: self.key.clone(),
            draft: self.draft,
            status: self.status,
            title: self.title.clone(),
            intent_title: self.intent_title.clone(),
            description: self.preview.clone(),
            acceptance_criteria: String::new(),
            prompt: self.has_prompt.then(|| self.preview.clone()),
            priority: self.priority,
            files: vec![],
            images: vec![],
            depends_on: self.depends_on.clone(),
            execution_command: self.execution_command,
            requested_session: self.requested_session,
            requested_runner: self.requested_runner,
            session_prompt_request: None,
            routing_note: self.routing_note.clone(),
            intent_title_requested_unix_ms: None,
            created_unix_ms: self.created_unix_ms,
            updated_unix_ms: self.updated_unix_ms,
            state_changed_unix_ms: self.state_changed_unix_ms,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentPage {
    pub rows: Vec<IntentRow>,
    pub next: Option<super::IntentArchiveCursor>,
}

/// One selected intent/session's display context. The intent is explicitly a
/// metadata row; original prompts and inputs require the selected-detail API.
/// Execution metadata is paged separately from native messages and binaries.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntentContext {
    /// Runner-observed paths, projected from existing execution records.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub workspaces: std::collections::BTreeMap<factory_core::CommandId, String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub review_outcomes: std::collections::BTreeMap<factory_core::CommandId, ReviewOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration: Option<IntentIntegration>,
    /// The independent background worker has not published this revision yet.
    #[serde(default)]
    pub integration_pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<super::IntentProblem>,
    #[serde(default)]
    pub runner_offline: bool,
    pub intent: IntentRow,
    pub streams: Vec<factory_core::Workstream>,
    pub commands: Vec<factory_core::RunnerCommand>,
    pub questions: Vec<factory_core::Question>,
    pub next_before: Option<u64>,
}

/// Complete selected Intent, read from persisted data without archive pagination.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntentDocument {
    pub context: IntentContext,
    pub archives: std::collections::BTreeMap<factory_core::CommandId, crate::ArchiveWindow>,
    pub payload: factory_core::Ticket,
    pub inputs: crate::intent_history::InputPage,
    pub history: crate::TaskHistoryPage,
    pub settings: crate::IntentSettings,
}

impl IntentDocument {
    pub fn is_complete(&self) -> bool {
        self.payload.id == self.context.intent.id
            && self.context.next_before.is_none()
            && self.inputs.next_before.is_none()
            && self.history.next_before.is_none()
            && self
                .context
                .commands
                .iter()
                .filter(|c| {
                    c.kind == factory_core::CommandKind::RunAgent
                        && c.state != factory_core::CommandState::Pending
                })
                .all(|c| {
                    self.archives
                        .get(&c.id)
                        .is_some_and(|page| page.next_before.is_none() && !page.more_newer)
                })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewOutcome {
    Approved,
    NotApproved,
}

/// A bounded summary of the integration belonging to the selected Intent.
/// Git details and long validation logs are fetched separately from the preview.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntentIntegration {
    pub progress: super::project_sync::MergerIntegrationProgress,
    pub steps: Vec<IntentIntegrationStep>,
    /// The project Integrator read model, scoped to this Intent's integration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<super::project_sync::MergerView>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntentIntegrationStep {
    pub at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
    /// Fetch this exact run's log when the server could only include a preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_log_run: Option<factory_core::RequestId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_log_sequence: Option<u64>,
    #[serde(flatten)]
    pub event: IntentIntegrationEvent,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IntentIntegrationEvent {
    Git {
        operation: String,
        exit_code: Option<i32>,
        spawn_failed: bool,
    },
    Conflict,
    Agent {
        state: factory_core::CommandState,
    },
    Candidate {
        commit: String,
    },
    Validation {
        state: String,
        commit: String,
    },
    Integrated {
        commit: String,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestartOffline {
    pub request_id: factory_core::RequestId,
    pub expected_revision: Revision,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionContext {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub workspaces: std::collections::BTreeMap<factory_core::CommandId, String>,
    pub streams: Vec<factory_core::Workstream>,
    pub commands: Vec<factory_core::RunnerCommand>,
    pub questions: Vec<factory_core::Question>,
    pub next_before: Option<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionDetailQuery {
    pub ids: Vec<factory_core::QuestionId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentCounts {
    pub project_id: ProjectId,
    pub active: usize,
    pub draft: usize,
    pub archive: usize,
    pub version: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ViewQuery {
    /// Reuse only this scope's project picker/runner names from this server boot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_since: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_boot: Option<factory_core::BootId>,
    /// Sidebar selection, independent of the content's project filter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub navigation_project: Option<ProjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overview_project: Option<ProjectId>,
    /// Fetch the nearest newer page instead of the nearest older page.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
    pub project: Option<ProjectId>,
    pub view: String,
    pub role: String,
    pub closed: bool,
    pub archived: Vec<CommandId>,
    /// Page size for list views; ignored by the complete Overview.
    pub page_size: Option<usize>,
    pub bucket: Bucket,
    pub q: String,
    /// List keyset cursor; Overview does not accept continuation cursors.
    pub before_key: Option<u64>,
    pub before_id: Option<String>,
    pub before_sequence: Option<u64>,
    pub intent: Option<TicketId>,
    pub session: Option<CommandId>,
    pub direct: Option<CommandId>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageCursor {
    pub sort_key: u64,
    pub id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ViewResponse {
    /// The original runner has lost contact for the selected intent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runner_offline: bool,
    /// Counts for the complete filtered Overview board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview_counts: Option<OverviewCounts>,
    /// Both project activity buckets for the selected project, role and search,
    /// independent of the selected bucket, cursor and page size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_counts: Option<ActivityCounts>,
    /// Both Directs buckets for the selected project and search, independent
    /// of the selected bucket, cursor and page size. Excludes release agents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_counts: Option<ActivityCounts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation: Option<NavigationCounts>,
    /// Picker metadata for every project in the compact snapshot, regardless of selection.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub project_picker: std::collections::BTreeMap<ProjectId, ProjectPickerEntry>,
    #[serde(default)]
    pub previous: Option<PageCursor>,
    pub snapshot: super::Snapshot,
    pub rows: Vec<IntentRow>,
    pub next: Option<PageCursor>,
    pub next_sequence: Option<u64>,
    pub counts: Vec<IntentCounts>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverviewCounts {
    pub orchestrator: usize,
    pub implementer: usize,
    pub validation: usize,
    pub acceptance: usize,
}
/// Full counts for the two buckets of a scoped session list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityCounts {
    pub active: usize,
    pub archive: usize,
}
/// Project-wide navigation totals, never counts of the current list page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavigationCounts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_revision: Option<u64>,
    #[serde(default)]
    pub overview_attention: Option<OverviewAttention>,
    /// The legacy `questions` indicator is for acceptance rather than a question.
    #[serde(default)]
    pub overview_waiting_acceptance: bool,
    /// Earliest visible Intent wait timeout; clients update color without a request.
    #[serde(default)]
    pub overview_wait_yellow_at_ms: Option<u64>,
    pub project_id: ProjectId,
    pub intents: usize,
    pub drafts: usize,
    pub sync_attention: bool,
    pub working_sessions: usize,
    pub activity_working: usize,
    pub activity_open: usize,
    #[serde(default)]
    pub working_agents: Option<usize>,
    /// Status of the project's open manual Directs, independent of list filters.
    #[serde(default)]
    pub directs_attention: Option<DirectsAttention>,
    /// Total open manual chats, independent of list pagination and search.
    #[serde(default)]
    pub directs_open: Option<usize>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectsAttention {
    #[default]
    Idle,
    Working,
    NeedsInput,
    WorkingNeedsInput,
}

impl DirectsAttention {
    pub fn summarize(statuses: impl IntoIterator<Item = Self>) -> Self {
        let mut working = false;
        let mut needs_input = false;
        for status in statuses {
            working |= matches!(status, Self::Working | Self::WorkingNeedsInput);
            needs_input |= matches!(status, Self::NeedsInput | Self::WorkingNeedsInput);
        }
        match (working, needs_input) {
            (true, true) => Self::WorkingNeedsInput,
            (true, false) => Self::Working,
            (false, true) => Self::NeedsInput,
            (false, false) => Self::Idle,
        }
    }
}
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/desktop_reads/support/directs_attention_preserves_work_and_questions_independently.rs"));
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverviewAttention {
    Completed,
    Waiting,
    Working,
    Questions,
    Blocked,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPickerEntry {
    /// Presence of .factory/validate.sh in the selected project's confirmed Git
    /// commit. Omitted when that repository cannot yet be inspected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_script: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_script_observation: Option<crate::project_sync::ObservationStatus>,
    pub has_logo: bool,
    pub overview_attention: Option<OverviewAttention>,
    pub overview_waiting_acceptance: bool,
    #[serde(default)]
    pub overview_wait_yellow_at_ms: Option<u64>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionCounts {
    pub total: usize,
    pub answered: usize,
    pub queued: usize,
    pub needs_answer: usize,
}
#[derive(Debug)]
pub enum ResponseEncodingError {
    TooLarge(usize),
    InvalidJson(serde_json::Error),
}
/// Overview is a complete board, not a byte-bounded transport page.
pub fn view_response_limit(view: &str) -> Option<usize> {
    (view != "overview").then_some(RESPONSE_LIMIT)
}

pub fn encode_view_response(
    response: &ViewResponse,
    view: &str,
) -> Result<Vec<u8>, ResponseEncodingError> {
    let bytes = serde_json::to_vec(response).map_err(ResponseEncodingError::InvalidJson)?;
    if view_response_limit(view).is_some_and(|limit| bytes.len() > limit) {
        return Err(ResponseEncodingError::TooLarge(bytes.len()));
    }
    Ok(bytes)
}

/// Shrink an already computed Intent page without rerunning SQL, navigation or
/// token evaluation. The keyset edge follows the retained rows in either direction.
pub fn shrink_intent_page(response: &mut ViewResponse, reverse: bool) -> bool {
    if response.rows.len() <= 1 {
        return false;
    }
    let keep = response.rows.len() / 2;
    if reverse {
        response.rows.drain(..response.rows.len() - keep);
    } else {
        response.rows.truncate(keep);
    }
    let edge = if reverse {
        response.rows.first()
    } else {
        response.rows.last()
    }
    .unwrap();
    let cursor = Some(PageCursor {
        sort_key: edge.created_unix_ms,
        id: edge.id.to_string(),
    });
    if reverse {
        response.previous = cursor;
    } else {
        response.next = cursor;
    }
    let tickets = response
        .rows
        .iter()
        .map(|row| row.id)
        .collect::<std::collections::BTreeSet<_>>();
    let snapshot = &mut response.snapshot;
    let mut commands = response
        .rows
        .iter()
        .flat_map(|row| [row.execution_command, row.requested_session])
        .flatten()
        .collect::<std::collections::BTreeSet<_>>();
    // Reviewers and the previous turn are part of the retained Intent's context.
    for command in &snapshot.commands {
        if command
            .agent_spec
            .as_ref()
            .and_then(|spec| spec.review_of)
            .is_some_and(|id| tickets.contains(&id))
        {
            commands.insert(command.id);
        }
    }
    loop {
        let before = commands.len();
        for command in &snapshot.commands {
            if commands.contains(&command.id) {
                if let Some(continuation) = command
                    .agent_spec
                    .as_ref()
                    .and_then(|spec| spec.continuation.as_ref())
                {
                    commands.insert(continuation.previous_command_id);
                }
            }
        }
        if before == commands.len() {
            break;
        }
    }
    snapshot
        .commands
        .retain(|command| commands.contains(&command.id));
    let streams = snapshot
        .commands
        .iter()
        .map(|command| command.stream_id)
        .collect::<std::collections::BTreeSet<_>>();
    snapshot
        .streams
        .retain(|stream| streams.contains(&stream.id));
    snapshot
        .questions
        .retain(|question| commands.contains(&question.command_id));
    snapshot
        .prompt_deliveries
        .retain(|delivery| commands.contains(&delivery.command_id));
    snapshot
        .token_totals
        .by_execution
        .retain(|id, _| commands.contains(id));
    snapshot
        .token_totals
        .by_intent
        .retain(|id, _| tickets.contains(id));
    snapshot
        .intent_line_counts
        .retain(|id, _| tickets.contains(id));
    snapshot
        .intent_session_activity
        .retain(|id, _| tickets.contains(id));
    true
}

#[cfg(test)]
#[path = "../tests/unit/desktop_reads/tests.rs"]
mod tests;
