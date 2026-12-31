//! Persist intent before external writes. Reconcile delivery with immutable native IDs.
use crate::{
    journal::{Journal, Record},
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::client::FactoryClient;
use factory_protocol::directs::allows_failed_predecessor;
use factory_protocol::{
    queued_prompt_message_id, ObserveAgent, PromptDelivery, PromptDeliveryPoll,
    PromptDeliveryState, QueuedSessionPrompt, SessionPromptQueuePoll, SessionPromptSteeringPoll,
};
use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "../tests/unit/agent/session_interrupt_tests.rs"]
mod session_interrupt_tests;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Execution {
    /// Ephemeral operation telemetry. Durable execution identity remains in
    /// the journal; the Factory stores the most recent reported operation.
    #[serde(skip)]
    pub(crate) recovery: Option<factory_protocol::AgentRecoveryAction>,
    #[serde(default)]
    pub(crate) model: Option<(String, String)>,
    #[serde(default)]
    pub(crate) runtime: Option<crate::containment::Identity>,
    pub(crate) workspace: Workspace,
    pub(crate) endpoint: String,
    pub(crate) session_attempted: bool,
    pub(crate) prompt_attempted: bool,
    #[serde(default)]
    pub(crate) interrupt_attempted: bool,
    #[serde(default)]
    pub(crate) previous_assistant: Option<String>,
    // Durable registration backoff only, not MCP transport-readiness polling.
    #[serde(default)]
    pub(crate) mcp_retry_after_ms: u64,
    // Last Runner registration for which remote leases were requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) remote_mcp_registration: Option<RegistrationId>,
    #[serde(default)]
    pub(crate) idle_without_result_since_ms: Option<u64>,
    /// Historical observation evidence, preserving presence and exact digest case.
    #[serde(
        default,
        rename = "idle_result_fingerprint",
        skip_serializing_if = "LegacyIdleResultFingerprint::is_absent"
    )]
    pub(crate) legacy_idle_result_fingerprint: LegacyIdleResultFingerprint,
    #[serde(default)]
    pub(crate) queued_prompt: Option<(u64, RequestId)>,
    #[serde(default)]
    pub(crate) queued_input_prompt: Option<(RequestId, String)>,
    /// Exact enriched text is durable before sending; old executions retain legacy receipts.
    #[serde(default)]
    pub(crate) input_prompt: Option<String>,
    #[serde(default)]
    pub(crate) input_batches: std::collections::BTreeMap<String, Vec<PromptFile>>,
    #[serde(default)]
    pub(crate) inputs_cleaned: bool,
    #[serde(default)]
    pub(crate) input_cleanup_after_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum LegacyIdleResultFingerprint {
    #[default]
    Absent,
    Null,
    Digest(String),
}
impl LegacyIdleResultFingerprint {
    pub(crate) fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }
    pub(crate) fn digest(&self) -> Option<&str> {
        match self {
            Self::Digest(value) => Some(value),
            _ => None,
        }
    }
}
impl Serialize for LegacyIdleResultFingerprint {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Digest(value) => s.serialize_str(value),
            _ => s.serialize_unit(),
        }
    }
}
impl<'de> Deserialize<'de> for LegacyIdleResultFingerprint {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct FingerprintVisitor;
        impl<'de> serde::de::Visitor<'de> for FingerprintVisitor {
            type Value = LegacyIdleResultFingerprint;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("agent.idle_result_fingerprint null or exactly 64 ASCII hex characters; add a lossless typed adapter before retrying other shapes")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(LegacyIdleResultFingerprint::Null)
            }
            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                if value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
                    Ok(LegacyIdleResultFingerprint::Digest(value.into()))
                } else {
                    Err(E::custom("agent.idle_result_fingerprint requires exactly 64 ASCII hex characters; add a lossless typed adapter before retrying"))
                }
            }
        }
        d.deserialize_any(FingerprintVisitor)
    }
}

impl Execution {
    pub(crate) fn matches_session_directory(
        &self,
        command: &RunnerCommand,
        session: &serde_json::Value,
    ) -> bool {
        let Some(directory) = session["location"]["directory"].as_str() else {
            return false;
        };
        if directory == self.workspace.path {
            return true;
        }
        command
            .agent_spec
            .as_ref()
            .is_some_and(|spec| factory_protocol::directs::is_manual_role(&spec.role))
            && same_checkout_path(directory, &self.workspace.path)
    }
}

fn same_checkout_path(a: &str, b: &str) -> bool {
    use std::path::Path;
    let (a, b) = (Path::new(a), Path::new(b));
    a.is_absolute()
        && b.is_absolute()
        && a.canonicalize()
            .ok()
            .zip(b.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/agent/support/release_session_directory_accepts_equivalent_absolute_paths_only.rs"
));

// Queue admission is not execution. OpenCode can stop with queued input still
// in its durable inbox (including across either process restarting). Only wake
// an idle session, and only its oldest Factory user item; never interrupt a turn.

pub(crate) const INACTIVE_RESULT_GRACE_MS: u64 = 10_000;

// Only isolated, tool-denied automatic evaluations may be repeated.
// Never apply this to workers, discussions, or continuation sessions.
pub(crate) fn restartable_controller(spec: &AgentSpec) -> bool {
    matches!(
        spec.role.as_str(),
        "reviewer"
            | "orchestrator"
            | "orchestrator-question"
            | "supervisor"
            | "memorizer"
            | "orchestrator-memory"
    ) && spec.read_only
        && !spec.discussion
        && spec.continuation.is_none()
        && !spec.manual_turn
}

fn restore_controller_workspace(
    command: &RunnerCommand,
    execution_exists: bool,
    has_plan: bool,
) -> bool {
    command.kind == CommandKind::RunAgent
        && !execution_exists
        && !has_plan
        && command
            .agent_spec
            .as_ref()
            .is_some_and(restartable_controller)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/missing_controller_workspace_is_restored_only_before_a_fresh_automatic_turn.rs"));

fn pristine_worker(spec: &AgentSpec, execution: &Execution, session: &serde_json::Value) -> bool {
    matches!(spec.role.as_str(), "" | "implementer")
        && !spec.read_only
        && !spec.discussion
        && !spec.manual_turn
        && spec.continuation.is_none()
        && execution.previous_assistant.is_none()
        && execution.queued_prompt.is_none()
        && execution.queued_input_prompt.is_none()
        && !execution.interrupt_attempted
        && !execution.inputs_cleaned
        && execution.legacy_idle_result_fingerprint.digest().is_none()
        && [
            "/cost",
            "/tokens/input",
            "/tokens/output",
            "/tokens/reasoning",
            "/tokens/cache/read",
            "/tokens/cache/write",
        ]
        .iter()
        .all(|path| session.pointer(path).and_then(serde_json::Value::as_f64) == Some(0.0))
}

fn reconciles_prompt_admission(command: &RunnerCommand) -> bool {
    command
        .agent_spec
        .as_ref()
        .is_some_and(|spec| factory_protocol::directs::is_manual_role(&spec.role))
        || factory_protocol::interactive::background_archive(command)
        || is_implementer(command) && is_intent_recovery(command)
}

fn record_idle_observation(journal: &Journal, record: &mut Record, idle: bool) -> Result<bool> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    let execution = record.agent.as_mut().context("Execution record missing")?;
    let previous = execution.idle_without_result_since_ms;
    let observed = idle.then(|| previous.filter(|since| *since <= now).unwrap_or(now));
    if observed != previous {
        execution.idle_without_result_since_ms = observed;
        tokio::task::block_in_place(|| journal.save(record))?;
    }
    Ok(observed.is_some_and(|since| now.saturating_sub(since) >= INACTIVE_RESULT_GRACE_MS))
}

fn progress(
    command: &RunnerCommand,
    phase: AgentPhase,
    summary: impl Into<String>,
) -> AgentProgress {
    AgentProgress {
        session_id: command.session_id(),
        message_id: agent_message_id(command.id),
        phase,
        summary: summary.into(),
    }
}

fn validate_projected_prompt(
    message: &serde_json::Value,
    text: &str,
    spec: &AgentSpec,
) -> Result<()> {
    ensure!(
        message["text"] == text && message["type"] == "user",
        "Projected prompt differs"
    );
    ensure!(
        spec.images.is_empty()
            || message["metadata"]["factory_images"] == image_digest(&spec.images),
        "Projected image prompt differs"
    );
    ensure!(
        spec.files.is_empty() || message["metadata"]["factory_files"] == files_digest(&spec.files),
        "Projected file prompt differs"
    );
    Ok(())
}

pub(crate) use factory_protocol::directs::SESSION_CREATED_WITHOUT_PROMPT;

pub(crate) fn failure_action(error: &anyhow::Error) -> factory_protocol::AgentRecoveryAction {
    use factory_protocol::AgentRecoveryAction::*;
    for cause in error.chain() {
        if let Some(io) = cause.downcast_ref::<std::io::Error>() {
            return match io.kind() {
                std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => StorageFull,
                std::io::ErrorKind::PermissionDenied => PermissionDenied,
                std::io::ErrorKind::TimedOut
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::BrokenPipe => ReconnectOpenCode,
                // A missing managed file is an internal data failure, not a
                // request for the user to upload it again.
                _ => InternalError,
            };
        }
        if cause
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|e| e.is_connect() || e.is_timeout())
        {
            return ReconnectOpenCode;
        }
    }
    InternalError
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/agent/support/errors_are_classified_by_typed_causes_not_error_text.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/agent/support/step.rs"
));

#[derive(Default)]
struct PromptAdmission {
    staging: std::sync::atomic::AtomicBool,
    cancelled: std::sync::atomic::AtomicBool,
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/agent/support/admit_prepared_prompt.rs"
));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/manual_continue_after_provider_failure_preserves_role_and_completion_guards.rs"));

#[derive(Debug, PartialEq, Eq)]
enum FailedInboxResolution {
    Pending,
    Delivered,
    Cancelled,
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/failed_inbox_cancellation_reconciles_delivery_races_and_never_replays_the_prompt.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/agent/support/failed_turn_without_an_assistant_ends_only_its_delivered_prompt.rs"
));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/rollout_provider_errors_are_recoverable_but_model_and_auth_errors_are_not.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/agent/support/release_continuation_accepts_a_new_head_in_the_same_checkout.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/agent/support/synthetic_steer_does_not_block_completion_or_continuation.rs"
));

#[cfg(test)]
#[path = "../tests/unit/agent/tests.rs"]
mod tests;

#[path = "agent/capture.rs"]
mod capture;
#[path = "agent/followups.rs"]
mod followups;
#[path = "agent/prompt_permissions.rs"]
mod prompt_permissions;
#[path = "agent/startup.rs"]
mod startup;
pub use capture::capture;
use capture::continuation_busy;
pub use capture::pause;
use capture::refresh_session_questions;
use followups::deliver_followup;
use followups::deliver_selection;
use followups::poll_followup;
use followups::process_steering;
#[cfg(test)]
use followups::prompt_delivery_allows_wake;
use followups::queues_followups;
#[cfg(test)]
use followups::reconcile_prompt_delivery;
use followups::resume_followups;
pub(crate) use followups::seal_followups;
#[cfg(test)]
use followups::should_dispatch_prompt_interrupt;
#[cfg(test)]
use followups::steer_followup;
use prompt_permissions::admit_prepared_prompt_cancellable;
use prompt_permissions::blocks_session_completion;
use prompt_permissions::chat_analysis_permissions;
use prompt_permissions::continuation_permission_upgrade;
use prompt_permissions::failed_inbox_resolution;
use prompt_permissions::failed_prompt_outcome;
use prompt_permissions::final_response_follows_form;
use prompt_permissions::legacy_chat_permissions;
use prompt_permissions::managed_mcp_denials;
#[cfg(test)]
use prompt_permissions::mcp_permission_change;
use prompt_permissions::prepend_mcp_denials;
use prompt_permissions::project_knowledge_permission;
use prompt_permissions::register_prompt_mcps;
use prompt_permissions::same_continuation_workspace;
use prompt_permissions::same_review_intent;
use prompt_permissions::send_current_prompt;
use prompt_permissions::settle_inactive;
#[cfg(test)]
use prompt_permissions::transient_provider_failure;
pub(crate) use startup::interrupts;
pub use startup::step_with_startup;

#[path = "agent/execution.rs"]
mod execution;
mod observed_turn;
use execution::advance;

#[path = "agent/completion.rs"]
mod completion;
