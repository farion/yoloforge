//! List contracts deliberately cannot carry execution bodies or attachment bytes.
use factory_core::{CommandId, ProjectId, Revision, RunnerId, TicketId, TicketState};
use serde::{Deserialize, Serialize};

pub const PAGE_SIZE: usize = 25;
pub const RESPONSE_LIMIT: usize = 200_000;
pub const CAPABILITY: &str = "indexed-desktop-reads-v1";
pub const SCROLL_CAPABILITY: &str = "bidirectional-desktop-scroll-v1";
pub const TAB_ACTIVITY_CAPABILITY: &str = "desktop-tab-activity-v1";
pub const TAB_STATUS_CAPABILITY: &str = "desktop-tab-status-v1";
pub const PAGE_CONTEXT_CAPABILITY: &str = "overview-page-context-v1";
pub const SHARED_METADATA_CAPABILITY: &str = "shared-desktop-metadata-v1";
pub const SHARED_UNCHANGED: &str = "shared-desktop-metadata-unchanged-v1";

/// Stored integration activity for a tile; never triggers Git or OpenCode work.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationPreview {
    pub command: Option<CommandId>,
    pub git_commands: Vec<String>,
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
            depends_on: vec![],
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
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub review_outcomes: std::collections::BTreeMap<factory_core::CommandId, ReviewOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration: Option<IntentIntegration>,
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
    Git { operation: String, exit_code: Option<i32>, spawn_failed: bool },
    Conflict,
    Agent { state: factory_core::CommandState },
    Candidate { commit: String },
    Validation { state: String, commit: String },
    Integrated { commit: String },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestartOffline {
    pub request_id: factory_core::RequestId,
    pub expected_revision: Revision,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionContext {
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
    /// Continuation of an Overview whose shared metadata was already fetched.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub overview_page_only: bool,
    /// Only clients that actively read /sync-status may omit legacy snapshot
    /// synchronization metadata. A server capability is not client consent.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub independent_sync_status: bool,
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
    pub page_size: Option<usize>,
    pub bucket: Bucket,
    pub q: String,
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
    /// Full Overview scope, independent of the current cursor and page size.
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
#[test]
fn directs_attention_preserves_work_and_questions_independently() {
    use DirectsAttention::*;
    for (statuses, expected) in [
        (vec![], Idle),
        (vec![Idle], Idle),
        (vec![Working, Idle], Working),
        (vec![Idle, Working], Working),
        (vec![NeedsInput, Idle], NeedsInput),
        (vec![Working, NeedsInput], WorkingNeedsInput),
        (vec![NeedsInput, Working, Idle], WorkingNeedsInput),
        (vec![WorkingNeedsInput, Idle], WorkingNeedsInput),
    ] {
        assert_eq!(DirectsAttention::summarize(statuses), expected);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverviewAttention { Completed, Waiting, Working, Questions, Blocked }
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
pub fn encode_view_response(response: &ViewResponse) -> Result<Vec<u8>, ResponseEncodingError> {
    let bytes = serde_json::to_vec(response).map_err(ResponseEncodingError::InvalidJson)?;
    if bytes.len() > RESPONSE_LIMIT {
        return Err(ResponseEncodingError::TooLarge(bytes.len()));
    }
    Ok(bytes)
}

/// Shrink an already computed Intent page without rerunning SQL, navigation or
/// token evaluation. The keyset edge follows the retained rows in either direction.
pub fn shrink_intent_page(response: &mut ViewResponse, reverse: bool) -> bool {
    if response.rows.len() <= 1 {return false;}
    let keep=response.rows.len()/2;
    if reverse {response.rows.drain(..response.rows.len()-keep);} else {response.rows.truncate(keep);}
    let edge=if reverse {response.rows.first()} else {response.rows.last()}.unwrap();
    let cursor=Some(PageCursor {sort_key:edge.created_unix_ms,id:edge.id.to_string()});
    if reverse {response.previous=cursor;} else {response.next=cursor;}
    let tickets=response.rows.iter().map(|row|row.id).collect::<std::collections::BTreeSet<_>>();
    let snapshot=&mut response.snapshot;
    snapshot.intent_routing_commands.retain(|id,_|tickets.contains(id));
    let mut commands=response.rows.iter().flat_map(|row|[row.execution_command,row.requested_session])
        .flatten().chain(snapshot.intent_routing_commands.values().copied())
        .collect::<std::collections::BTreeSet<_>>();
    // Reviewers and the previous turn are part of the retained Intent's context.
    for command in &snapshot.commands {
        if command.agent_spec.as_ref().and_then(|spec|spec.review_of).is_some_and(|id|tickets.contains(&id)) {
            commands.insert(command.id);
        }
    }
    loop {
        let before=commands.len();
        for command in &snapshot.commands {
            if commands.contains(&command.id) {
                if let Some(continuation)=command.agent_spec.as_ref().and_then(|spec|spec.continuation.as_ref()) {
                    commands.insert(continuation.previous_command_id);
                }
            }
        }
        if before==commands.len() {break;}
    }
    snapshot.commands.retain(|command|commands.contains(&command.id));
    let streams=snapshot.commands.iter().map(|command|command.stream_id).collect::<std::collections::BTreeSet<_>>();
    snapshot.streams.retain(|stream|streams.contains(&stream.id));
    snapshot.questions.retain(|question|commands.contains(&question.command_id));
    snapshot.prompt_deliveries.retain(|delivery|commands.contains(&delivery.command_id));
    snapshot.token_totals.by_execution.retain(|id,_|commands.contains(id));
    snapshot.token_totals.by_intent.retain(|id,_|tickets.contains(id));
    snapshot.intent_session_activity.retain(|id,_|tickets.contains(id));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byte_budget_reuses_shared_facts_and_preserves_keyset_edges_both_ways() {
        let project=ProjectId::new();
        let make=|| {
            let snapshot=serde_json::from_value(serde_json::json!({
                "protocol_version":crate::PROTOCOL_VERSION,"server_version":"test",
                "boot_id":factory_core::BootId::new(),"revision":7,"runners":[],
            })).unwrap();
            let rows=(1..=4).rev().map(|time| {
                let ticket:factory_core::Ticket=serde_json::from_value(serde_json::json!({
                    "id":TicketId::new(),"project_id":project,"revision":1,"key":"INT-1",
                    "title":"row","description":"","acceptance_criteria":"","priority":1,
                    "status":"backlog","created_unix_ms":time,"updated_unix_ms":time,
                })).unwrap();
                IntentRow::from_ticket(&ticket)
            }).collect::<Vec<_>>();
            ViewResponse {runner_offline:false,overview_counts:Some(OverviewCounts {orchestrator:100,..Default::default()}),
                activity_counts:None,direct_counts:None,navigation:None,project_picker:Default::default(),
                previous:None,next:None,next_sequence:None,counts:vec![],snapshot,rows}
        };
        for reverse in [false,true] {
            let mut page=make();
            let rows=page.rows.clone();
            let counts=page.overview_counts;
            let revision=page.snapshot.revision;
            assert!(shrink_intent_page(&mut page,reverse));
            let expected=if reverse {&rows[2..]} else {&rows[..2]};
            assert_eq!(page.rows,expected);
            let edge=if reverse {page.rows.first()} else {page.rows.last()}.unwrap();
            let cursor=if reverse {&page.previous} else {&page.next};
            assert_eq!(cursor.as_ref().unwrap().id,edge.id.to_string());
            assert_eq!(cursor.as_ref().unwrap().sort_key,edge.created_unix_ms);
            assert_eq!(page.overview_counts,counts);
            assert_eq!(page.snapshot.revision,revision);
            assert!(shrink_intent_page(&mut page,reverse));
            assert!(!shrink_intent_page(&mut page,reverse));
        }
    }

    #[test]
    fn legacy_desktop_queries_keep_snapshot_sync_metadata() {
        let query: ViewQuery = serde_json::from_str("{}").unwrap();
        assert!(!query.independent_sync_status);
        assert!(serde_json::to_value(&query).unwrap().get("independent_sync_status").is_none());
        let query = ViewQuery { independent_sync_status: true, ..query };
        assert_eq!(serde_json::to_value(query).unwrap()["independent_sync_status"], true);
    }
    #[test]
    fn intent_context_is_metadata_only_even_when_original_prompt_and_files_are_large() {
        let prompt = "original private input ".repeat(20_000);
        let file = factory_core::PromptFile::from_bytes(
            "original.bin".into(),
            &b"original file bytes".repeat(20_000),
        )
        .unwrap();
        let ticket: factory_core::Ticket = serde_json::from_value(serde_json::json!({
            "id":TicketId::new(),"project_id":ProjectId::new(),"revision":1,"key":"INT-1",
            "title":"Selected intent","description":prompt,"prompt":prompt,"acceptance_criteria":"",
            "priority":1,"status":"backlog","created_unix_ms":1,"updated_unix_ms":1,"files":[file]
        }))
        .unwrap();
        let context = IntentContext {
            review_outcomes: Default::default(),
            integration: None,
            intent: IntentRow::from_ticket(&ticket),
            streams: vec![],
            commands: vec![],
            questions: vec![],
            next_before: None,
            problem: None,
            runner_offline: false,
        };
        let value = serde_json::to_value(&context).unwrap();
        assert!(
            value.get("ticket").is_none(),
            "Do not disguise display metadata as a complete ticket"
        );
        for field in [
            "prompt",
            "files",
            "images",
            "description",
            "acceptance_criteria",
            "depends_on",
        ] {
            assert!(
                value["intent"].get(field).is_none(),
                "Original field {field} leaked into display context"
            );
        }
        assert_eq!(context.intent.preview.chars().count(), 320);
        assert!(context.intent.preview.ends_with('…'));
        assert_eq!(context.intent.attachment_count, 1);
        assert!(serde_json::to_vec(&context).unwrap().len() < RESPONSE_LIMIT);
        assert_eq!(ticket.prompt.as_deref(), Some(prompt.as_str()));
        assert!(
            !ticket.files[0].data.is_empty(),
            "Creating metadata must not change originals"
        );
    }

    #[test]
    fn maximum_list_page_has_no_detail_fields_and_fits_uncompressed_budget() {
        let rows = (0..PAGE_SIZE)
            .map(|i| IntentRow {
                id: TicketId::new(),
                project_id: ProjectId::new(),
                revision: Revision(1),
                key: "P-123456".into(),
                title: "🔧".repeat(160),
                intent_title: Some("🔧".repeat(160)),
                has_prompt: true,
                preview: "🔧".repeat(320),
                status: TicketState::InProgress,
                draft: false,
                execution_command: Some(CommandId::new()),
                created_unix_ms: i as u64,
                requested_session: None,
                requested_runner: None,
                routing_note: "🔧".repeat(320),
                priority: 1,
                updated_unix_ms: i as u64,
                state_changed_unix_ms: i as u64,
                attachment_count: 100,
            })
            .collect();
        let raw = serde_json::to_vec(&IntentPage { rows, next: None }).unwrap();
        assert!(raw.len() < RESPONSE_LIMIT, "{} bytes", raw.len());
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        let row = value["rows"][0].as_object().unwrap();
        for field in [
            "prompt",
            "files",
            "images",
            "commands",
            "result",
            "agent_spec",
            "history",
        ] {
            assert!(
                !row.contains_key(field),
                "{field} must be fetched through details"
            );
        }
    }

    #[test]
    fn normal_response_guard_rejects_accidental_original_bodies() {
        let snapshot: super::super::Snapshot = serde_json::from_value(serde_json::json!({
            "protocol_version":super::super::PROTOCOL_VERSION,"server_version":"test",
            "boot_id":factory_core::BootId::new(),"revision":0,"runners":[],
        }))
        .unwrap();
        let mut response = ViewResponse {
            runner_offline: false,
            overview_counts: Some(OverviewCounts { acceptance: 1_000_000, ..Default::default() }),
            activity_counts: Some(ActivityCounts { active: 0, archive: 1_000_000 }),
            direct_counts: Some(ActivityCounts { active: 32, archive: 67 }),
            navigation: Some(NavigationCounts {
                overview_attention: Some(OverviewAttention::Blocked),
                overview_waiting_acceptance: false,
                overview_wait_yellow_at_ms: None,
                project_id:ProjectId::new(),intents:1_000_000,drafts:100_000,
                working_sessions:10_000,activity_working:10_000,activity_open:10_000,
                working_agents:Some(10_000),directs_attention:Some(DirectsAttention::NeedsInput),
                sync_attention:true,directs_open:Some(32),
            }),
            project_picker: Default::default(),
            previous: None,
            snapshot,
            rows: vec![],
            next: None,
            next_sequence: None,
            counts: vec![],
        };
        assert!(encode_view_response(&response).unwrap().len() < 2000);
        let mut wire = serde_json::to_value(&response).unwrap();
        assert!(wire.get("project_picker").is_none());
        assert_eq!(wire["direct_counts"], serde_json::json!({"active": 32, "archive": 67}));
        assert_eq!(wire["navigation"]["directs_open"], serde_json::json!(32));
        assert_eq!(
            serde_json::from_slice::<ViewResponse>(&encode_view_response(&response).unwrap())
                .unwrap().navigation,
            response.navigation,
            "The server response must carry the project-wide chat total to clients"
        );
        wire.as_object_mut().unwrap().remove("direct_counts");
        let legacy = serde_json::from_value::<ViewResponse>(wire).unwrap();
        assert!(legacy.direct_counts.is_none());
        assert!(legacy.project_picker.is_empty());
        let active = response.navigation.as_ref().unwrap().project_id;
        let other = ProjectId::new();
        response.project_picker.insert(active, ProjectPickerEntry { overview_attention: Some(OverviewAttention::Blocked), ..Default::default() });
        response.project_picker.insert(other, ProjectPickerEntry { has_logo: true, overview_attention: Some(OverviewAttention::Questions), overview_waiting_acceptance: true, ..Default::default() });
        let encoded = encode_view_response(&response).unwrap();
        assert!(encoded.len() < 2000);
        assert_eq!(serde_json::from_slice::<ViewResponse>(&encoded).unwrap().project_picker, response.project_picker);
        response.snapshot.commands.push(serde_json::from_value(serde_json::json!({
            "id":factory_core::CommandId::new(),"stream_id":factory_core::StreamId::new(),
            "runner_id":factory_core::RunnerId::new(),"ownership_epoch":1,
            "kind":"run_agent","state":"succeeded","created_unix_ms":1,"result":null,
            "agent_spec":{"prompt":"original context".repeat(RESPONSE_LIMIT),
                "profile":{"toolchain":"","start_command":"","test_command":"","provider_id":"p","model_id":"m"}}
        })).unwrap());
        assert!(matches!(
            encode_view_response(&response),
            Err(ResponseEncodingError::TooLarge(_))
        ));
    }
}
