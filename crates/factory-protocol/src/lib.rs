//! Factory v1 wire contract, separate from the OpenCode API contract.
use factory_core::*;
pub mod directs;
pub mod subagents;
pub const REPORT_STREAM_HEADER: &str = "x-factory-report-stream";
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    Archive,
    Statistics,
    Navigation,
    Subagent,
    Control,
    Termination,
    Compaction,
    Interrupt,
    Selection,
    PromptQueue,
    Questions,
    Observe,
    Excerpt,
}
pub mod chat_admin;
pub mod process_logs;
pub mod provider_usage;
pub mod releases;
pub mod runner_diagnostics;
pub mod settings_values;
pub mod statistics;
pub mod sync_cli;
include!("intent_order.rs");

pub const DELETE_TASK_CAPABILITY: &str = "delete-intent-v2";

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteTask {
    pub request_id: RequestId,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationRecoveryClaim {
    pub grant_id: RequestId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationRecoveryRelease {
    pub grant_id: RequestId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/recovery_release_accepts_existing_claims_and_roundtrips_errors.rs"
));

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportRecoveredPublication {
    pub request_id: RequestId,
    pub grant_id: RequestId,
    pub ownership_epoch: u64,
    pub base_branch: String,
    pub snapshot_commit: String,
    pub target_commit: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportRecoveredReviewSnapshot {
    pub request_id: RequestId,
    pub grant_id: RequestId,
    pub ownership_epoch: u64,
    pub snapshot_commit: String,
    pub unchanged_tree: bool,
}
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u16 = 2;
/// Bound registration metadata without truncating the current runner's feature set.
pub const MAX_RUNNER_CAPABILITIES: usize = 64;
pub const VERSION_HEADER: &str = "x-factory-protocol";
pub const RUNNER_HEADER: &str = "x-factory-runner-registration";
mod desktop;
pub use desktop::*;
pub mod network;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestCompaction {
    pub request_id: RequestId,
    pub expected_stream_revision: Revision,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContinueAgent {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub previous_command_id: CommandId,
    pub prompt: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloseSession {
    pub request_id: RequestId,
    pub expected_stream_revision: Revision,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetSupervisor {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub stream_id: StreamId,
    pub enabled: bool,
    pub evaluation_budget: u32,
    pub interval_seconds: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportCompaction {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
    pub state: CompactionState,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportArchive {
    pub ownership_epoch: u64,
    pub batch: ArchiveBatch,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportArchiveBlob {
    pub ownership_epoch: u64,
    pub chunk: ArchiveBlobChunk,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateKnowledge {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<SupersedeKnowledge>,
    pub request_id: RequestId,
    pub project_id: ProjectId,
    pub ticket_id: Option<TicketId>,
    pub title: String,
    pub content: String,
    pub source: String,
    pub source_command: Option<CommandId>,
    pub priority: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupersedeKnowledge {
    pub id: KnowledgeId,
    pub expected_revision: Revision,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetireKnowledge {
    pub request_id: RequestId,
    pub expected_revision: Revision,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateDevice {
    pub name: String,
    pub role: DeviceRole,
    pub runner_id: Option<RunnerId>,
}
// Secret-bearing DTOs deliberately do not implement Debug.
#[derive(Serialize, Deserialize)]
pub struct DeviceCredential {
    pub device: Device,
    pub token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterRunner {
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub id: RunnerId,
    pub instance_id: InstanceId,
    pub name: String,
    pub location: RunnerLocation,
    pub version: String,
    pub opencode: OpenCodeStatus,
}
pub const SESSION_LIFECYCLE_CAPABILITY: &str = "session-lifecycle-v1";
pub const RUNNER_MANAGEMENT_CAPABILITY: &str = "runner-management-v1";
pub const WORKSPACE_HEALTH_CAPABILITY: &str = "workspace-health-v1";
/// A startup policy, not a missing tool capability. Existing work may drain.
pub const NO_INTENTS_CAPABILITY: &str = "no-intents-v1";
pub const RUNNER_WORKSPACE_HEADER: &str = "x-factory-runner-workspace";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunnerDetails {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<RunnerIssue>,
    pub name: String,
    pub workspace_path: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerName {
    pub name: String,
}
pub const REPO_SKILLS_CAPABILITY: &str = "repo-skills-v1";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProjectSkills {
    pub revision: factory_core::Revision,
    pub repo_skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub factory_skills: Vec<FactorySkillRef>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetProjectSkills {
    pub request_id: factory_core::RequestId,
    pub expected_revision: factory_core::Revision,
    pub repo_skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub factory_skills: Vec<FactorySkillRef>,
}
pub mod skills;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Heartbeat {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issues: Option<Vec<RunnerIssue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_catalog: Option<models::ClaudeCatalog>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_usage: Option<provider_usage::ProviderUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resources: Option<factory_core::resources::ResourceUsage>,
    pub registration_id: RegistrationId,
    pub opencode: OpenCodeStatus,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    pub registration_id: RegistrationId,
    pub boot_id: BootId,
    pub heartbeat_seconds: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunnerView {
    /// Process identity, not the credential used for registration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<InstanceId>,
    /// A replacement is actively trying to register behind the previous lease.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub starting: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_error: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<RunnerIssue>,
    /// Set in desktop presence while this runner has an active release.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub release_running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resources: Option<factory_core::resources::ResourceUsage>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub project_sync_status: std::collections::BTreeMap<ProjectId, project_sync::ProjectStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_sync: Option<project_sync::RunnerStatus>,
    /// Runner-measured HTTP round-trip time to the Factory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ping_ms: Option<u64>,
    /// Public address observed for a local runner; socket peer for a server runner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<std::net::IpAddr>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub id: RunnerId,
    pub name: String,
    pub location: RunnerLocation,
    pub version: String,
    pub connection: ConnectionState,
    pub last_seen_unix_ms: u64,
    pub opencode: OpenCodeStatus,
}

impl RunnerView {
    pub fn no_intents(&self) -> bool {
        self.capabilities
            .iter()
            .any(|capability| capability == NO_INTENTS_CAPABILITY)
    }

    /// Synchronization can run on a project other than the one the client is showing.
    pub fn syncing(&self) -> bool {
        self.project_sync.is_some_and(|sync| sync.syncing)
            || self.project_sync_status.values().any(|sync| sync.syncing)
    }
}

/// Active operational failures, independent of the heartbeat connection state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerIssue {
    pub operation: String,
    pub message: String,
    /// Set by the execution path, never inferred from operation names or error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrying: Option<bool>,
}

impl RunnerIssue {
    pub fn is_result_delivery(&self) -> bool {
        self.operation.starts_with("Result delivery ")
    }

    /// Only the producer owns retry policy.
    pub fn automatically_retried(&self) -> bool {
        self.retrying == Some(true)
    }

    pub fn valid(&self) -> bool {
        !self.operation.trim().is_empty()
            && self.operation.len() <= 160
            && !self.message.trim().is_empty()
            && self.message.len() <= 4096
    }
}

#[cfg(test)]
#[path = "../tests/unit/lib/runner_health_tests.rs"]
mod runner_health_tests;

pub const DESKTOP_PRESENCE_CAPABILITY: &str = "desktop-presence-v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerActivity {
    pub running: usize,
    pub waiting: usize,
    pub queued: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunnerWork {
    pub kind: String,
    pub role: Option<String>,
    pub project: String,
    pub intent_key: Option<String>,
    pub title: Option<String>,
}

/// Infrastructure state, without loading the durable task snapshot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DesktopPresence {
    /// Active authenticated sync transports; an empty list means none connected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connected_desktops: Option<Vec<RequestId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_resources: Option<factory_core::resources::ResourceUsage>,
    pub runners: Vec<RunnerView>,
    /// Global command counts. An empty map means all runners are idle; omission
    /// means the counts are unavailable (for example on older servers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner_activity: Option<std::collections::BTreeMap<RunnerId, RunnerActivity>>,
    /// Running commands from the same observation as the counts, across all projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner_work: Option<std::collections::BTreeMap<RunnerId, Vec<RunnerWork>>>,
    pub instances: Vec<OpenCodeInstance>,
    pub clients: Vec<ClientPresence>,
    /// Global sync metadata for the header, independent of the selected view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_sync: Option<std::collections::BTreeMap<ProjectId, project_sync::HeaderProject>>,
}

#[cfg(test)]
#[path = "../tests/unit/lib/resource_compatibility_tests.rs"]
mod resource_compatibility_tests;

/// Removal/setup safety check for exactly one runner, without task history.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RunnerWorkStatus {
    pub runner_id: RunnerId,
    pub busy: bool,
    pub ready: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentProblem {
    pub ticket_id: TicketId,
    pub command_id: CommandId,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solution: Option<IntentSolution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<McpBlocker>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpBlocker {
    pub id: String,
    pub optional: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkipBlockedMcp {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub previous_command: CommandId,
    pub mcp_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentSolution {
    RetryIntegration,
    ContinueSession,
    RetryWorkspace,
    ReassignSession,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptIntentSolution {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub previous_command: CommandId,
}

pub const DRAFT_RESET_CAPABILITY: &str = "intent-draft-reset-v1";
pub const MERGER_DRAFT_RESET_CAPABILITY: &str = "intent-merger-draft-reset-v1";
pub const DISCARDED_SESSION_REASON: &str = "intent returned to draft";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnIntentToDraft {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub previous_command: CommandId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftReset {
    pub request_id: RequestId,
    pub ticket_id: TicketId,
    pub command_id: CommandId,
    pub root_id: CommandId,
    pub stream_id: StreamId,
    pub ownership_epoch: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merger_commands: Vec<CommandId>,
}

pub const INTENT_ATTENTION_EVENT: &str = "intent.attention_required";

/// Net line counts from the undimensioned file statistics, as decimal strings.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IntentLineCounts {
    pub added: String,
    pub removed: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    /// Runner-observed directories for the commands in this view.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub execution_workspaces: std::collections::BTreeMap<CommandId, String>,
    /// Durable display identities, independent of the current heartbeat registry.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub runner_names: std::collections::BTreeMap<RunnerId, String>,
    /// Background scheduler projection; independent of pagination and filters.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub project_capacity: std::collections::BTreeMap<ProjectId, ProjectCapacity>,
    /// Server-derived operating state. Older servers may omit this projection.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub session_states: std::collections::BTreeMap<CommandId, interactive::InteractiveState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_resources: Option<factory_core::resources::ResourceUsage>,
    /// Present only on the opt-in desktop projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_archive: Option<std::collections::BTreeMap<ProjectId, IntentArchiveSummary>>,
    /// Bounded captions and associations, not archive list rows or details.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub intent_archive_context: Vec<Ticket>,
    #[serde(default)]
    pub project_sync: std::collections::BTreeMap<ProjectId, project_sync::State>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub release_failures: Vec<releases::FailureNotice>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub intent_routing_commands: std::collections::BTreeMap<TicketId, CommandId>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub intent_integration_activity:
        std::collections::BTreeMap<TicketId, desktop_reads::IntegrationPreview>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manual_sessions: Vec<CommandId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompt_deliveries: Vec<PromptDeliveryState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deferred_manual_turns: Vec<RunnerCommand>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub draft_resets: Vec<DraftReset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub intent_problems: Vec<IntentProblem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directs: Vec<directs::Direct>,
    /// Optional feature metadata; an older server may omit this entirely.
    #[serde(default)]
    pub server_capabilities: Vec<String>,
    /// Observed input + output tokens; absent entries have no recorded usage.
    #[serde(default, skip_serializing_if = "ObservedTokenTotals::is_empty")]
    pub token_totals: ObservedTokenTotals,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub intent_line_counts: std::collections::BTreeMap<TicketId, IntentLineCounts>,
    /// Last durable activity per OpenCode session, excluding presence heartbeats.
    #[serde(default)]
    pub session_activity_unix_ms: std::collections::BTreeMap<String, u64>,
    /// Durable failure time per command; absent from older servers.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub command_failed_unix_ms: std::collections::BTreeMap<CommandId, u64>,
    #[serde(default)]
    pub editable_tasks: std::collections::BTreeMap<TicketId, Revision>,
    #[serde(default)]
    pub session_titles: std::collections::BTreeMap<String, String>,
    /// Latest bounded OpenCode text for each displayed intent. An empty value
    /// means that a session was observed but has not reported displayable activity.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub intent_session_activity: std::collections::BTreeMap<TicketId, String>,
    /// Desktop metadata transport: binary inputs and full execution prompts are
    /// fetched on demand. Long execution prompt previews end with an ellipsis.
    #[serde(default)]
    pub payloads_deferred: bool,
    #[serde(default)]
    pub session_closures: Vec<SessionClosure>,
    /// Current selection for the next turn, separate from immutable execution profiles.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub session_models: std::collections::BTreeMap<CommandId, models::ModelSelection>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub session_reasoning: std::collections::BTreeMap<CommandId, factory_core::Reasoning>,
    #[serde(default)]
    pub compactions: Vec<Compaction>,
    #[serde(default)]
    pub runtime_terminations: Vec<RuntimeTermination>,
    #[serde(default)]
    pub scheduler_policies: Vec<SchedulerPolicy>,
    #[serde(default)]
    pub token_budgets: Vec<TokenBudget>,
    pub protocol_version: u16,
    pub server_version: String,
    pub boot_id: BootId,
    // This is a live registry revision, NOT a durable event replay cursor.
    pub revision: Revision,
    pub runners: Vec<RunnerView>,
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub tickets: Vec<Ticket>,
    /// Durable project/ticket event cursor, independent of the live runner revision.
    #[serde(default)]
    pub event_cursor: u64,
    #[serde(default)]
    pub streams: Vec<Workstream>,
    #[serde(default)]
    pub commands: Vec<RunnerCommand>,
    #[serde(default)]
    pub questions: Vec<Question>,
    #[serde(default)]
    pub controls: Vec<StreamControl>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCapacity {
    pub occupied: usize,
    pub waiting: usize,
    pub limit: usize,
}

pub mod desktop_reads;
pub mod interactive;

pub const INTENT_ARCHIVE_PAGE_SIZE: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentArchiveSummary {
    pub count: usize,
    /// Opaque fingerprint of archive membership and ticket revisions.
    pub version: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct IntentArchiveCursor {
    pub created_unix_ms: u64,
    pub id: TicketId,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct IntentArchiveQuery {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub q: String,
    // Both fields are required for an older page; keep the HTTP query flat.
    pub before_time: Option<u64>,
    pub before_id: Option<TicketId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct IntentArchiveRow {
    pub id: TicketId,
    #[serde(default)]
    pub key: String,
    pub title: String,
    pub intent_title: Option<String>,
    pub has_prompt: bool,
    pub preview: String,
    pub status: TicketState,
    pub execution_command: Option<CommandId>,
    pub created_unix_ms: u64,
    pub state_changed_unix_ms: u64,
    pub attachment_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct IntentArchivePage {
    pub rows: Vec<IntentArchiveRow>,
    pub next_before: Option<IntentArchiveCursor>,
}

include!("execution_requests.rs");

pub mod intent_history;
#[cfg(test)]
#[path = "../tests/unit/intent_state_contract_tests.rs"]
mod intent_state_contract_tests;
pub mod project_agents;
pub mod project_checks;
