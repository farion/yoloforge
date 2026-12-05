use factory_core::{CommandId, ProjectId, RegistrationId, RequestId, RunnerId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const REPAIR_CAPABILITY: &str = "project-sync-repair-v1";
pub const INTEGRATION_CAPABILITY: &str = "project-integration-v1";
pub const CHECKOUT_VERIFICATION_CAPABILITY: &str = "personal-checkout-verification-v1";
pub const TARGETS_CAPABILITY: &str = "project-sync-targets-v1";
pub const FACTORY_MERGER_CAPABILITY: &str = "factory-owned-merger-v1";
pub const MERGER_WORKER_CAPABILITY: &str = "factory-merger-worker-v1";
pub const TARGET_PAGE_SIZE: usize = 16;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationActivity {
    pub waiting: u64,
    pub working: bool,
    pub blocked: bool,
}
impl IntegrationActivity {
    pub fn is_empty(&self) -> bool {self.waiting==0 && !self.working && !self.blocked}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetPhase { Waiting, Syncing, Current, LocalChanges, Unavailable }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalTarget {
    pub desktop: RequestId,
    pub name: String,
    pub path: String,
    pub commit: Option<String>,
    pub phase: TargetPhase,
    pub seen_ms: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct TargetQuery { pub after: Option<String> }

#[derive(Debug, Serialize, Deserialize)]
pub struct TargetPage {
    pub entries: Vec<LocalTarget>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TargetReport {
    pub name: String,
    pub path: String,
    pub commit: Option<String>,
    pub phase: TargetPhase,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CheckoutState {
    pub head: Option<String>,
    pub branch: String,
    pub conflicted: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MergerView {
    pub root: Option<CommandId>,
    pub preparing: bool,
    pub blocker: Option<String>,
    #[serde(default)]
    pub prompts: Vec<MergerPromptAssignment>,
    #[serde(default)]
    pub git_operations: Vec<MergerGitOperation>,
    #[serde(default)]
    pub git_next_before: Option<u64>,
    #[serde(default)]
    pub git_before: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MergerQuery {
    #[serde(default)]
    pub requests: Vec<RequestId>,
    #[serde(default)]
    pub git_before: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergerGitOperation {
    pub sequence: u64,
    pub integration: Option<u64>,
    pub started_ms: u64,
    pub finished_ms: u64,
    pub directory: String,
    pub arguments: Vec<String>,
    pub exit_code: Option<i32>,
    pub spawn_failed: bool,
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
#[derive(Debug,Serialize,Deserialize)]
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
        { Self::Container } else { Self::Host }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunnerStorage {
    pub workspace_root: String,
    pub filesystem: FilesystemScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationStatus { Queued, Conflict, Proposed, Integrated }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Integration {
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
    #[serde(default)]
    pub blocker: Option<String>,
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
pub struct IntentSubmission { pub oid: String, pub command: CommandId, pub epoch: u64, pub base: Option<String> }

#[derive(Debug, Serialize, Deserialize)]
pub struct ApproveResolution { pub base: String, pub resolution: String }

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
    /// Bounded live metadata, computed from typed integration rows, never stored
    /// as a duplicate state or reconstructed from execution bodies.
    #[serde(default,skip_serializing_if="IntegrationActivity::is_empty")]
    pub integration: IntegrationActivity,
    #[serde(default,skip_serializing_if="IntegrationActivity::is_empty")]
    pub local_targets: IntegrationActivity,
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
mod tests {
    use super::*;

    #[test]
    fn maximum_target_page_stays_below_uncompressed_desktop_limit() {
        let page=TargetPage {entries:(0..TARGET_PAGE_SIZE).map(|_|LocalTarget {
            desktop:RequestId::new(),name:"\\".repeat(240),path:"\\".repeat(4096),
            commit:Some("a".repeat(64)),phase:TargetPhase::LocalChanges,seen_ms:u64::MAX,
        }).collect(),next:Some(RequestId::new().to_string())};
        assert!(serde_json::to_vec(&page).unwrap().len()<crate::desktop_reads::RESPONSE_LIMIT);
    }

    #[test]
    fn sync_activity_is_optional_bounded_metadata_not_a_history() {
        let empty=serde_json::to_value(State::default()).unwrap();
        assert!(empty.get("integration").is_none());
        assert!(empty.get("local_targets").is_none());
        let state=State {integration:IntegrationActivity {waiting:100_000,working:true,blocked:true},..Default::default()};
        let bytes=serde_json::to_vec(&state).unwrap();
        assert!(bytes.len()<1000);
        assert_eq!(serde_json::from_slice::<State>(&bytes).unwrap(),state);
        let legacy:PersonalSubmission=serde_json::from_value(serde_json::json!({"oid":"a".repeat(40),"runner":RunnerId::new()})).unwrap();
        assert!(legacy.runner.is_some() && legacy.desktop.is_none());
    }

    #[test]
    fn existing_sync_payloads_remain_readable_without_error_fields() {
        let state: State = serde_json::from_value(serde_json::json!({
            "head": null, "conflict": [], "revision": 0, "bootstrap_ms": 0,
            "observed": {}, "replace": {},
        })).unwrap();
        assert!(state.blocked.is_empty());
        let input: Input = serde_json::from_value(serde_json::json!({
            "registration": RegistrationId::new(), "source": "cache", "oid": "a".repeat(40),
        })).unwrap();
        assert!(input.error.is_none());
        assert!(serde_json::to_value(state).unwrap().get("blocked").is_none());
        assert!(serde_json::to_value(input).unwrap().get("error").is_none());
    }

    #[test]
    fn checkout_blockers_round_trip_with_the_project_revision() {
        let state = State {
            head: Some("a".repeat(40)), revision: 12,
            blocked: [("runner".into(), "Commit local changes; retry is automatic".into())].into(),
            ..Default::default()
        };
        assert_eq!(serde_json::from_value::<State>(serde_json::to_value(&state).unwrap()).unwrap(), state);
    }
}
