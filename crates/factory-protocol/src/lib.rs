//! Factory v1 wire contract, separate from the OpenCode API contract.
use factory_core::*;
pub mod directs;
pub mod subagents;
pub mod statistics;
pub mod releases;
pub mod settings_values;
pub mod provider_usage;
pub mod runner_diagnostics;
pub mod process_logs;
pub mod chat_admin;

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

#[test]
fn recovery_release_accepts_existing_claims_and_roundtrips_errors() {
    let grant_id = RequestId::new();
    let legacy = serde_json::to_value(PublicationRecoveryClaim { grant_id }).unwrap();
    let release: PublicationRecoveryRelease = serde_json::from_value(legacy.clone()).unwrap();
    assert!(release.error.is_none());
    assert_eq!(serde_json::to_value(release).unwrap(), legacy);
    let release = PublicationRecoveryRelease { grant_id, error: Some("Git add timed out".into()) };
    let decoded: PublicationRecoveryRelease =
        serde_json::from_value(serde_json::to_value(release).unwrap()).unwrap();
    assert_eq!(decoded.error.as_deref(), Some("Git add timed out"));
}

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

pub const PROTOCOL_VERSION: u16 = 1;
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
pub struct Registration {
    /// Supports the explicit retry state on runner health issues.
    #[serde(default)]
    pub runner_health_retrying: bool,
    #[serde(default)]
    pub runner_health: bool,
    #[serde(default)]
    pub claude_catalog: bool,
    #[serde(default)]
    pub claude_usage: bool,
    /// Omit resource telemetry when speaking to an older, strict server.
    #[serde(default)]
    pub resource_telemetry: bool,
    pub registration_id: RegistrationId,
    pub boot_id: BootId,
    pub heartbeat_seconds: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunnerView {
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
        self.capabilities.iter().any(|capability| capability == NO_INTENTS_CAPABILITY)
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
    /// Set by the execution path, not inferred from error text. Missing on old runners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrying: Option<bool>,
}

impl RunnerIssue {
    /// Older runners reported the first delivery attempt as a command failure.
    pub fn is_result_delivery(&self) -> bool {
        self.operation.starts_with("Result delivery ")
            || self.operation.strip_prefix("Command ").is_some_and(|id|
                self.message.starts_with(&format!("Uploading snapshot bundle for command {id}: ")))
    }

    /// The producer owns retry policy. Keep legacy operation matching only for
    /// runners that predate explicit retry state; command lanes retain their
    /// journal and retry execution, polling and wait reports automatically.
    pub fn automatically_retried(&self) -> bool {
        self.retrying.unwrap_or_else(|| self.is_result_delivery()
            || self.operation.starts_with("Command ")
            || self.message.rsplit(": ").next() == Some("OpenCode read transport unavailable")
            || matches!(self.operation.as_str(), "Original input cleanup" | "Agent session deletion"
                | "Direct cleanup" | "Input file cleanup" | "Session archive import" | "Runner maintenance"))
    }

    pub fn valid(&self) -> bool {
        !self.operation.trim().is_empty() && self.operation.len() <= 160
            && !self.message.trim().is_empty() && self.message.len() <= 4096
    }
}

#[cfg(test)]
mod runner_health_tests {
    use super::*;

    #[test]
    fn runner_retries_include_legacy_delivery_but_not_unrelated_execution_failures() {
        for operation in ["Result delivery 123", "Command 123"] {
            let issue = RunnerIssue { retrying: None, operation: operation.into(),
                message: "Uploading snapshot bundle for command 123: Factory nicht erreichbar".into() };
            assert!(issue.is_result_delivery());
            assert!(issue.automatically_retried());
        }
        for operation in ["Original input cleanup", "Agent session deletion", "Direct cleanup",
            "Input file cleanup", "Session archive import", "Runner maintenance"] {
            assert!(RunnerIssue { retrying: None, operation: operation.into(), message: "HTTP 503".into() }.automatically_retried());
        }
        assert!(RunnerIssue { retrying: None, operation: "Command 123".into(),
            message: "Reading session: OpenCode read transport unavailable".into() }.automatically_retried());
        for (operation, message) in [
            ("Workspace storage", "Workspace storage full"),
            ("Snapshot upload", "HTTP 500: bundle rejected"),
        ] {
            let issue = RunnerIssue { retrying: None, operation: operation.into(), message: message.into() };
            assert!(!issue.is_result_delivery());
            assert!(!issue.automatically_retried());
        }
    }

    #[test]
    fn explicit_retry_state_overrides_legacy_names_and_error_messages() {
        for operation in ["New maintenance operation", "Command receive", "Command wait 123", "Command 123"] {
            for message in ["Factory nicht erreichbar", "Workspace storage full", "HTTP 503"] {
                let mut issue = RunnerIssue { operation: operation.into(), message: message.into(), retrying: Some(true) };
                assert!(issue.automatically_retried());
                let encoded = serde_json::to_value(&issue).unwrap();
                assert_eq!(serde_json::from_value::<RunnerIssue>(encoded).unwrap(), issue);
                issue.retrying = Some(false);
                assert!(!issue.automatically_retried());
            }
        }
        for operation in ["Command receive", "Command wait 123", "Command 123"] {
            let issue = RunnerIssue { operation: operation.into(),
                message: "Factory nicht erreichbar".into(), retrying: None };
            assert!(issue.automatically_retried());
        }
    }

    #[test]
    fn runner_health_reports_are_bounded_and_optional_for_old_servers() {
        let issue = RunnerIssue { retrying: None, operation: "Snapshot upload".into(), message: "HTTP 500".into() };
        assert!(issue.valid());
        assert!(!RunnerIssue { message: String::new(), ..issue.clone() }.valid());
        assert!(!RunnerIssue { message: "x".repeat(4097), ..issue }.valid());
        let heartbeat = Heartbeat {
            issues: None, claude_catalog: None, claude_usage: None, resources: None,
            registration_id: RegistrationId::new(), opencode: OpenCodeStatus::NotConfigured,
        };
        assert!(serde_json::to_value(&heartbeat).unwrap().get("issues").is_none());
        assert!(serde_json::to_value(&heartbeat).unwrap().get("claude_usage").is_none());
        let registration: Registration = serde_json::from_value(serde_json::json!({
            "registration_id": RegistrationId::new(), "boot_id": BootId::new(), "heartbeat_seconds": 10
        })).unwrap();
        assert!(!registration.runner_health);
        assert!(!registration.runner_health_retrying);
        assert!(!registration.claude_usage);
    }
}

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
mod resource_compatibility_tests {
    use super::*;

    #[test]
    fn old_servers_do_not_receive_new_heartbeat_fields() {
        let registration: Registration = serde_json::from_value(serde_json::json!({
            "registration_id": RegistrationId::new(), "boot_id": BootId::new(),
            "heartbeat_seconds": 10
        })).unwrap();
        assert!(!registration.resource_telemetry);
        let heartbeat: Heartbeat = serde_json::from_value(serde_json::json!({
            "registration_id": registration.registration_id,
            "opencode": {"status": "not_configured"}
        })).unwrap();
        assert!(heartbeat.resources.is_none());
        assert!(serde_json::to_value(heartbeat).unwrap().get("resources").is_none());
        let presence: DesktopPresence = serde_json::from_value(serde_json::json!({
            "runners": [], "instances": [], "clients": []
        })).unwrap();
        assert!(presence.server_resources.is_none());
        assert!(presence.project_sync.is_none());
        assert!(presence.runner_activity.is_none());
        assert!(presence.runner_work.is_none());
    }

    #[test]
    fn presence_preserves_global_project_sync_and_distinguishes_empty_from_missing() {
        let project = ProjectId::new();
        let mut presence = DesktopPresence {
            server_resources: None, runners: vec![], instances: vec![], clients: vec![],
            runner_activity: Some(Default::default()),
            runner_work: Some(Default::default()),
            project_sync: Some(Default::default()),
        };
        assert_eq!(serde_json::to_value(&presence).unwrap()["project_sync"], serde_json::json!({}));
        assert_eq!(serde_json::to_value(&presence).unwrap()["runner_activity"], serde_json::json!({}));
        presence.runner_activity.as_mut().unwrap().insert(RunnerId::new(), RunnerActivity {
            running: 2, waiting: 1, queued: 0,
        });
        presence.project_sync.as_mut().unwrap().insert(project, project_sync::HeaderProject {
            head: Some("a".repeat(40)), conflicted: false,
            integration: project_sync::IntegrationActivity { waiting: 1, working: true, blocked: false, ..Default::default() },
        });
        let decoded: DesktopPresence = serde_json::from_value(serde_json::to_value(&presence).unwrap()).unwrap();
        assert_eq!(decoded.project_sync, presence.project_sync);
        assert_eq!(decoded.runner_activity, presence.runner_activity);
    }
}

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
pub struct McpBlocker { pub id: String, pub optional: bool }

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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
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
    pub intent_integration_activity: std::collections::BTreeMap<TicketId, desktop_reads::IntegrationPreview>,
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

/// Explicitly retry the current failed execution without creating another intent.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryTask {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub previous_command: CommandId,
}

pub const INTENT_ACTION_CAPABILITY: &str = "intent-actions-v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentAction {
    Requeue,
    Implement,
    Validate,
    Merge,
    Accept,
}
impl IntentAction {
    /// State permission is shared by server and clients. Connection, revision,
    /// ownership and outstanding native work remain additional safety fences.
    pub fn permitted_by(self,state:TicketState)->bool {
        match self {
            Self::Requeue=>state.permits("enqueue") || state.permits("reopen") || state.permits("retry"),
            Self::Implement=>state.permits("implement") || state.permits("retry") || state.permits("reopen"),
            Self::Validate=>state.permits("validate"),
            Self::Merge=>state.permits("approve"),
            Self::Accept=>state.permits("accept"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunIntentAction {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub action: IntentAction,
}

pub const DELETE_FAILED_TASK_CAPABILITY: &str = "delete-failed-intent-v1";
pub const CANCEL_INTENT_CAPABILITY: &str = "cancel-intent-v1";
pub const DELETE_INACTIVE_TASK_CAPABILITY: &str = "delete-inactive-intent-v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteInactiveTask {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub execution_command: Option<CommandId>,
}

/// Operator attestation after reconciling an old result in Git.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReconcilePublication {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub command_id: CommandId,
    pub base_branch: String,
    pub integrated_snapshot: String,
    pub target_commit: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteFailedTask {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub failed_command: CommandId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommandExecutionContext {
    pub command: RunnerCommand,
    pub stream: Workstream,
    pub tickets: Vec<Ticket>,
    pub project_has_active_commands: bool,
    pub is_latest_stream_agent: bool,
    #[serde(default)]
    pub factory_managed: bool,
}

impl Snapshot {
    /// Use only the intent's own execution, not the latest run in a shared session.
    pub fn task_result_summary(&self, ticket: &Ticket) -> Option<&str> {
        let id = ticket.execution_command.filter(|_| !ticket.draft)?;
        let command = self.commands.iter().find(|command| command.id == id)?;
        if command.kind != CommandKind::RunAgent
            || command.state != CommandState::Succeeded
            || command.agent_spec.as_ref().is_some_and(|spec| spec.read_only)
        {
            return None;
        }
        let Some(CommandOutput::Agent { agent }) = &command.result else {
            return None;
        };
        let summary = agent.summary.trim();
        (agent.phase == AgentPhase::Succeeded && !summary.is_empty()).then_some(summary)
    }
}

/// A user-directed follow-up. All execution settings come from the target session.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptSession {
    pub request_id: RequestId,
    pub prompt: String,
    #[serde(default)]
    pub images: Vec<PromptImage>,
    #[serde(default)]
    pub files: Vec<PromptFile>,
}

pub const SESSION_PROMPT_QUEUE_CAPABILITY: &str = "session-prompt-queue-v1";
pub const SESSION_PROMPT_CONTINUATION_CAPABILITY: &str = "session-prompt-continuation-v1";
pub const SESSION_PROMPT_STEERING_CAPABILITY: &str = "session-prompt-steering-v3";
pub const SESSION_INTERRUPT_CAPABILITY: &str = "session-interrupt-v1";

/// Pin cancellation to an execution, never to whichever turn runs later.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterruptSession {
    pub request_id: RequestId,
    pub command_id: CommandId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionInterruptPoll {
    pub ownership_epoch: u64,
    pub settled: Option<RequestId>,
    /// Settlement only: false means this execution never acquired a native
    /// session. Later queued prompts must not depend on its missing journal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_session_present: Option<bool>,
}

pub fn session_interruptible(command: &RunnerCommand) -> bool {
    matches!(command.state, CommandState::Pending | CommandState::Accepted) && command.kind == CommandKind::RunAgent
        && command.agent_spec.as_ref().is_some_and(|s| factory_agent_name(&s.role).is_none())
}
pub const SESSION_PROMPT_DELIVERY_CAPABILITY: &str = "session-prompt-delivery-v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptDelivery {
    #[default]
    Queue,
    Steer,
    Interrupt,
    Cancel,
}

impl PromptDelivery {
    pub fn native(self) -> &'static str {
        if matches!(self, Self::Queue) { "queue" } else { "steer" }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PromptDeliveryState {
    pub sequence: u64,
    pub prompt: String,
    pub attachments: Vec<String>,
    pub command_id: CommandId,
    pub prompt_request_id: RequestId,
    pub operation_id: RequestId,
    pub requested: PromptDelivery,
    /// Native observation or transient dispatch: preparing, queue, steer,
    /// interrupting, delivered or cancelled. Interruption is never a queue mode.
    pub actual: String,
    pub pending: bool,
    pub interrupt_dispatched: bool,
    pub error: Option<String>,
}

impl PromptDeliveryState {
    /// Terminal delivery belongs to native history, not the provisional inbox.
    /// `pending` describes an action receipt and cannot undo native consumption.
    pub fn is_terminal(&self) -> bool {
        matches!(self.actual.as_str(), "delivered" | "cancelled")
    }

    pub fn can_change(&self) -> bool {
        (!self.pending && matches!(self.actual.as_str(),"queue"|"steer"))
            || (self.actual=="preparing" && self.operation_id==self.prompt_request_id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangePromptDelivery {
    pub request_id: RequestId,
    pub command_id: CommandId,
    pub prompt_request_id: RequestId,
    pub delivery: PromptDelivery,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PromptDeliveryPoll {
    pub ownership_epoch: u64,
    pub after: u64,
    #[serde(default)]
    pub observations: Vec<PromptDeliveryState>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueSessionPrompt {
    pub request_id: RequestId,
    pub prompt: String,
    #[serde(default)]
    pub images: Vec<PromptImage>,
    #[serde(default)]
    pub files: Vec<PromptFile>,
    #[serde(default)]
    pub allow_continuation: bool,
    #[serde(default)]
    pub delivery: PromptDelivery,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteerSessionPrompt {
    pub request_id: RequestId,
    pub command_id: CommandId,
    pub prompt_request_id: RequestId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionPromptSteeringPoll {
    pub ownership_epoch: u64,
    /// Only promote items already admitted to the native inbox.
    pub after: u64,
    pub settled: Option<RequestId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueuedPromptReceipt {
    pub request_id: RequestId,
    pub command_id: CommandId,
    pub root: CommandId,
    /// The prompt starts a continuation rather than entering the current turn's native inbox.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub continuation: bool,
}

pub fn queued_prompt_message_id(id: RequestId) -> String {
    format!("msg_factory_queue_{}", id.0.simple())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueuedSessionPrompt {
    pub sequence: u64,
    pub input: PromptSession,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionPromptQueuePoll {
    pub ownership_epoch: u64,
    pub after: u64,
    pub seal: bool,
}

pub const MANUAL_SESSION_CAPABILITY: &str = "manual-session-v1";
pub const SESSION_CHAT_CAPABILITY: &str = "session-chat-v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ManualPromptReceipt {
    #[serde(flatten)]
    pub command: RunnerCommand,
    /// Compatibility name: the turn is durably deferred until its predecessor
    /// settles and project capacity is available, not yet in the Runner outbox.
    #[serde(default)]
    pub waiting_for_previous: bool,
}
pub const DISCUSSION_CAPABILITY: &str = "intent-discussion-v1";
pub const DISCUSSION_PROMPT_CAPABILITY: &str = "intent-discussion-prompt-v1";
pub const IMPLEMENTATION_PROMPT_CAPABILITY: &str = "intent-implementation-prompt-v1";
pub const DISCUSSION_OPEN_NOTE: &str = "Diskussion offen";
pub const IMPLEMENT_DISCUSSION: &str = "Umsetzung aus Diskussion angefordert";
pub const DISCUSSION_CLOSED_NOTE: &str = "Diskussion abgeschlossen";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscussionAction { Close, Resume, Implement }
impl DiscussionAction {
    pub fn permitted_by(self,state:TicketState)->bool {
        match self {
            Self::Close=>state.permits("close"),
            Self::Implement=>state.permits("implement") && state.permits("close"),
            Self::Resume=>state==TicketState::DiscussionClosed && state.permits("reopen"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SetDiscussion {
    pub request_id: RequestId,
    pub action: DiscussionAction,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetSessionManual {
    pub request_id: RequestId,
    pub manual: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ObservedTokenTotals {
    #[serde(default)]
    pub by_intent: std::collections::BTreeMap<TicketId, u64>,
    pub by_session: std::collections::BTreeMap<CommandId, u64>,
    pub by_execution: std::collections::BTreeMap<CommandId, u64>,
}

impl ObservedTokenTotals {
    fn is_empty(&self) -> bool {
        self.by_intent.is_empty() && self.by_session.is_empty() && self.by_execution.is_empty()
    }
}

#[test]
fn token_totals_preserve_intent_only_payloads_and_accept_older_servers() {
    let ticket=TicketId::new();
    let mut totals=ObservedTokenTotals::default();
    assert!(totals.is_empty());
    totals.by_intent.insert(ticket,123);
    assert!(!totals.is_empty());
    let encoded=serde_json::to_string(&totals).unwrap();
    assert_eq!(serde_json::from_str::<ObservedTokenTotals>(&encoded).unwrap().by_intent[&ticket],123);
    assert!(serde_json::from_str::<ObservedTokenTotals>(r#"{"by_session":{},"by_execution":{}}"#)
        .unwrap().by_intent.is_empty());
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetControl {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub action: ControlAction,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryControl {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub previous_request: RequestId,
    pub expected_proof: ContainmentProof,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestTermination {
    pub request_id: RequestId,
    pub expected_stream_revision: Revision,
    pub runtime: RuntimeRef,
    pub previous_request: Option<RequestId>,
    pub reason: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffStream {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub checkpoint_command: CommandId,
    pub target_runner: RunnerId,
    pub reason: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestReview {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub checkpoint_command: CommandId,
    pub expected_target_commit: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestIntegration {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub review_command: CommandId,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetScheduler {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub enabled: bool,
    pub runner_ids: Vec<RunnerId>,
    pub max_parallel: u8,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetDependencies {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub depends_on: Vec<TicketId>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportTermination {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
    pub state: TerminationState,
    pub proof: Option<RemovalProof>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportControl {
    /// Runner observation after a successful session read and activity check.
    /// Only a closed owner's confirmed missing session can release a native stop;
    /// absence of this field never authorizes releasing a normal pause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_session_present: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<ContainmentProof>,
    pub control_request: RequestId,
    pub ownership_epoch: u64,
    pub state: PauseState,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionSnapshot {
    pub ownership_epoch: u64,
    pub questions: Vec<ExternalQuestion>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerQuestion {
    pub request_id: RequestId,
    /// Kept only to replay requests persisted by older clients.
    #[serde(default, rename = "expected_revision", skip_serializing_if = "Option::is_none")]
    pub legacy_revision: Option<Revision>,
    pub answer: serde_json::Value,
}

/// Retry an existing native form answer without supplying a new answer or grant.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryFormAnswer {
    pub request_id: RequestId,
    pub expected_revision: Revision,
}
pub const QUESTION_ANSWER_IMAGES_CAPABILITY: &str = "question-answer-images-v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerQuestionWithImages {
    pub request_id: RequestId,
    #[serde(default, rename = "expected_revision", skip_serializing_if = "Option::is_none")]
    pub legacy_revision: Option<Revision>,
    pub answer: serde_json::Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<PromptImage>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunnerQuestion {
    #[serde(flatten)]
    pub question: Question,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answer_images: Vec<PromptImage>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerDelivery {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
    pub answer_request: RequestId,
    pub state: QuestionState,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateStream {
    pub request_id: RequestId,
    pub project_id: ProjectId,
    pub goal: String,
    pub runner_id: RunnerId,
    pub ticket_ids: Vec<TicketId>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnqueueCommand {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub kind: CommandKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateProfile {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub profile: ExecutionProfile,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObserveAgent {
    pub ownership_epoch: u64,
    pub progress: AgentProgress,
}
/// Concrete operation attempted by the Runner, independent of the last native
/// execution phase. Never inferred from diagnostic prose by clients.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all="snake_case")]
pub enum AgentRecoveryAction {
    ReconnectOpenCode, RestoreSession, DeliverPrompt, DeliverFollowup,
    ModelMissing, ModelMismatch, WaitForSession, WaitForPromptReceipt, WaitForRuntime,
    StorageFull, PermissionDenied, InternalError, McpProblem, GitFailure,
    ExternalFileMissing, ModelUnavailable, ServiceUnavailable,
    WaitForWorktree, WaitForTurn, ControlFailure,
}

impl AgentRecoveryAction {
    pub fn wait_state(self, review: bool) -> Option<TicketState> {
        Some(match (self,review) {
            (Self::WaitForWorktree,false)=>TicketState::WaitingWorktree,
            (Self::WaitForWorktree,true)=>TicketState::ValidationWaitingWorktree,
            (Self::WaitForTurn,false)=>TicketState::ExecutionWaitingTurn,
            (Self::WaitForTurn,true)=>TicketState::ValidationWaitingTurn,
            _=>return None,
        })
    }
    /// An actual blocker, not a transient operation. Clients never parse prose.
    pub fn failure_state(self, review: bool) -> Option<TicketState> {
        use AgentRecoveryAction::*;
        Some(match (self, review) {
            (StorageFull, false) => TicketState::StorageFull,
            (StorageFull, true) => TicketState::ValidationStorageFull,
            (PermissionDenied, false) => TicketState::PermissionDenied,
            (PermissionDenied, true) => TicketState::ValidationPermissionDenied,
            (ModelMissing | ModelUnavailable, false) => TicketState::ExecutionModelMissing,
            (ModelMissing | ModelUnavailable, true) => TicketState::ValidationModelProblem,
            (McpProblem, false) => TicketState::ExecutionMcpProblem,
            (McpProblem, true) => TicketState::ValidationMcpProblem,
            (GitFailure, false) => TicketState::GitFailure,
            (GitFailure, true) => TicketState::ValidationGitFailure,
            (ExternalFileMissing, false) => TicketState::FileMissing,
            (ExternalFileMissing, true) => TicketState::ValidationFileMissing,
            (ServiceUnavailable, false) => TicketState::ServiceUnavailable,
            (ServiceUnavailable, true) => TicketState::ValidationServiceUnavailable,
            (InternalError | ModelMismatch | WaitForSession, false) => TicketState::InternalFailure,
            (InternalError | ModelMismatch | WaitForSession, true) => TicketState::ValidationBlocked,
            (ControlFailure,false)=>TicketState::ExecutionControlFailure,
            (ControlFailure,true)=>TicketState::ValidationControlFailure,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObserveAgentReport {
    pub ownership_epoch: u64,
    pub progress: AgentProgress,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub recovery: Option<AgentRecoveryAction>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckCommand {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandResult {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
    pub result: CommandOutput,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateProject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<ProjectLogo>,
    /// Retired compatibility input; ignored. Choose a Runner per Intent or chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner_mapping: Option<ProjectRunnerMapping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub request_id: RequestId,
    pub name: String,
    pub repository: String,
    pub base_branch: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupProject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub request_id: RequestId,
    pub project_id: Option<ProjectId>,
    pub expected_revision: Revision,
    pub name: String,
    pub repository: String,
    pub base_branch: String,
    pub profile: ExecutionProfile,
    pub setup: ProjectSetup,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectSetupResult {
    pub project: Project,
    pub stream: Workstream,
    pub command: RunnerCommand,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateProject {
    /// Omitted: keep existing logo. Present with image=null: remove it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<ProjectLogoUpdate>,
    /// Retired compatibility input; ignored. Cannot restrict project placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner_mapping: Option<ProjectRunnerMapping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub name: Option<String>,
    pub repository: Option<String>,
    pub base_branch: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetProjectMirror {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub runner_id: RunnerId,
    /// Empty removes this runner's mirror.
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectLogoUpdate {
    pub image: Option<ProjectLogo>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportExcerpt {
    pub ownership_epoch: u64,
    pub excerpt: SessionExcerpt,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateTicket {
    pub request_id: RequestId,
    pub project_id: ProjectId,
    pub title: String,
    pub description: String,
    pub acceptance_criteria: String,
    pub priority: u8,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveTask {
    #[serde(default)]
    pub requested_session: Option<CommandId>,
    pub request_id: RequestId,
    pub id: Option<TicketId>,
    pub expected_revision: Revision,
    pub project_id: ProjectId,
    pub prompt: String,
    pub images: Vec<PromptImage>,
}

/// New endpoint: old SaveTask continues to release immediately for compatibility.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmitTask {
    /// Omit to keep the current assignment; an explicit null runner selects Auto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner_selection: Option<IntentRunnerSelection>,
    /// Omit to keep the saved setting, or enable access for a new Intent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_project_knowledge: Option<bool>,
    /// Omit to keep the current interview preference (off for new Intents).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grill_me: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_token: Option<RequestId>,
    pub task: SaveTask,
    pub draft: bool,
    #[serde(default)]
    pub files: Vec<PromptFile>,
}

pub const INTENT_RUNNER_CAPABILITY: &str = "intent-runner-selection-v1";
pub const INTENT_GRILL_ME_CAPABILITY: &str = "intent-grill-me-v1";

pub mod project_knowledge;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentRunnerSelection {
    pub runner_id: Option<RunnerId>,
}
pub mod models;
pub mod input_purges;
pub mod mcp;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeginTaskEdit {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_queued: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_token: Option<RequestId>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskEdit {
    pub ticket: Ticket,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_project_knowledge: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grill_me: bool,
    pub edit_token: RequestId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_mcps: Vec<String>,
}
/// Saved Intent options, read without entering edit mode or taking an edit lock.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntentSettings {
    pub revision: Revision,
    pub include_project_knowledge: bool,
    pub grill_me: bool,
    pub local_mcps: Vec<String>,
    pub models: Option<models::TaskModels>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PauseProject {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub paused: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteProject {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub confirm_name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportHostedReview {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
    pub result: HostedReview,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetTokenBudget {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub limits: TokenLimits,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetSessionLimit {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub max_sessions: u8,
}

/// Partial update; omitted fields retain their value. Empty strings clear text fields.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateTicket {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub title: Option<String>,
    pub description: Option<String>,
    pub acceptance_criteria: Option<String>,
    pub priority: Option<u8>,
    /// Explicit public lifecycle request, not authority to assign an internal
    /// workflow state. Server-side transition/receipt checks remain mandatory.
    pub status: Option<TicketState>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FactoryEvent {
    pub sequence: u64,
    pub kind: String,
    pub aggregate_id: String,
    pub created_unix_ms: u64,
    pub payload: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventPage {
    pub events: Vec<FactoryEvent>,
    /// Last delivered sequence, or the supplied cursor if no events were available.
    pub next_cursor: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Unauthorized,
    ProtocolMismatch,
    InvalidRequest,
    RunnerConflict,
    RegistrationExpired,
    NotFound,
    RevisionConflict,
    RequestConflict,
    Internal,
    WorkConflict,
    WorkBusy,
    WorkOwnershipChanged,
    WorkTransitionRejected,
    SessionPurging,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    pub request_id: RequestId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_revision: Option<Revision>,
}

#[cfg(feature = "client")]
pub mod client;
pub mod project_sync;
pub mod worktree_cleanup;
pub mod file_preview;
#[cfg(test)]
mod intent_state_contract_tests;
pub mod project_checks;
pub mod project_agents;
pub mod intent_history;
