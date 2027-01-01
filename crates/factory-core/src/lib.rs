//! Domain vocabulary. No network, database or OpenCode dependencies.
use serde::{Deserialize, Serialize};
use std::{fmt, time::Duration};
use uuid::Uuid;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckoutPhase {
    Waiting,
    Syncing,
    Current,
    LocalChanges,
    Unavailable,
}
pub fn default_session_limit() -> u8 {
    2
}
mod images;
pub mod intent_order;
mod reasoning;
pub use reasoning::Reasoning;
mod runner_paths;
pub use runner_paths::absolute_runner_path;
mod harness;
pub use harness::*;
mod native_questions;
pub use images::*;
pub use native_questions::*;
mod project_logo;
pub use project_logo::*;
mod archive_files;
mod diagnostic_redaction;
pub use diagnostic_redaction::{redact_diagnostic, redact_git_output};
pub mod direct_recovery;
pub mod prompts;
pub use archive_files::*;
mod input_purge;
pub mod statistics;
pub mod statistics_measurements;
pub mod statistics_native;
pub use input_purge::*;
pub const TASK_IMAGES_CAPABILITY: &str = "task-images-v1";
pub const CONTEXT_PLANNING_CAPABILITY: &str = "context-planning-v1";
pub const LOCAL_PROJECT_CAPABILITY: &str = "local-project-create-v1";

macro_rules! id {
    ($name:ident) => {
        #[derive(
            Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub Uuid);
        impl $name {
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
        impl std::str::FromStr for $name {
            type Err = uuid::Error;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                s.parse().map(Self)
            }
        }
    };
}
id!(ProjectId);
id!(TicketId);
id!(StreamId);
id!(RunnerId);
id!(InstanceId);
id!(RegistrationId);
id!(RequestId);
id!(BootId);
id!(CommandId);
id!(QuestionId);
id!(DeviceId);
id!(KnowledgeId);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactionState {
    Requested,
    Admitted,
    Running,
    Succeeded,
    Failed,
    Rejected,
    Unknown,
    Aborted,
}
impl CompactionState {
    pub fn terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Rejected | Self::Aborted
        )
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compaction {
    pub request_id: RequestId,
    pub command_id: CommandId,
    pub session_id: String,
    pub message_id: String,
    pub reason: String,
    pub revision: Revision,
    pub state: CompactionState,
    pub summary: String,
}
pub fn compaction_message_id(id: RequestId) -> String {
    format!("msg_factory_compact_{}", id.0.simple())
}
pub mod conversation_order;

/// Untruncated projected OpenCode messages, optionally augmented with bounded file snapshots.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveBatch {
    pub session_id: String,
    pub revision: u64,
    pub captured_unix_ms: u64,
    pub final_scan_complete: bool,
    pub messages: Vec<serde_json::Value>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveStatus {
    pub session_id: String,
    pub revision: u64,
    pub captured_unix_ms: u64,
    pub final_scan_complete: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchivedMessage {
    pub sequence: u64,
    pub sample_revision: u64,
    pub captured_unix_ms: u64,
    pub message: serde_json::Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchivePage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub termination: Option<RuntimeTermination>,
    pub status: Option<ArchiveStatus>,
    pub entries: Vec<ArchivedMessage>,
    pub next_after: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeNote {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<KnowledgeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<KnowledgeId>,
    pub id: KnowledgeId,
    pub project_id: ProjectId,
    pub ticket_id: Option<TicketId>,
    pub revision: Revision,
    pub title: String,
    pub content: String,
    pub source: String,
    pub source_command: Option<CommandId>,
    pub priority: u8,
    pub retired: bool,
    pub created_unix_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KnowledgeContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_plan: Option<ContextTokenCount>,
    pub notes: Vec<KnowledgeNote>,
    pub text: String,
    pub budget_bytes: usize,
    pub omitted: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceRole {
    Admin,
    Operator,
    Runner,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    pub role: DeviceRole,
    pub runner_id: Option<RunnerId>,
    pub created_unix_ms: u64,
    pub revoked: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionExcerpt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    pub session_id: String,
    pub revision: Revision,
    pub captured_unix_ms: u64,
    pub older_omitted: bool,
    pub messages: Vec<ExcerptMessage>,
}
pub const SESSION_ACTIVITY_MAX_CHARS: usize = 600;
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExcerptMessage {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlAction {
    Pause,
    Resume,
}
pub const CONTAINER_FREEZE_CAPABILITY: &str = "container-freeze-v1";
pub const RUNTIME_TERMINATION_CAPABILITY: &str = "runtime-termination-v1";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeRef {
    pub container_id: String,
    pub started_at: String,
}
/// Durable runner-observed identity, saved centrally before the first agent write.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RuntimeBinding {
    pub command_id: CommandId,
    pub stream_id: StreamId,
    pub runner_id: RunnerId,
    pub ownership_epoch: u64,
    pub runtime: RuntimeRef,
    pub daemon_id: String,
    pub endpoint: String,
    pub workspace: String,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminationState {
    Requested,
    Unknown,
    Stopped,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemovalProof {
    pub runtime: RuntimeRef,
    pub daemon_id: String,
    pub observed_unix_ms: u64,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RuntimeTermination {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding: Option<RuntimeBinding>,
    pub request_id: RequestId,
    pub command_id: CommandId,
    pub stream_id: StreamId,
    pub runner_id: RunnerId,
    pub ownership_epoch: u64,
    pub runtime: RuntimeRef,
    pub previous_request: Option<RequestId>,
    pub reason: String,
    pub state: TerminationState,
    pub summary: String,
    pub proof: Option<RemovalProof>,
    pub result: Option<CommandOutput>,
    pub archive_may_be_incomplete: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic_failover: bool,
}
fn pause_action() -> ControlAction {
    ControlAction::Pause
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ContainmentProof {
    pub container_id: String,
    pub started_at: String,
    pub frozen: bool,
    pub observed_unix_ms: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseState {
    Requested,
    HeldBeforeExecution,
    InterruptUnverified,
    SessionInterrupted,
    Frozen,
    ResumeRequested,
    Released,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StreamControl {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<ControlRetry>,
    #[serde(default = "pause_action")]
    pub action: ControlAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<ContainmentProof>,
    pub stream_id: StreamId,
    pub request_id: RequestId,
    pub command_id: Option<CommandId>,
    pub state: PauseState,
    pub summary: String,
    pub previous_status: StreamState,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ControlRetry {
    pub previous_request: RequestId,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    Form,
    Permission,
}

pub const QUESTION_AUTOMATION_PENDING: &str = "automation pending";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionState {
    Pending,
    AnswerQueued,
    Answered,
    Unknown,
    Rejected,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ExternalQuestion {
    pub external_id: String,
    pub kind: QuestionKind,
    pub payload: serde_json::Value,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Question {
    /// Factory receipt time, supplied on conversation reads as a fallback for
    /// native forms that have no link to a message or tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_unix_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub orchestration_note: String,
    pub id: QuestionId,
    pub command_id: CommandId,
    pub session_id: String,
    /// Orders status updates and receipts. Never a precondition for answering.
    #[serde(rename = "revision", default)]
    pub update_seq: Revision,
    pub external: ExternalQuestion,
    pub state: QuestionState,
    pub answer: Option<serde_json::Value>,
    pub answer_request: Option<RequestId>,
}

impl Question {
    /// Runner/Factory control exchange, never a request for a human answer.
    /// Keep the native payload and delivery receipt available in the transcript.
    pub fn is_factory_handoff(&self) -> bool {
        self.external.kind == QuestionKind::Permission
            && self.external.payload["action"].as_str() == Some(FACTORY_HANDOFF_ACTION)
    }
}

mod command_publication;
pub use command_publication::*;
include!("command_domain.rs");

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Revision(pub u64);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Project {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<ProjectLogo>,
    /// Retired compatibility field. Projects never restrict Runner placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner_mapping: Option<ProjectRunnerMapping>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// Removed from normal operation; history and repository files are retained.
    #[serde(default)]
    pub deleted: bool,
    #[serde(default = "default_session_limit")]
    pub max_sessions: u8,
    #[serde(default)]
    pub cross_project_logs: bool,
    #[serde(default)]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub runner_bindings: std::collections::BTreeMap<RunnerId, ProjectLocation>,
    /// Optional device-bound checkouts of a Factory-managed project. Mirrors
    /// receive confirmed project checkpoints, not Factory execution workspaces.
    /// Chats can work directly in these existing project directories.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub mirrors: std::collections::BTreeMap<RunnerId, ProjectMirror>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<ProjectSetup>,
    pub id: ProjectId,
    pub revision: Revision,
    pub name: String,
    pub repository: String,
    pub base_branch: String,
    pub created_unix_ms: u64,
    #[serde(default)]
    pub profile: ExecutionProfile,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectRunnerMapping {
    Automatic,
    Runner(RunnerId),
}
/// Project harness settings and the selected execution-host binding. No credentials.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectSetup {
    #[serde(default)]
    pub repository_source: String,
    pub runner_id: RunnerId,
    pub repository_path: String,
    /// Empty means discover/start the runner user's native OpenCode service.
    pub service_registration: String,
    /// None preserves the repository's native OpenCode config; Some creates a new config.
    pub harness: Option<serde_json::Value>,
}
impl ProjectSetup {
    pub fn has_local_target(&self) -> bool {
        std::path::Path::new(&self.repository_source).is_absolute()
            && self.repository_path.is_empty()
    }
}
pub const PROJECT_SETUP_CAPABILITY: &str = "project-setup-v2";
pub const SYNC_REPOSITORY_PREFIX: &str = "factory:sync:";
pub fn sync_commit(source: &str) -> Option<&str> {
    source
        .strip_prefix(SYNC_REPOSITORY_PREFIX)
        .filter(|oid| valid_git_oid(oid))
}
pub fn valid_git_oid(oid: &str) -> bool {
    matches!(oid.len(), 40 | 64)
        && oid
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
pub fn managed_repository(source: &str) -> bool {
    source == "factory:managed" || sync_commit(source).is_some()
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectLocation {
    pub repository_path: String,
    pub service_registration: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectMirror {
    pub path: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    /// Stable project-scoped human reference, e.g. WOAI-1; never part of the prompt.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// Older clients created released tickets. Missing field preserves that behavior.
    #[serde(default)]
    pub draft: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PromptFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_command: Option<CommandId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_session: Option<CommandId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_runner: Option<RunnerId>,
    /// Request that queued this prompt directly from the session composer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_prompt_request: Option<RequestId>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub routing_note: String,
    /// Orchestrator-generated label, independent of the prompt and result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_title: Option<String>,
    /// Start of the display placeholder window, set on admission (not on reads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_title_requested_unix_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<PromptImage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<TicketId>,
    pub id: TicketId,
    pub project_id: ProjectId,
    pub revision: Revision,
    pub title: String,
    pub description: String,
    pub acceptance_criteria: String,
    /// 0 = low, 1 = normal, 2 = high, 3 = urgent.
    pub priority: u8,
    pub status: TicketState,
    /// Time of the canonical state transition, independent of title/notes.
    #[serde(default)]
    pub state_changed_unix_ms: u64,
    pub created_unix_ms: u64,
    pub updated_unix_ms: u64,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SchedulerPolicy {
    pub project_id: ProjectId,
    pub revision: Revision,
    pub enabled: bool,
    pub runner_ids: Vec<RunnerId>,
    pub max_parallel: u8,
    /// Explicit admission order; dependencies remain independent execution gates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub intent_order: Vec<TicketId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunnerLocation {
    Local,
    Server,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Online,
    Suspect,
    Unreachable,
}

pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(60);
pub const UNREACHABLE_AFTER: Duration = Duration::from_secs(180);
/// One liveness boundary for persisted Runner, instance and Sync projections.
pub const RUNNER_LEASE_MS: u64 = UNREACHABLE_AFTER.as_millis() as u64;

impl ConnectionState {
    pub fn from_age(age: Duration) -> Self {
        if age >= UNREACHABLE_AFTER {
            Self::Unreachable
        } else {
            Self::Online
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamState {
    Idle,
    Queued,
    Running,
    WaitingInput,
    Pausing,
    Paused,
    Blocked,
    Review,
    Completed,
    Failed,
}

mod intent_state;
pub use intent_state::{
    supports_intent_state_capability, ComposerMode, IntentOverviewColumn, TicketState,
    INTENT_STATE_CAPABILITY, PREVIOUS_INTENT_STATE_CAPABILITY,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum OpenCodeStatus {
    NotConfigured,
    Ready { version: String },
    Unsupported { version: String },
    Unavailable,
}
mod usage;
pub use usage::*;
pub mod native_archive;
pub mod resources;
