use factory_core::{CommandId, ProjectId, RegistrationId, RequestId, RunnerId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const REPAIR_CAPABILITY: &str = "project-sync-repair-v1";
pub const INTEGRATION_CAPABILITY: &str = "project-integration-v1";
pub const CHECKOUT_VERIFICATION_CAPABILITY: &str = "personal-checkout-verification-v1";
pub const TARGETS_CAPABILITY: &str = "project-sync-targets-v1";
pub const REMOVE_TARGET_CAPABILITY: &str = "project-sync-remove-target-v1";
pub const FACTORY_MERGER_CAPABILITY: &str = "factory-owned-merger-v1";
pub const MERGER_TIMELINE_CAPABILITY: &str = "merger-timeline-v1";
pub const MAIN_DELIVERY_CAPABILITY: &str = "verified-target-main-v1";
pub type Tags = BTreeMap<String, String>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TagState {
    pub head: String,
    /// Full tag object IDs, not peeled commit IDs.
    pub tags: Tags,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TagDownload {
    pub tags: Tags,
    pub from: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MainTarget {
    pub runner: RunnerId,
    pub path: String,
    pub branch: String,
    pub revision: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SetMainTarget {
    pub request_id: RequestId,
    pub expected_revision: u64,
    pub runner: RunnerId,
    pub path: String,
}

/// One durable, identity-fenced publication job, not a Runner cache sync.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MainDelivery {
    pub request: RequestId,
    #[serde(default)]
    pub lease: Option<RequestId>,
    pub project: ProjectId,
    pub integration: u64,
    pub target: MainTarget,
    pub required: String,
    pub factory_head: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MainDeliveryWait {
    CheckoutBusy,
    FactoryReconciliation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MainDeliveryReceipt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<MainDeliveryWait>,
    #[serde(default)]
    pub lease: Option<RequestId>,
    pub target_revision: u64,
    pub path: String,
    pub branch: String,
    pub required: String,
    pub factory_head: String,
    pub head: Option<String>,
    pub clean: bool,
    pub checked_out: bool,
    pub error: Option<String>,
}

impl MainDelivery {
    pub fn accepts(&self, runner: RunnerId, receipt: &MainDeliveryReceipt) -> bool {
        self.lease.is_some()
            && self.lease == receipt.lease
            && runner == self.target.runner
            && receipt.target_revision == self.target.revision
            && receipt.path == self.target.path
            && receipt.branch == self.target.branch
            && receipt.required == self.required
            && receipt.factory_head == self.factory_head
            && receipt.head.as_deref() == Some(self.factory_head.as_str())
            && receipt.clean
            && receipt.checked_out
            && receipt.error.is_none()
            && receipt.wait.is_none()
    }
}

#[cfg(test)]
#[path = "../tests/unit/project_sync/main_delivery_tests.rs"]
mod main_delivery_tests;
pub const MERGER_WORKER_CAPABILITY: &str = "factory-merger-worker-v1";
pub const STATUS_CAPABILITY: &str = "project-sync-status-v1";
pub const RUNNER_CHECKOUT_CAPABILITY: &str = "runner-checkout-sync-v1";
pub const CHECKOUT_REPAIR_CAPABILITY: &str = "runner-checkout-repair-v1";
pub const CHECKOUT_REPAIR_WORKSPACE: &str = "runner-checkout-repair";

pub fn is_checkout_repair(command: &factory_core::RunnerCommand) -> bool {
    command
        .agent_spec
        .as_ref()
        .is_some_and(|spec| spec.role == factory_core::MERGER_ROLE)
        && command
            .workspace_spec
            .as_ref()
            .is_some_and(|spec| spec.branch == CHECKOUT_REPAIR_WORKSPACE)
}

#[derive(Clone, Copy)]
pub enum QuietOwner {
    Desktop(RequestId),
    UnidentifiedDesktop,
    Runner(RunnerId, RegistrationId),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunnerCheckout {
    pub project: ProjectId,
    pub runner: RunnerId,
    #[serde(flatten)]
    pub report: TargetReport,
    pub seen_ms: u64,
    pub request: Option<RequestId>,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repair_command: Option<CommandId>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RunnerCheckoutReport {
    #[serde(flatten)]
    pub report: TargetReport,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub repair_required: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CheckoutRequest {
    pub request_id: RequestId,
}

/// A project-scoped read, independent of the current list or session view.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StatusView {
    /// The same complete checkout projection used by navigation and the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<TargetPage>,
    #[serde(default)]
    pub runner_checkouts: Vec<RunnerCheckout>,
    pub boot_id: factory_core::BootId,
    pub state: Option<State>,
    pub runners: Vec<crate::RunnerView>,
    /// Derived from current Merger blockers, not from historical failures.
    #[serde(default)]
    pub requires_input: bool,
    /// Current, evidenced delays of sync submissions, grouped by source.
    /// Human-readable causes, not status codes. Intent validation alone is not
    /// a synchronization delay; command identifies the actual causing job.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delays: Vec<SyncDelay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<CommitComparison>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDelay {
    pub source: String,
    pub integration: u64,
    pub command: Option<CommandId>,
    pub blocker: String,
    /// Persisted processing deadline, never a client-side estimate.
    pub retry_at_ms: Option<u64>,
}

/// Distances are valid only for this exact Factory head and reported copy OID.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CommitComparison {
    pub head: String,
    pub distances: BTreeMap<String, CommitDistance>,
    #[serde(default)]
    pub observations: BTreeMap<String, ObservationStatus>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub errors: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationStatus {
    #[default]
    Pending,
    Running,
    Ready,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitDistance {
    pub ahead: u64,
    pub behind: u64,
}
pub const TARGET_PAGE_SIZE: usize = 16;
/// Legacy fallback for peers without transport-presence metadata.
pub const LOCAL_TARGET_FRESHNESS_MS: u64 = 30_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationActivity {
    pub waiting: u64,
    pub working: bool,
    pub blocked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<IntegrationCheck>,
}

/// Bounded progress metadata. The complete validation log remains in its run history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationCheck {
    pub integration: u64,
    pub state: String,
    pub exit_code: Option<i32>,
    pub repair_command: Option<CommandId>,
    pub repair_role: Option<String>,
    pub repair_state: Option<String>,
}

impl IntegrationActivity {
    pub fn is_empty(&self) -> bool {
        self.waiting == 0 && !self.working && !self.blocked && self.check.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeaderProject {
    pub head: Option<String>,
    pub conflicted: bool,
    pub integration: IntegrationActivity,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
/// Activity of checkouts whose owning desktop transport or Runner is connected.
pub struct LocalTargetActivity {
    pub waiting: u64,
    pub working: bool,
    pub blocked: bool,
    /// Local work awaiting submission is not a checkout failure.
    #[serde(default)]
    pub local_changes: bool,
}
impl LocalTargetActivity {
    fn is_empty(&self) -> bool {
        self.waiting == 0 && !self.working && !self.blocked && !self.local_changes
    }
}

pub type TargetPhase = factory_core::CheckoutPhase;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalTarget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Transport presence, independent of the last Git report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connected: Option<bool>,
    /// Desktop-owned quiet-period deadline; clients count down without reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_submit_at_ms: Option<u64>,
    pub desktop: RequestId,
    pub name: String,
    pub path: String,
    pub commit: Option<String>,
    pub phase: TargetPhase,
    pub seen_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operating_system: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct TargetQuery {
    pub after: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TargetPage {
    pub entries: Vec<LocalTarget>,
    pub next: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<CommitComparison>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TargetReport {
    /// Present only while local contents are waiting for automatic submission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_submit_at_ms: Option<u64>,
    pub name: String,
    pub path: String,
    pub commit: Option<String>,
    pub phase: TargetPhase,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LocalTargetReport {
    #[serde(flatten)]
    pub report: TargetReport,
    #[serde(default)]
    pub error: Option<String>,
}

impl From<TargetReport> for LocalTargetReport {
    fn from(report: TargetReport) -> Self {
        Self {
            report,
            error: None,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CheckoutState {
    pub head: Option<String>,
    pub branch: String,
    pub conflicted: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CheckoutView {
    #[serde(flatten)]
    pub state: CheckoutState,
    /// Registered paths are hints, not authority to integrate their local work.
    #[serde(default)]
    pub local_sources: Vec<String>,
    #[serde(default)]
    pub deliver_chat: bool,
}

impl From<CheckoutState> for CheckoutView {
    fn from(state: CheckoutState) -> Self {
        Self {
            state,
            local_sources: Vec::new(),
            deliver_chat: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MergerView {
    #[serde(default)]
    pub tasks_before: Option<u64>,
    #[serde(default)]
    pub tasks_next_before: Option<u64>,
    /// Invalidates cached project timeline pages after a confirmed clear request.
    #[serde(default)]
    pub cleared_through_ms: Option<u64>,
    /// Read model only: ownership comes from integrations and their agent jobs.
    #[serde(default)]
    pub tasks: Vec<MergerTask>,
    #[serde(default)]
    pub handoffs: Vec<crate::project_checks::Handoff>,
    #[serde(default)]
    pub validations: Vec<crate::project_checks::Run>,
    pub root: Option<CommandId>,
    pub preparing: bool,
    pub blocker: Option<String>,
    #[serde(default)]
    pub prompts: Vec<MergerPromptAssignment>,
    #[serde(default)]
    pub git_operations: Vec<MergerGitOperation>,
    /// A separately paginated job journal, loaded when its parent is expanded.
    #[serde(default)]
    pub git_integration: Option<u64>,
    #[serde(default)]
    pub git_next_before: Option<u64>,
    #[serde(default)]
    pub git_before: Option<u64>,
    #[serde(default)]
    pub integration_events: Vec<MergerIntegrationEvent>,
    #[serde(default)]
    pub integration_progress: Option<MergerIntegrationProgress>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergerTask {
    pub integration: u64,
    pub source: String,
    pub title: Option<String>,
    #[serde(default)]
    pub intent_key: Option<String>,
    #[serde(default)]
    pub source_name: Option<String>,
    pub commands: Vec<CommandId>,
    pub progress: MergerIntegrationProgress,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MergerQuery {
    #[serde(default)]
    pub tasks_before: Option<u64>,
    #[serde(default)]
    pub requests: Vec<RequestId>,
    #[serde(default)]
    pub git_before: Option<u64>,
    #[serde(default)]
    pub timeline: bool,
    #[serde(default)]
    pub git_integration: Option<u64>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergerIntegrationStep {
    Handoff,
    FactoryMerged,
    Conflict,
    TargetConfirmed,
    TargetBlocked,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergerIntegrationEvent {
    pub sequence: u64,
    pub integration: u64,
    pub at_ms: u64,
    pub step: MergerIntegrationStep,
    pub commit: String,
    pub branch: Option<String>,
    pub directory: Option<String>,
    pub blocker: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergerIntegrationProgress {
    pub integration: u64,
    pub status: IntegrationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_state: Option<String>,
    pub branch: Option<String>,
    pub target_confirmed: bool,
    pub working: bool,
    pub blocker: Option<String>,
    pub delivery_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergerGitOperation {
    pub sequence: u64,
    #[serde(default)]
    pub batch: Option<u64>,
    /// Aggregate of the complete capture, including subprocesses on older pages.
    #[serde(default)]
    pub batch_failed: bool,
    pub integration: Option<u64>,
    pub started_ms: u64,
    pub finished_ms: u64,
    pub directory: String,
    pub arguments: Vec<String>,
    pub exit_code: Option<i32>,
    pub spawn_failed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergerGitLog {
    pub operation: MergerGitOperation,
    pub stdout: Option<String>,
    pub stderr: Option<String>,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergerPromptAssignment {
    pub request: RequestId,
    pub command: Option<CommandId>,
    pub root: Option<CommandId>,
    pub finished: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MergerPrompt {
    pub request_id: RequestId,
    pub prompt: String,
}

/// Operator attestation after stopping the retired worker: native session,
/// inbox and history are empty and the checkout is clean at its prepared base.
/// Any work or uncertain admission blocks this narrow migration path.
#[derive(Debug, Serialize, Deserialize)]
pub struct AdoptEmptyMerger {
    pub request_id: RequestId,
    pub command: CommandId,
    pub directory: String,
    pub head: String,
    pub session: String,
    pub observed_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckoutVerification {
    pub request: RequestId,
    pub path: String,
    pub base: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CheckoutVerificationResult {
    pub request: RequestId,
    pub verified: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilesystemScope {
    #[default]
    Unknown,
    Host,
    Container,
}

impl FilesystemScope {
    pub fn current() -> Self {
        if std::env::var_os("FACTORY_FILESYSTEM_SCOPE").is_some_and(|scope| scope == "container")
            || std::path::Path::new("/.dockerenv").exists()
            || std::path::Path::new("/run/.containerenv").exists()
        {
            Self::Container
        } else {
            Self::Host
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunnerStorage {
    pub workspace_root: String,
    pub filesystem: FilesystemScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationStatus {
    Queued,
    Conflict,
    Proposed,
    Integrated,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Integration {
    #[serde(default)]
    pub target_confirmed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_reason: Option<String>,
    pub sequence: u64,
    pub source: String,
    pub command: Option<CommandId>,
    pub oid: String,
    pub status: IntegrationStatus,
    pub base: Option<String>,
    pub resolution: Option<String>,
    pub result: Option<String>,
    #[serde(default)]
    pub merger_retry_available: bool,
    #[serde(default)]
    pub working: bool,
    /// Cause attached to this submission's current commands (not a general
    /// project Merger job). Cleared once the submission is integrated.
    #[serde(default)]
    pub blocker: Option<String>,
}
impl Integration {
    /// Intent completion belongs to the Factory repository. Personal checkout
    /// state is a separate, optional synchronization concern.
    pub fn factory_integrated(&self) -> bool {
        self.status == IntegrationStatus::Integrated
            && self
                .result
                .as_deref()
                .is_some_and(factory_core::valid_git_oid)
    }

    pub fn target_main_confirmed(&self) -> bool {
        self.status == IntegrationStatus::Integrated && self.target_confirmed
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct IntegrationQuery {
    pub before: Option<u64>,
    #[serde(default)]
    pub pending_only: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct IntegrationPage {
    pub entries: Vec<Integration>,
    pub next_before: Option<u64>,
    #[serde(default)]
    pub factory_git_path: Option<String>,
    #[serde(default)]
    pub factory_filesystem: FilesystemScope,
    #[serde(default)]
    pub runner_storage: BTreeMap<RunnerId, RunnerStorage>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PersonalSubmission {
    pub oid: String,
    /// Legacy runner-owned checkouts remain readable during the cutover.
    #[serde(default)]
    pub runner: Option<RunnerId>,
    #[serde(default)]
    pub desktop: Option<RequestId>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct IntentSubmission {
    pub oid: String,
    pub command: CommandId,
    pub epoch: u64,
    pub base: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ApproveResolution {
    pub base: String,
    pub resolution: String,
}

/// Per-project evidence. An observed cache tip alone is not a checkout receipt.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectStatus {
    pub applied: Option<String>,
    pub confirmed: bool,
    pub syncing: bool,
    pub repair_pending: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Repair {
    pub request_id: RequestId,
    pub revision: u64,
    pub runners: Vec<RunnerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RepairReceipt {
    pub request_id: RequestId,
    pub oid: String,
}

/// Checkout confirmation against the current shared Git bases, not commit or intent counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerStatus {
    pub projects: usize,
    pub behind: usize,
    pub blocked: usize,
    pub syncing: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Activity {
    pub attempt: factory_core::RequestId,
    pub oid: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct State {
    pub head: Option<String>,
    pub conflict: Vec<String>,
    pub revision: u64,
    pub bootstrap_ms: u64,
    pub observed: BTreeMap<String, String>,
    pub replace: BTreeMap<String, String>,
    /// Runner checkout failures, retained until that runner verifies recovery.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blocked: BTreeMap<String, String>,
    /// Explicit operator authorization, durable until the exact job is acknowledged.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub repairs: BTreeMap<String, RequestId>,
    /// Sync submissions only. Intent validation/repair and general Integrator
    /// jobs do not imply sync work or a sync blocker. Computed from typed rows,
    /// never stored as duplicate state or reconstructed from execution bodies.
    #[serde(default, skip_serializing_if = "IntegrationActivity::is_empty")]
    pub integration: IntegrationActivity,
    /// General Integrator jobs/prompts, independent of Git candidate adoption.
    /// Read-time metadata only; never used to determine project synchronization.
    #[serde(default, skip_serializing_if = "IntegrationActivity::is_empty")]
    pub integrator: IntegrationActivity,
    #[serde(default, skip_serializing_if = "LocalTargetActivity::is_empty")]
    pub local_targets: LocalTargetActivity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub branch: String,
    pub local: Vec<String>,
    pub legacy: Option<String>,
    pub external: Option<String>,
    pub initialize: bool,
    /// Only bootstrap sources can be offered automatically. After bootstrap
    /// a published commit must enter through an explicit integration request.
    #[serde(default)]
    pub authoritative: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub personal: Vec<String>,
    pub state: State,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Input {
    pub registration: RegistrationId,
    pub source: String,
    pub oid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Download {
    pub oid: String,
    pub from: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Resolve {
    pub revision: u64,
    /// None requests a merge. A commit must be one of the conflicting tips.
    pub commit: Option<String>,
}

#[cfg(test)]
#[path = "../tests/unit/project_sync/tests.rs"]
mod tests;
