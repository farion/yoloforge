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
use factory_protocol::{queued_prompt_message_id, ObserveAgent, QueuedSessionPrompt, SessionPromptQueuePoll, SessionPromptSteeringPoll,
    PromptDelivery, PromptDeliveryState, PromptDeliveryPoll};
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
    // Legacy journal value; runtime integrations are registered at submission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) remote_mcp_registration: Option<RegistrationId>,
    #[serde(default)]
    pub(crate) idle_without_result_since_ms: Option<u64>,
    /// Historical observation evidence, preserving presence and exact digest case.
    #[serde(default, rename = "idle_result_fingerprint",
        skip_serializing_if = "LegacyIdleResultFingerprint::is_absent")]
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
    pub(crate) fn is_absent(&self) -> bool { matches!(self, Self::Absent) }
    pub(crate) fn digest(&self) -> Option<&str> {
        match self { Self::Digest(value) => Some(value), _ => None }
    }
}
impl Serialize for LegacyIdleResultFingerprint {
    fn serialize<S: serde::Serializer>(&self, s:S) -> Result<S::Ok,S::Error> {
        match self { Self::Digest(value) => s.serialize_str(value), _ => s.serialize_unit() }
    }
}
impl<'de> Deserialize<'de> for LegacyIdleResultFingerprint {
    fn deserialize<D: serde::Deserializer<'de>>(d:D) -> Result<Self,D::Error> {
        struct FingerprintVisitor;
        impl<'de> serde::de::Visitor<'de> for FingerprintVisitor {
            type Value = LegacyIdleResultFingerprint;
            fn expecting(&self, f:&mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("agent.idle_result_fingerprint null or exactly 64 ASCII hex characters; add a lossless typed adapter before retrying other shapes")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value,E> {
                Ok(LegacyIdleResultFingerprint::Null)
            }
            fn visit_str<E: serde::de::Error>(self, value:&str) -> Result<Self::Value,E> {
                if value.len()==64 && value.bytes().all(|b|b.is_ascii_hexdigit()) {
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
    pub(crate) fn matches_session_directory(&self, command: &RunnerCommand, session: &serde_json::Value) -> bool {
        let Some(directory) = session["location"]["directory"].as_str() else { return false; };
        if directory == self.workspace.path { return true; }
        command.agent_spec.as_ref().is_some_and(|spec| factory_protocol::directs::is_manual_role(&spec.role))
            && same_checkout_path(directory, &self.workspace.path)
    }
}

fn same_checkout_path(a: &str, b: &str) -> bool {
    use std::path::Path;
    let (a, b) = (Path::new(a), Path::new(b));
    a.is_absolute() && b.is_absolute()
        && a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a == b)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/release_session_directory_accepts_equivalent_absolute_paths_only.rs"));

fn queues_followups(command: &RunnerCommand) -> bool {
    implementer_needs_review_snapshot(command) || command.agent_spec.as_ref().is_some_and(|spec| spec.manual_turn || spec.discussion
        || factory_protocol::directs::is_manual_role(&spec.role))
}

async fn poll_followup(
    factory: &FactoryClient, registration: RegistrationId, record: &Record, seal: bool,
) -> Result<Option<QueuedSessionPrompt>> {
    let command = &record.command;
    if !queues_followups(command) {
        return Ok(None);
    }
    Ok(factory.poll_session_prompt_queue(command.runner_id, registration, command.id, &SessionPromptQueuePoll {
        ownership_epoch: command.ownership_epoch,
        after: record.agent.as_ref().and_then(|e| e.queued_prompt).map_or(0, |(sequence, _)| sequence),
        seal,
    }).await?)
}

pub(crate) async fn seal_followups(factory: &FactoryClient, registration: RegistrationId, record: &Record) -> Result<bool> {
    Ok(poll_followup(factory, registration, record, true).await?.is_none())
}

async fn deliver_followup(client: &OpenCodeClient, session: &str, next: &QueuedSessionPrompt, prompt: &str) -> Result<()> {
    let input = &next.input;
    let id = queued_prompt_message_id(input.request_id);
    // A receipt may have been lost after OpenCode took custody of the prompt.
    // Reconcile both native projections before retrying the same message ID.
    let inbox = client.session_items(session, "inbox").await?;
    let pending = inbox.as_array().unwrap().iter().find(|item| item["id"] == id);
    let message = if pending.is_none() { client.message(session, &id).await? } else { None };
    let payload = if let Some(item) = pending {
        ensure!(item["type"] == "user" && matches!(item["delivery"].as_str(),Some("queue"|"steer")), "OpenCode inbox delivery differs");
        Some(&item["payload"])
    } else if let Some(message) = &message {
        ensure!(message["type"] == "user", "OpenCode message type differs");
        Some(message)
    } else {
        None
    };
    if let Some(payload) = payload {
        ensure!((payload["text"] == prompt || payload["text"] == input.prompt)
            && (input.images.is_empty() || payload["metadata"]["factory_images"] == image_digest(&input.images))
            && (input.files.is_empty() || payload["metadata"]["factory_files"] == files_digest(&input.files)),
            "Queued OpenCode prompt differs");
    } else {
        // A normal follow-up starts after the current turn, not between its model calls.
        client.prompt_with_materialized_files(session, &id, prompt, &input.images, &input.files, true).await?;
    }
    Ok(())
}

async fn steer_followup(client: &OpenCodeClient, session: &str, request: RequestId) -> Result<()> {
    let id = queued_prompt_message_id(request);
    let inbox = client.session_items(session, "inbox").await?;
    if let Some(item) = inbox.as_array().unwrap().iter().find(|item| item["id"] == id) {
        ensure!(item["type"] == "user", "OpenCode inbox item is not a user prompt");
        if item["delivery"] == "steer" {
            return Ok(()); // A previous PATCH succeeded but its receipt was lost.
        }
        ensure!(item["delivery"] == "queue", "OpenCode inbox delivery differs");
        // Native steering wakes execution and is consumed at the next model
        // boundary. Never hard-interrupt the model or an in-flight tool here.
        if client.steer_inbox_prompt(session, &id).await? {
            return Ok(());
        }
    }
    // The queued item can be delivered normally just before the PATCH.
    ensure!(client.message(session, &id).await?.is_some_and(|item| item["type"] == "user"),
        "OpenCode steering not confirmed; the original prompt remains queued");
    Ok(())
}

// Queue admission is not execution. OpenCode can stop with queued input still
// in its durable inbox (including across either process restarting). Only wake
// an idle session, and only its oldest Factory user item; never interrupt a turn.
async fn resume_followups(client: &OpenCodeClient, session: &str, waiting: usize) -> Result<bool> {
    client.resume_interactive_inbox(session, waiting,
        |id| id.starts_with("msg_factory_queue_")).await
}

async fn process_steering(
    factory: &FactoryClient, registration: RegistrationId, record: &Record,
    client: &OpenCodeClient, session: &str,
) -> bool {
    let Some((after, _)) = record.agent.as_ref().and_then(|e| e.queued_prompt) else { return true };
    let command = &record.command;
    let delivery: Result<bool> = async {
        let poll = PromptDeliveryPoll { ownership_epoch: command.ownership_epoch, after, observations: Vec::new() };
        let states = factory.poll_prompt_delivery(command.runner_id,registration,command.id,&poll).await?;
        let mut observations=Vec::new();
        for mut state in states.iter().filter(|s|s.sequence<=after && !matches!(s.actual.as_str(),"delivered"|"cancelled")).cloned() {
            let result: Result<()> = async {
                if state.interrupt_dispatched && state.pending || state.actual=="interrupting" {
                    // This durable dispatch marker precedes the native POST.
                    // Never repeat a hard interruption after a process/receipt
                    // loss: the resumed work might already be a different step.
                    state.pending=false;
                    state.error=Some("Interruption dispatch stopped before its final state read; steering input is retained. Choose interrupt again if needed.".into());
                    reconcile_prompt_delivery(client,session,&mut state).await?;
                } else if should_dispatch_prompt_interrupt(&state) {
                    state.error=None;
                    state.requested=PromptDelivery::Steer;
                    let result=reconcile_prompt_delivery(client,session,&mut state).await;
                    state.requested=PromptDelivery::Interrupt;
                    result?;
                    if state.actual=="steer" && client.active(session).await? {
                        state.actual="interrupting".into();
                        state.pending=true;
                        state.interrupt_dispatched=true;
                        let confirmed=factory.poll_prompt_delivery(command.runner_id,registration,command.id,
                            &PromptDeliveryPoll { observations:vec![state.clone()],..poll.clone() }).await?;
                        ensure!(confirmed.iter().any(|s|s.operation_id==state.operation_id && s.actual=="interrupting"),
                            "Interruption dispatch ownership changed");
                        let inbox=client.session_items(session,"inbox").await?;
                        let id=queued_prompt_message_id(state.prompt_request_id);
                        let interruption=if inbox.as_array().unwrap().iter().any(|m|m["id"]==id) {
                            client.interrupt_and_resume(session).await
                        }else {Ok(false)};
                        state.pending=false;
                        state.actual="steer".into();
                        state.error=interruption.err().map(|error|format!("Native interruption failed: {error:#}. Steering input is retained."));
                        reconcile_prompt_delivery(client,session,&mut state).await?;
                    }
                } else {
                    if state.pending { state.error=None; }
                    reconcile_prompt_delivery(client,session,&mut state).await?;
                }
                Ok(())
            }.await;
            match result {
                Ok(())=>{},
                Err(error)=>{
                    state.error=Some(format!("{error:#}"));
                    state.pending=state.actual!="interrupting";
                },
            }
            observations.push(state);
        }
        let latest=if !observations.is_empty() {
            factory.poll_prompt_delivery(command.runner_id,registration,command.id,
                &PromptDeliveryPoll { observations,..poll }).await?
        }else{states};
        Ok(prompt_delivery_allows_wake(&latest,after))
    }.await;
    let can_wake=match delivery {
        Ok(can_wake)=>can_wake,
        Err(error)=>{eprintln!("Prompt delivery reconciliation for {}: {error:#}",command.id);false},
    };
    let poll = |settled| async move {
        factory.poll_session_prompt_steering(command.runner_id, registration, command.id,
            &SessionPromptSteeringPoll { ownership_epoch: command.ownership_epoch, after, settled }).await
    };
    let result: Result<()> = async {
        let Some(request) = poll(None).await? else { return Ok(()) };
        steer_followup(client, session, request).await?;
        poll(Some(request)).await?;
        Ok(())
    }.await;
    if let Err(error) = result {
        // A failed promotion must not stop normal queue delivery or the current turn.
        eprintln!("Prompt steering for {} will be retried while running: {error:#}", command.id);
    }
    can_wake
}

fn should_dispatch_prompt_interrupt(state: &PromptDeliveryState) -> bool {
    state.pending && state.requested==PromptDelivery::Interrupt && !state.interrupt_dispatched
        && state.actual!="interrupting"
}

fn prompt_delivery_allows_wake(states: &[PromptDeliveryState], after: u64) -> bool {
    !states.iter().any(|s|s.sequence<=after && s.requested==PromptDelivery::Cancel
        && !matches!(s.actual.as_str(),"delivered"|"cancelled"))
}

async fn reconcile_prompt_delivery(
    client: &OpenCodeClient, session: &str, state: &mut PromptDeliveryState,
) -> Result<()> {
    let id=queued_prompt_message_id(state.prompt_request_id);
    let inbox=client.session_items(session,"inbox").await?;
    let item=inbox.as_array().unwrap().iter().find(|item|item["id"]==id);
    let mut applied=!state.pending;
    if let Some(item)=item {
        ensure!(item["type"]=="user","Native inbox item is not a user prompt");
        let actual=item["delivery"].as_str().context("Native inbox delivery missing")?;
        ensure!(matches!(actual,"queue"|"steer"),"Unexpected native inbox delivery");
        state.actual=actual.into();
        if state.pending {
            if state.requested==PromptDelivery::Cancel {
                client.cancel_inbox_prompt(session,&id).await?;
            } else {
                if actual!=state.requested.native() {
                    applied=client.set_inbox_prompt_delivery(session,&id,state.requested.native()).await?;
                } else {applied=true;}
            }
        }
    }
    // Both PATCH and DELETE can race native consumption. History wins and is
    // never deleted. No absence path is allowed to re-submit this prompt.
    let inbox=client.session_items(session,"inbox").await?;
    if let Some(item)=inbox.as_array().unwrap().iter().find(|item|item["id"]==id) {
        state.actual=item["delivery"].as_str().context("Native delivery missing")?.into();
        state.pending &= state.requested==PromptDelivery::Cancel || state.actual!=state.requested.native();
    } else if client.message(session,&id).await?.is_some_and(|m|m["type"]=="user") {
        state.actual="delivered".into();
        state.pending=false;
        if state.requested==PromptDelivery::Cancel {
            state.error=Some("Prompt already delivered; withdrawal was not applied".into());
        } else if !applied && state.operation_id!=state.prompt_request_id {
            state.error=Some("Prompt is already delivered; its delivery mode can no longer be changed".into());
        }
    } else if state.requested==PromptDelivery::Cancel {
        state.actual="cancelled".into();
        state.pending=false;
        state.error=None;
    } else {
        anyhow::bail!("Native inbox item and message are missing; retrying the state read without resubmission");
    }
    Ok(())
}

const INACTIVE_RESULT_GRACE_MS: u64 = 10_000;

// Only isolated, tool-denied automatic evaluations may be repeated.
// Never apply this to workers, discussions, or continuation sessions.
pub(crate) fn restartable_controller(spec: &AgentSpec) -> bool {
    matches!(spec.role.as_str(), "reviewer" | "orchestrator" | "orchestrator-question"
        | "supervisor" | "memorizer" | "orchestrator-memory") && spec.read_only && !spec.discussion
        && spec.continuation.is_none() && !spec.manual_turn
}

fn restore_controller_workspace(command: &RunnerCommand, execution_exists: bool, has_plan: bool) -> bool {
    command.kind == CommandKind::RunAgent && !execution_exists && !has_plan
        && command.agent_spec.as_ref().is_some_and(restartable_controller)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/missing_controller_workspace_is_restored_only_before_a_fresh_automatic_turn.rs"));

fn pristine_worker(spec: &AgentSpec, execution: &Execution, session: &serde_json::Value) -> bool {
    matches!(spec.role.as_str(), "" | "implementer") && !spec.read_only
        && !spec.discussion && !spec.manual_turn && spec.continuation.is_none()
        && execution.previous_assistant.is_none() && execution.queued_prompt.is_none()
        && execution.queued_input_prompt.is_none() && !execution.interrupt_attempted
        && !execution.inputs_cleaned && execution.legacy_idle_result_fingerprint.digest().is_none()
        && ["/cost", "/tokens/input", "/tokens/output", "/tokens/reasoning",
            "/tokens/cache/read", "/tokens/cache/write"].iter()
            .all(|path| session.pointer(path).and_then(serde_json::Value::as_f64) == Some(0.0))
}

fn reconciles_prompt_admission(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|spec|
        factory_protocol::directs::is_manual_role(&spec.role))
        || factory_protocol::interactive::background_archive(command)
        || is_implementer(command) && is_intent_recovery(command)
}

fn record_idle_observation(journal: &Journal, record: &mut Record, idle: bool) -> Result<bool> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64;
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

fn validate_projected_prompt(message: &serde_json::Value, text: &str, spec: &AgentSpec) -> Result<()> {
    ensure!(message["text"] == text && message["type"] == "user", "Projected prompt differs");
    ensure!(spec.images.is_empty() || message["metadata"]["factory_images"] == image_digest(&spec.images),
        "Projected image prompt differs");
    ensure!(spec.files.is_empty() || message["metadata"]["factory_files"] == files_digest(&spec.files),
        "Projected file prompt differs");
    Ok(())
}

pub(crate) use factory_protocol::directs::SESSION_CREATED_WITHOUT_PROMPT;

pub(crate) fn failure_action(error:&anyhow::Error)->factory_protocol::AgentRecoveryAction {
    use factory_protocol::AgentRecoveryAction::*;
    for cause in error.chain() {
        if let Some(io)=cause.downcast_ref::<std::io::Error>() {
            return match io.kind() {
                std::io::ErrorKind::StorageFull|std::io::ErrorKind::QuotaExceeded=>StorageFull,
                std::io::ErrorKind::PermissionDenied=>PermissionDenied,
                std::io::ErrorKind::TimedOut|std::io::ErrorKind::ConnectionReset
                    |std::io::ErrorKind::ConnectionRefused|std::io::ErrorKind::BrokenPipe=>ReconnectOpenCode,
                // A missing managed file is an internal data failure, not a
                // request for the user to upload it again.
                _=>InternalError,
            };
        }
        if cause.downcast_ref::<reqwest::Error>().is_some_and(|e|e.is_connect()||e.is_timeout()) {
            return ReconnectOpenCode;
        }
    }
    InternalError
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/errors_are_classified_by_typed_causes_not_error_text.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/step.rs"));

#[derive(Default)]
struct PromptAdmission {
    staging: std::sync::atomic::AtomicBool,
    cancelled: std::sync::atomic::AtomicBool,
}

pub async fn step_with_startup(journal: &Journal, record: &mut Record, args: &Args, factory: Option<(&FactoryClient, RegistrationId)>,
    startup: &crate::startup::Updates, checked: &mut Option<OpenCodeClient>) -> Result<AgentProgress> {
    let command = record.command.clone();
    if let Some((factory, registration)) = factory.filter(|_| command.agent_spec.as_ref()
        .is_some_and(|s| factory_core::factory_agent_name(&s.role).is_none())) {
        let poll = factory_protocol::SessionInterruptPoll { ownership_epoch: command.ownership_epoch, settled: None, native_session_present:None };
        let cancelled_before = tokio::task::block_in_place(||journal.initial_prompt_cancelled(command.id))?;
        let generation = tokio::task::block_in_place(||journal.session_interrupt_generation(command.id))?;
        // Check before doing *any* preparation, including OpenCode discovery.
        let request = factory.poll_session_interrupt(command.runner_id, registration, command.id, &poll).await?;
        let request = if let Some(request) = request { Some(request) } else {
            // A slow readiness/model/MCP/session request must not hold up ESC.
            // Dropping the preparation future also prevents its later prompt write.
            let stop = async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    if tokio::task::block_in_place(||journal.session_interrupt_generation(command.id))? != generation
                        || !cancelled_before && tokio::task::block_in_place(||journal.initial_prompt_cancelled(command.id))? {
                        return Ok::<_,anyhow::Error>(None);
                    }
                    if let Some(request) = factory.poll_session_interrupt(command.runner_id, registration, command.id, &poll).await? {
                        return Ok(Some(request));
                    }
                }
            };
            let admission = PromptAdmission::default();
            let running = advance_with_startup(journal, record, args, Some((factory,registration)), startup, checked, Some(&admission));
            tokio::pin!(running);
            tokio::select! {
                biased;
                request = stop => {
                    let request = request?;
                    admission.cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
                    // A POST already on the wire cannot be undone by dropping
                    // reqwest. It is staged with resume=false: drain its receipt
                    // before deleting that exact item, never wake it afterwards.
                    if admission.staging.load(std::sync::atomic::Ordering::SeqCst) {
                        tokio::task::block_in_place(|| journal.cancel_initial_prompt(command.id))?;
                        let _ = running.await;
                    }
                    request
                },
                progress = &mut running => return progress,
            }
        };
        if let Some(request) = request {
            return apply_session_interrupt(journal, record, args, factory, registration, request, checked).await;
        }
        let initial = tokio::task::block_in_place(||journal.initial_prompt_cancelled(command.id))?
            && record.agent.as_ref().is_none_or(|a|a.queued_prompt.is_none());
        let done = initial && poll_followup(factory,registration,record,false).await?.is_none();
        return Ok(progress(&command,if done {AgentPhase::Failed} else {AgentPhase::Running},
            "Current prompt cancelled; queued prompts retained"));
    }
    advance_with_startup(journal, record, args, factory, startup, checked, None).await
}

async fn apply_session_interrupt(journal: &Journal, record: &mut Record, args: &Args,
    factory: &FactoryClient, registration: RegistrationId, request: RequestId,
    checked: &Option<OpenCodeClient>) -> Result<AgentProgress> {
    let command = record.command.clone();
    let Some(_claim) = journal.claim_interrupt(command.id) else {
        return Ok(progress(&command, AgentPhase::Running, "Cancelling current prompt"));
    };
    if factory.poll_session_interrupt(command.runner_id,registration,command.id,
        &factory_protocol::SessionInterruptPoll {ownership_epoch:command.ownership_epoch,settled:None,native_session_present:None}).await? != Some(request) {
        return Ok(progress(&command, AgentPhase::Running, "Prompt cancellation already processed"));
    }
    let initial = record.agent.as_ref().is_none_or(|a| a.queued_prompt.is_none());
    if initial {
        // Independent of the execution record: it also fences a stop before a
        // workspace/session exists, and survives Runner and Factory restarts.
        tokio::task::block_in_place(|| journal.cancel_initial_prompt(command.id))?;
    }
    let mut native_session_present = (!record.recovery_required).then_some(false);
    let execution = record.agent.as_ref();
    if execution.is_some_and(|a|a.session_attempted||a.prompt_attempted) || record.recovery_required {
        let client = match checked {
            Some(client) => client.clone(),
            None => OpenCodeClient::from_registration(args.opencode_registration.as_ref()
                .context("OpenCode registration missing while cancelling the prompt")?)?,
        };
        ensure!(execution.is_none_or(|a|a.endpoint == client.endpoint()), "OpenCode interrupt endpoint changed");
        let session_id = command.session_id();
        native_session_present = Some(false);
        if let Some(session) = client.session(&session_id).await? {
            native_session_present = Some(true);
            ensure!(session["id"] == session_id
                && session["metadata"]["factory_command"] == command.session_root().to_string()
                && execution.is_none_or(|a|a.matches_session_directory(&command, &session)), "OpenCode interrupt identity changed");
            if initial {
                client.cancel_inbox_prompt(&session_id, &agent_message_id(command.id)).await?;
            }
            let busy = session.pointer("/time/busy").and_then(serde_json::Value::as_f64);
            let pinned = tokio::task::block_in_place(|| journal.pin_session_interrupt(command.id, request, busy))?;
            if let Some(pinned) = pinned {
                client.interrupt_turn_if_current(&session_id, pinned).await?;
            } else {
                // Idle/pre-delivery and native versions without time.busy must
                // not turn a requested stop into a successful no-op.
                client.interrupt_turn(&session_id).await?;
            }
        }
    }
    factory.poll_session_interrupt(command.runner_id, registration, command.id,
        &factory_protocol::SessionInterruptPoll { ownership_epoch: command.ownership_epoch, settled: Some(request), native_session_present }).await?;
    if initial && poll_followup(factory, registration, record, false).await?.is_none() {
        return Ok(progress(&command, AgentPhase::Failed, "Prompt cancelled by user"));
    }
    Ok(progress(&command, AgentPhase::Running, "Current turn cancelled; queued prompts retained"))
}

/// Independent of command/workspace claims and the maintenance queue. A form
/// reply, archive transfer, pause or readiness request cannot starve this lane.
pub(crate) async fn interrupts(factory: &FactoryClient, journal: &Journal, args: &Args,
    registration: RegistrationId) -> Result<()> {
    loop {
        for id in factory.pending_session_interrupts(args.id,registration).await? {
            let Some(mut record) = tokio::task::block_in_place(||journal.record(id))? else { continue; };
            if !factory_protocol::session_interruptible(&record.command) { continue; }
            let args = crate::setup::effective(args,&record.command)?;
            let poll = factory_protocol::SessionInterruptPoll {ownership_epoch:record.command.ownership_epoch,settled:None,native_session_present:None};
            if let Some(request) = factory.poll_session_interrupt(args.id,registration,id,&poll).await? {
                if let Err(error) = apply_session_interrupt(journal,&mut record,&args,factory,registration,request,&None).await {
                    eprintln!("Prompt cancellation {id} will be retried: {error:#}");
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

async fn advance_with_startup(journal: &Journal, record: &mut Record, args: &Args, factory: Option<(&FactoryClient, RegistrationId)>,
    startup: &crate::startup::Updates, checked: &mut Option<OpenCodeClient>, admission: Option<&PromptAdmission>) -> Result<AgentProgress> {
    ensure!(!record.inputs_purged, "Ein gelöschter Auftrag darf nicht erneut ausgeführt werden");
    // Keep the last confirmed question snapshot across polls and restarts.
    // An empty native projection is not evidence that the user answered.
    let command = record.command.clone();
    let initial_cancelled = tokio::task::block_in_place(|| journal.initial_prompt_cancelled(command.id))?;
    if initial_cancelled && record.agent.as_ref().is_none_or(|a| a.queued_prompt.is_none()) {
        let next = if let Some((factory, registration)) = factory {
            poll_followup(factory, registration, record, false).await?
        } else { None };
        if next.is_none() {
            return Ok(progress(&command, AgentPhase::Failed, "Prompt cancelled by user"));
        }
    }
    // Historical MCP retry deadlines never hold a saved user message.
    if let Some(execution) = record.agent.as_mut() { execution.mcp_retry_after_ms = 0; }
    // Provision Runner main before OpenCode startup. A concrete repository
    // failure is reported once, never a request for a personal checkout path.
    if record.agent.is_none() && factory_protocol::directs::is_chat(&command) {
        let prepared = async {
            let root = args.workspace_root.as_deref().context("Workspace root missing")?;
            if let Some((client, registration)) = factory {
                crate::project_sync::ensure_chat_repository(client, registration, journal, &command, root).await?;
            }
            tokio::task::block_in_place(|| crate::workspace::chat_workspace(journal, &command, root))
        }.await;
        if let Err(error) = prepared {
            return Ok(progress(&command, AgentPhase::Failed,
                format!("{}{error:#}", factory_protocol::directs::DIRECTORY_START_FAILED)));
        }
    }
    if !args.allows_local_models() && command.agent_spec.as_ref().is_some_and(|spec|
        spec.profile.provider_id == factory_protocol::models::CLAUDE_AGENT_ACCESS) {
        return Ok(progress(&command, AgentPhase::Failed, "Claude Agent requires a local Runner without container containment"));
    }
    let Some(path) = args.opencode_registration.as_ref() else {
        if record.agent.is_some() {
            return Err(factory_opencode::ObservationReadFailed("OpenCode-Registrierung fehlt; Beobachtung wird erneut versucht, der letzte bestätigte Ausführungszustand bleibt erhalten".into()).into());
        }
        return Ok(progress(
            &command,
            AgentPhase::Failed,
            "OpenCode registration not configured",
        ));
    };
    if checked.as_ref().is_some_and(|client| !client.matches_registration(path)) {
        *checked = None;
    }
    if checked.is_none() {
        let client = OpenCodeClient::from_registration(path)
            .map_err(|error| factory_opencode::ObservationReadFailed(format!("OpenCode-Registrierung nicht lesbar ({error}); letzter bestätigter Ausführungszustand bleibt erhalten")))?;
        // A failed observation is not a native execution outcome and does not
        // authorize replaying a prompt.
        if record.agent.as_ref().is_none_or(|a| !a.prompt_attempted) {
            startup.show("opencode", "");
        }
        match client.status().await {
            OpenCodeStatus::Ready { .. } => *checked = Some(client),
            OpenCodeStatus::Unavailable => return Err(factory_opencode::ObservationReadFailed(
                "OpenCode-Erreichbarkeitstest fehlgeschlagen; Beobachtung wird erneut versucht, letzter bestätigter Ausführungszustand bleibt erhalten".into()).into()),
            OpenCodeStatus::Unsupported { version } if startup.enabled() && record.agent.as_ref().is_none_or(|a| !a.prompt_attempted) =>
                return Ok(progress(&command, AgentPhase::Failed, format!("OpenCode {version} wird nicht unterstützt; benötigt wird OpenCode V2 ab 2.0.27"))),
            status => return Err(factory_opencode::ObservationReadFailed(format!("OpenCode-Service derzeit nicht nutzbar ({status:?}); letzter bestätigter Ausführungszustand bleibt erhalten")).into()),
        }
    }
    let client = checked.as_ref().expect("OpenCode checked for this start pass");
    if record.agent.is_none() {
        // The Factory's preparation receipt can outlive this runner's local
        // workspace journal. Restore only fresh, tool-denied controller turns;
        // never recreate a worker's checkout or a continuation session.
        if command.agent_spec.as_ref().is_some_and(restartable_controller)
            && restore_controller_workspace(&command, false, crate::workspace::has_plan(journal, &command)?)
        {
            match crate::setup::prepare(journal, record, args, startup).await {
                CommandOutput::Workspace { .. } => {}
                CommandOutput::WorkspaceError { workspace_error } => {
                    return Ok(progress(&command, AgentPhase::Failed,
                        format!("Controller-Arbeitsbereich konnte nicht wiederhergestellt werden: {workspace_error}")));
                }
                _ => anyhow::bail!("Unexpected controller workspace preparation result"),
            }
        }
        if let Some(base) = reviewed_integration_base(&command) {
            let (client, registration) = factory.context("Factory connection required for integration")?;
            let repo = tokio::task::block_in_place(|| crate::publication::reviewed_repository(journal, record))?;
            crate::project_sync::fetch_integration_commit(client, command.runner_id, registration, &command, &repo, base, None).await?;
        }
        let existing = tokio::task::block_in_place(|| crate::publication::execution_workspace(journal, record, args, true));
        let workspace = match existing {
            Ok(workspace) => workspace,
            Err(error) => {
                eprintln!("Workspace verification for {} failed: {error:#}", command.id);
                if factory_protocol::directs::is_chat(&command) {
                    return Ok(progress(&command, AgentPhase::Failed,
                        format!("{}{error:#}", factory_protocol::directs::DIRECTORY_START_FAILED)));
                }
                if command.agent_spec.as_ref().is_some_and(|spec| spec.role == MERGER_ROLE) {
                    return Ok(progress(&command, AgentPhase::Failed, &format!("Merger konnte nicht starten: {error}")));
                }
                if command.agent_spec.as_ref().is_some_and(|spec|spec.role==factory_protocol::releases::AGENT_ROLE) {
                    return Ok(progress(&command,AgentPhase::Failed,factory_protocol::releases::AGENT_CHECKOUT_UNAVAILABLE));
                }
                return Err(error).context("Der verwaltete Arbeitsbereich konnte nicht geöffnet werden");
            }
        };
        if personal_merger(&command).is_some() {
            let (client, registration) = factory.context("Factory connection required for integration")?;
            crate::project_sync::fetch_personal_candidate(client, command.runner_id, registration, &command,
                std::path::Path::new(&workspace.path)).await?;
        }
        if command.agent_spec.as_ref().is_some_and(|spec|spec.role==factory_protocol::releases::AGENT_ROLE) {
            if let Some((factory,registration))=factory {
                if let Some(run)=factory.runner_project_check_runs(command.runner_id,registration,command.id).await?.into_iter()
                    .find(|run|matches!(run.state.as_str(),"failed"|"script_error")) {
                    // Import only Git objects. The user's live checkout and
                    // index stay untouched; the Engineer can inspect git show.
                    crate::project_sync::fetch_integration_commit(factory,command.runner_id,registration,
                        &command,std::path::Path::new(&workspace.path),&run.commit,None).await?;
                }
            }
        }
        if let Some(base)=project_merger_base(&command) {
            let (client,registration)=factory.context("Factory connection required for project Merger")?;
            let repo=tokio::task::block_in_place(||crate::workspace::common_dir(std::path::Path::new(&workspace.path)))?;
            crate::project_sync::fetch_integration_commit(client,command.runner_id,registration,&command,&repo,base,None).await?;
        }
        if let Some(spec) = command.workspace_spec.as_ref()
            .filter(|spec| spec.branch != factory_protocol::releases::AGENT_WORKSPACE
                && !factory_protocol::directs::is_chat(&command)) {
            tokio::task::block_in_place(|| crate::managed_opencode::register_build_cache(args,
                spec.project_id, std::path::Path::new(&workspace.path)))?;
        }
        let runtime = match crate::containment::bind(
            args,
            &command,
            client.endpoint(),
            &workspace.path,
        )
        .await
        {
            Ok(runtime) => runtime,
            Err(_) => {
                return Ok(progress(
                    &command,
                    AgentPhase::Unknown,
                    "Dedicated runtime not verified; no session or prompt created",
                ))
            }
        };
        record.agent = Some(Execution {
            recovery:None,
            model: None,
            runtime,
            workspace,
            endpoint: client.endpoint().into(),
            session_attempted: false,
            prompt_attempted: false,
            interrupt_attempted: false,
            previous_assistant: None,
            mcp_retry_after_ms: 0,
            remote_mcp_registration: None,
            idle_without_result_since_ms: None,
            legacy_idle_result_fingerprint: LegacyIdleResultFingerprint::Absent,
            queued_prompt: None,
            queued_input_prompt: None,
            input_prompt: None,
            input_batches: Default::default(),
            inputs_cleaned: false,
            input_cleanup_after_ms: 0,
        });
        tokio::task::block_in_place(|| journal.save(record))?;
    }
    // Network/protocol uncertainty never releases this stream for another writer.
    if record.agent.as_ref().is_some_and(|a| a.runtime.is_some()) && !record.runtime_published {
        return Ok(progress(
            &command,
            AgentPhase::Starting,
            "Awaiting durable Factory runtime binding before agent writes",
        ));
    }
    if args.managed_opencode.is_some() {
        let execution = record.agent.as_ref().expect("execution initialized");
        if !execution.prompt_attempted {
            if let Err(e) = tokio::task::block_in_place(|| {
                crate::managed_opencode::validate_workspace_with_profile(
                    std::path::Path::new(&execution.workspace.path),
                    command.agent_spec.as_ref().is_some_and(|spec| spec.repo_skills.is_some() || !spec.factory_skills.is_empty() || !spec.local_mcps.is_empty() || !spec.remote_mcps.is_empty()),
                )
            }) {
                return Ok(progress(&command, AgentPhase::Failed, e.to_string().chars().take(240).collect::<String>()));
            }
        }
    }
    if let Some(ids) = command.agent_spec.as_ref().and_then(|spec| spec.repo_skills.as_deref()) {
        let execution = record.agent.as_ref().expect("execution initialized");
        if !execution.prompt_attempted {
            if args.managed_opencode.is_none() || execution.runtime.is_some() {
                return Ok(progress(&command, AgentPhase::Failed, "Repo-Skills benötigen den nativen verwalteten Runner"));
            }
            if let Err(error) = tokio::task::block_in_place(|| crate::repo_skills::verify(&execution.workspace, ids)) {
                return Ok(progress(&command, AgentPhase::Failed, error.to_string().chars().take(240).collect::<String>()));
            }
        }
    }
    // The Factory can reassign an accepted but not yet launched automatic run.
    // Serialize this start decision with the ownership check before any
    // OpenCode session creation or prompt submission.
    if let Some((factory, registration)) = factory {
        if record.agent.as_ref().is_some_and(|execution| !execution.session_attempted && !execution.prompt_attempted) {
            factory.observe_agent(args.id, registration, command.id, &ObserveAgent {
                ownership_epoch: command.ownership_epoch,
                progress: progress(&command, AgentPhase::Starting, AGENT_START_GRANT),
            }).await?;
        }
    }
    let result = advance(client, journal, record, args, factory, startup, admission).await;
    if result.is_err() { *checked = None; }
    match result {
        Ok(value) => Ok(value),
        Err(error) if error.downcast_ref::<factory_opencode::ObservationReadFailed>().is_some() =>
            Err(error.context("OpenCode-Beobachtung wird erneut versucht; letzter bestätigter Ausführungszustand bleibt erhalten")),
        Err(error) if command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_some())
            && record.agent.as_ref().is_some_and(|execution| !execution.prompt_attempted) =>
        {
            eprintln!("OpenCode continuation {} stopped before prompt submission: {error:#}", command.id);
            Ok(progress(&command, AgentPhase::Failed,
                format!("{}\nUrsache: {error:#}", factory_protocol::releases::CONTINUATION_NOT_SENT)))
        }
        Err(error) => {
            eprintln!("OpenCode reconciliation for {}: {error:#}", command.id);
            Ok(progress(
            &command,
            AgentPhase::Unknown,
            format!("OpenCode: {error:#}"),
            ))
        }
    }
}

async fn continuation_busy(client: &OpenCodeClient, command: &RunnerCommand) -> Result<Option<AgentProgress>> {
    let session = command.session_id();
    Ok(client.active(&session).await?.then(|| progress(command, AgentPhase::Starting,
        format!("OpenCode bearbeitet den vorherigen Auftrag in {session}. Der Folgeprompt wurde noch nicht gesendet."))))
}

async fn refresh_session_questions(client: &OpenCodeClient, record: &mut Record) -> Result<usize> {
    let session = record.command.session_id();
    let mut questions = Vec::new();
    for (kind, resource) in [(QuestionKind::Form, "form"), (QuestionKind::Permission, "permission")] {
        let items = client.session_items(&session, resource).await?;
        for payload in items.as_array().context("Invalid native question list")? {
            questions.push(ExternalQuestion {
                kind,
                external_id: payload["id"].as_str().context("Question ID missing")?.into(),
                payload: payload.clone(),
            });
        }
    }
    crate::questions::retain_waiting_questions(record, client, &mut questions).await?;
    let waiting = questions.len();
    record.question_snapshot = Some(questions);
    Ok(waiting)
}

/// Read-only sampling. A failed read must leave the previous durable sample untouched.
pub async fn capture(record: &mut Record, args: &Args) -> Result<()> {
    crate::containment::ready(record, args).await?;
    let execution = record.agent.as_ref().context("No agent session yet")?;
    if !execution.prompt_attempted {
        return Ok(());
    }
    let client = OpenCodeClient::from_registration(
        args.opencode_registration
            .as_ref()
            .context("No OpenCode registration")?,
    )?;
    ensure!(
        execution.endpoint == client.endpoint(),
        "OpenCode endpoint changed"
    );
    let id = record.command.session_id();
    let session = client.session(&id).await?.context("Session missing")?;
    ensure!(
        session["id"] == id
            && session["metadata"]["factory_command"] == record.command.session_root().to_string()
            && execution.matches_session_directory(&record.command, &session),
        "Session identity changed"
    );
    let (messages, older_omitted, activity) = client.excerpt(&id, &agent_message_id(record.command.id)).await?;
    if messages.is_empty() {
        return Ok(());
    }
    let revision = record
        .excerpt
        .as_ref()
        .map_or(0, |v| v.revision.0)
        .checked_add(1)
        .context("Excerpt revision exhausted")?;
    let captured_unix_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    record.excerpt = Some(SessionExcerpt {
        activity,
        session_title: session["title"]
            .as_str()
            .map(|v| {
                v.trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(512)
                    .collect()
            })
            .filter(|v: &String| !v.is_empty()),
        session_id: id,
        revision: Revision(revision),
        captured_unix_ms,
        older_omitted,
        messages,
    });
    Ok(())
}

pub async fn pause(
    journal: &Journal,
    record: &mut Record,
    args: &Args,
) -> Result<(PauseState, String, bool)> {
    ensure!(
        record
            .agent
            .as_ref()
            .is_none_or(|a| a.runtime.is_none() || !a.prompt_attempted),
        "Contained execution requires freezer control, never native interrupt"
    );
    if record.agent.as_ref().is_none_or(|a| !a.prompt_attempted) {
        return Ok((
            PauseState::HeldBeforeExecution,
            "Held before prompt submission; no Factory execution started".into(),
            false,
        ));
    }
    let summary = "Der Session-Stopp wurde angefordert; der Runner liest den Session- und Inbox-Zustand erneut.";
    let Some(path) = args.opencode_registration.as_ref() else {
        anyhow::bail!("Die lokale OpenCode-Registrierung fehlt und der Runner kann den angeforderten Session-Stopp derzeit nicht ausführen.");
    };
    let client = OpenCodeClient::from_registration(path)?;
    ensure!(
        matches!(client.status().await, OpenCodeStatus::Ready { .. }),
        "Supported OpenCode service unavailable"
    );
    let execution = record.agent.as_ref().unwrap();
    ensure!(
        execution.endpoint == client.endpoint(),
        "OpenCode endpoint changed"
    );
    let session = client.session(&record.command.session_id()).await?;
    if session.is_none() {
        let id = record.command.session_id();
        ensure!(!client.active(&id).await?, "OpenCode-Session fehlt, aber ihre Ausführung ist noch aktiv");
        if args.managed_opencode.is_some() {
            ensure!(!client.native_recovery_pending(&id).await?,
                "OpenCode stellt die fehlende Session noch wieder her");
        }
        // The stop condition is satisfied, not a native interrupted outcome.
        // Like an interrupted session this retains the scheduling reservation
        // and never claims freezer/process-tree quiescence or replays a prompt.
        return Ok((PauseState::SessionInterrupted,
            "Die OpenCode-Session ist nicht mehr vorhanden und nicht aktiv; der Auftrag bleibt pausiert. Es wurde kein Prompt erneut gesendet.".into(), false));
    }
    ensure!(
        session
            .as_ref()
            .is_some_and(|s| s["metadata"]["factory_command"]
                == record.command.session_root().to_string()
                && execution.matches_session_directory(&record.command, s)),
        "Session identity changed"
    );
    // This is a durable stream hold, not a one-shot ESC against an old turn.
    // A lost stop request or native process restart must not leave the held
    // session executing forever merely because dispatch was once attempted.
    // The caller rechecks the current control before every pass; idle/settled
    // sessions are never interrupted again, and failures remain retryable.
    if client.active(&record.command.session_id()).await? {
        if !record.agent.as_ref().unwrap().interrupt_attempted {
            record.agent.as_mut().unwrap().interrupt_attempted = true;
            tokio::task::block_in_place(|| journal.save(record))?;
        }
        client.interrupt(&record.command.session_id()).await?;
    }
    // Reconcile even after a lost interrupt response or runner restart. Never
    // infer process-tree quiescence from the native session's terminal outcome.
    let id = record.command.session_id();
    let observed = client.session(&id).await?;
    let execution = record.agent.as_ref().unwrap();
    let spec = record
        .command
        .agent_spec
        .as_ref()
        .context("Agent specification missing")?;
    if observed.is_some_and(|s| {
        s["outcome"] == "interrupted"
            && s["id"] == id
            && s["metadata"]["factory_command"] == record.command.session_root().to_string()
            && execution.matches_session_directory(&record.command, &s)
            && s["model"]["providerID"] == spec.profile.provider_id
            && s["model"]["id"] == spec.profile.model_id
    }) && client
        .message(&id, &agent_message_id(record.command.id))
        .await?
        .is_some_and(|m|validate_projected_prompt(&m,execution.input_prompt.as_deref().unwrap_or(&spec.prompt),spec).is_ok())
        && !client.active(&id).await?
        && client
            .session_items(&id, "inbox")
            .await?
            .as_array()
            .is_some_and(|items| items.is_empty())
    {
        return Ok((
            PauseState::SessionInterrupted,
            "Die Session wurde unterbrochen; der Arbeitsbereich bleibt bis zur ausdrücklichen Fortsetzung gesperrt.".into(),
            true,
        ));
    }
    Ok((PauseState::InterruptUnverified, summary.into(), true))
}

async fn advance(
    client: &OpenCodeClient,
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    factory: Option<(&FactoryClient, RegistrationId)>,
    startup: &crate::startup::Updates,
    admission: Option<&PromptAdmission>,
) -> Result<AgentProgress> {
    let command = record.command.clone();
    let initial_cancelled = tokio::task::block_in_place(|| journal.initial_prompt_cancelled(command.id))?;
    crate::containment::ready(record, args).await?;
    let spec = command
        .agent_spec
        .as_ref()
        .context("Agent specification missing")?;
    let manual_session = factory_protocol::directs::is_manual_role(&spec.role);
    let interactive_admission = reconciles_prompt_admission(&command);
    let mcp_names = crate::local_mcp::runtime_names(spec, args.id,
        args.managed_opencode.is_some(), args.containment.is_some());
    let skill_names = spec.factory_skills.iter().map(FactorySkillRef::runtime_id).collect::<Vec<_>>();
    let mut permissions = factory_opencode::session_permissions(spec.read_only, spec.repo_skills.as_deref(), &skill_names, &mcp_names, args.managed_opencode.is_some());
    if spec.discussion {
        permissions = Some(factory_opencode::discussion_permissions());
    }
    let legacy_read_only = permissions.clone();
    if args.managed_opencode.is_some() && (spec.read_only || spec.discussion)
        && spec.role != factory_protocol::directs::ROLE {
        let rules = permissions.as_mut().and_then(|rules| rules.as_array_mut()).context("Missing read-only permissions")?;
        rules.push(project_knowledge_permission());
        for action in &factory_protocol::settings_values::TOOLS[..2] {
            rules.push(serde_json::json!({"action":action,"resource":"*","effect":"allow"}));
        }
        for action in ["factory_list_runners", "factory_runner_logs"] {
            rules.push(serde_json::json!({"action":action,"resource":"*","effect":"allow"}));
        }
    }
    if args.managed_opencode.is_some() && spec.role == factory_protocol::directs::ROLE {
        let rules = permissions.get_or_insert_with(|| serde_json::json!([]));
        rules.as_array_mut().context("Session permissions must be an array")?
            .extend(chat_analysis_permissions());
    }
    if args.managed_opencode.is_some() && agent_can_handoff(&command) {
        let rules = permissions.get_or_insert_with(|| serde_json::json!([]));
        rules.as_array_mut().context("Session permissions must be an array")?
            .push(serde_json::json!({"action":FACTORY_HANDOFF_ACTION,"resource":"*","effect":"ask"}));
    }
    if spec.role == factory_protocol::directs::ROLE || reviewed_merger(&command) {
        if permissions.is_none() {
            permissions = Some(serde_json::json!([]));
        }
        let rules = permissions.as_mut().and_then(|rules| rules.as_array_mut())
            .context("Session permissions must be an array")?;
        if reviewed_merger(&command) {
            rules.push(serde_json::json!({"action":"question","resource":"*","effect":"deny"}));
        }
        if spec.role == factory_protocol::directs::ROLE {
            rules.push(serde_json::json!({"action":factory_protocol::directs::INTENT_APPROVAL,"resource":"*","effect":"ask"}));
            rules.push(serde_json::json!({"action":factory_protocol::directs::PROPOSE_FINISH,"resource":"*","effect":"ask"}));
        }
    }
    if spec.profile.provider_id.trim().is_empty() || spec.profile.model_id.trim().is_empty() {
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::ModelMissing);
        return Ok(progress(&command, AgentPhase::Unknown, "Explicit project provider and model required; default model fallback is forbidden. No session or prompt sent."));
    }
    let configured = (
        spec.profile.provider_id.clone(),
        spec.profile.model_id.clone(),
    );
    if record
        .agent
        .as_ref()
        .and_then(|a| a.model.as_ref())
        .is_some_and(|model| model != &configured)
    {
        if record.agent.as_ref().is_some_and(|a|!a.prompt_attempted&&!a.session_attempted) {
            // Before creating a native session the immutable command is the
            // sole authority. No old turn or user work can be overwritten.
            record.agent.as_mut().unwrap().model=Some(configured.clone());
            tokio::task::block_in_place(||journal.save(record))?;
        } else {
            record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::ModelMismatch);
            return Ok(progress(&command,AgentPhase::Unknown,
                "Das gespeicherte Ausführungsmodell widerspricht dem unveränderlichen Auftrag; die bestehende Session bleibt erhalten."));
        }
    }
    if record
        .agent
        .as_ref()
        .context("Agent journal missing")?
        .model
        .is_none()
    {
        record.agent.as_mut().unwrap().model = Some(configured);
        tokio::task::block_in_place(|| journal.save(record))?;
    }
    let execution = record
        .agent
        .as_ref()
        .context("Agent journal missing")?
        .clone();
    ensure!(
        execution.endpoint == client.endpoint(),
        "OpenCode endpoint changed"
    );
    let session_id = command.session_id();
    let (provider, model) = execution.model.as_ref().context("Selected model missing")?;
    let message_id = agent_message_id(command.id);
    record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::ReconnectOpenCode);
    let session = client.session(&session_id).await?;
    record.agent.as_mut().unwrap().recovery=None;
    let Some(session) = session else {
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::WaitForSession);
        if execution.prompt_attempted && worker_session_recovery_scope(&command) {
            if client.active(&session_id).await?
                || args.managed_opencode.is_some() && client.native_recovery_pending(&session_id).await? {
                return Ok(progress(&command, AgentPhase::Finalizing,
                    "OpenCode stellt die laufende native Ausführung wieder her; kein Ersatzkontext und kein Prompt gesendet."));
            }
            // A confirmed absence is terminal, not a reconnect retry. Keep both
            // admission flags: Factory must reconcile retained work in a NEW
            // command/context, never resubmit this command's input.
            return Ok(progress(&command, AgentPhase::Failed, WORKER_SESSION_LOST));
        }
        if spec.role == factory_protocol::releases::AGENT_ROLE && spec.continuation.is_some()
            && !execution.prompt_attempted {
            return Ok(progress(&command, AgentPhase::Failed, factory_protocol::releases::AGENT_SESSION_MISSING));
        }
        ensure!(
            spec.continuation.is_none(),
            "Continuation session missing; never recreate it"
        );
        if execution.session_attempted {
            record.question_snapshot = Some(Vec::new());
        }
        ensure!(
            !execution.session_attempted || !execution.prompt_attempted || restartable_controller(spec),
            "OpenCode-Session fehlt; erneutes Senden eines Worker-Prompts ist gesperrt"
        );
        // A successful GET returned 404 (not a failed observation). An unsent
        // prompt has executed no work; a tool-denied review cannot change the
        // checkout. Rebuild only those deterministic sessions. Attempt flags remain monotonic, including
        // during recovery; never erase a delivery boundary from the journal.
        if execution.session_attempted {
            ensure!(!client.active(&session_id).await?, "Automatic controller session is still active");
        }
        record.agent.as_mut().unwrap().session_attempted = true;
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::RestoreSession);
        tokio::task::block_in_place(|| journal.save(record))?;
        startup.show("session", "");
        client
            .create_session(
                &session_id,
                &execution.workspace.path,
                &command.id.to_string(),
                provider,
                model,
                permissions.clone(),
                spec.role == factory_protocol::directs::ROLE,
            )
            .await?;
        record.agent.as_mut().unwrap().recovery=None;
        return Ok(progress(
            &command,
            AgentPhase::Starting,
            SESSION_CREATED_WITHOUT_PROMPT,
        ));
    };
    let model_matches = session["model"]["providerID"] == *provider && session["model"]["id"] == *model;
    ensure!(
        session["id"] == session_id
            && session["metadata"]["factory_command"] == command.session_root().to_string()
            && (model_matches || spec.continuation.is_some() && !execution.prompt_attempted),
        "Session identity changed"
    );
    if !execution.matches_session_directory(&command, &session) {
        if spec.continuation.is_some() && !execution.prompt_attempted {
            eprintln!("OpenCode continuation {}: session directory no longer matches the pinned worktree", command.id);
            if spec.role == factory_protocol::releases::AGENT_ROLE
                && session["location"]["directory"].as_str().is_some_and(|path| std::path::Path::new(path).is_absolute())
                && !client.active(&session_id).await?
            {
                return Ok(progress(&command, AgentPhase::Failed, factory_protocol::releases::AGENT_LOCATION_CHANGED));
            }
            return Ok(progress(&command, AgentPhase::Failed, WORKSPACE_IDENTITY_FAILURE));
        }
        anyhow::bail!("OpenCode session directory no longer matches the pinned worktree");
    }
    if initial_cancelled && !execution.prompt_attempted {
        record.agent.as_mut().unwrap().prompt_attempted = true;
        tokio::task::block_in_place(|| journal.save(record))?;
        return Ok(progress(&command, AgentPhase::Running, "Cancelled prompt skipped; preparing queued input"));
    }
    let mut scoped_mcp_update = false;
    if args.managed_opencode.is_some() {
        if let Some((factory, registration)) = factory {
            crate::managed_opencode::sync_project_knowledge(args, factory, registration, &command).await?;
            crate::managed_opencode::sync_values_grant(args, factory, registration, &command).await?;
        }
    }
    if !execution.prompt_attempted {
        let observed = session.get("permissions").filter(|value| !value.is_null());
        let scope = managed_mcp_denials();
        let guarded = observed.and_then(|rules| rules.as_array()).is_some_and(|rules| rules.starts_with(&scope));
        if guarded && args.managed_opencode.is_some() && !spec.read_only && !spec.discussion {
            prepend_mcp_denials(&mut permissions, &scope);
        }
        if !spec.discussion && (args.managed_opencode.is_some() || spec.repo_skills.is_some() || !skill_names.is_empty() || !mcp_names.is_empty())
            && permissions.as_ref() != observed
        {
            let mcp_change = if let Some(continuation) = &spec.continuation {
                let previous = journal.record(continuation.previous_command_id)?;
                let prior = previous.as_ref().filter(|prior| prior.command.session_root() == command.session_root()
                    && prior.command.stream_id == command.stream_id && prior.command.runner_id == command.runner_id
                    && prior.command.ownership_epoch == command.ownership_epoch
                    && (prior.archive.finished || prior.reported && (factory_protocol::directs::is_chat(&prior.command)
                        || journal.has_conversation_archive(prior.command.id))))
                    .and_then(|prior| prior.command.agent_spec.as_ref());
                if let Some(prior) = prior.filter(|prior| !prior.read_only && !spec.read_only) {
                    let old = crate::local_mcp::runtime_names(prior, args.id,
                        args.managed_opencode.is_some(), args.containment.is_some());
                    mcp_permission_change(&old, &mcp_names, observed, permissions.as_ref())
                } else { false }
            } else { false };
            if args.managed_opencode.is_some() && mcp_change {
                if !guarded { prepend_mcp_denials(&mut permissions, &scope); }
                scoped_mcp_update = true;
            } else if legacy_chat_permissions(spec, observed, permissions.as_ref()) {
                client.set_session_permissions(&session_id, permissions.as_ref().context("Chat permissions missing")?).await?;
            } else if args.managed_opencode.is_some() && (continuation_permission_upgrade(spec, &skill_names, &mcp_names, observed)
                || spec.read_only && spec.continuation.is_some() && legacy_read_only.as_ref() == observed) {
                client.set_session_permissions(&session_id, permissions.as_ref().context("Managed permissions missing")?).await?;
            } else {
                return Ok(progress(&command, AgentPhase::Failed, "OpenCode meldet abweichende Integrationsfreigaben; kein Prompt gesendet"));
            }
        }
        if !spec.factory_skills.is_empty() {
            let (factory, registration) = factory.context("Factory-Skill-Verbindung fehlt")?;
            ensure!(args.managed_opencode.is_some() && !spec.read_only && execution.runtime.is_none(), "Factory-Skills benötigen verwaltete OpenCode-Ausführung");
            let registration_path = args.opencode_registration.as_deref().context("OpenCode-Registrierung fehlt")?;
            let mut expected = Vec::with_capacity(spec.factory_skills.len());
            for (reference, id) in spec.factory_skills.iter().zip(&skill_names) {
                let bundle = factory.factory_skill_bundle(command.runner_id,registration,command.id,reference).await?;
                let path = match tokio::task::block_in_place(|| crate::factory_skills::install(registration_path,&bundle)) {
                    Ok(path) => path,
                    Err(_) => return Ok(progress(&command,AgentPhase::Failed,"Factory-Skill konnte nicht unverändert bereitgestellt werden")),
                };
                expected.push((id,path));
            }
            let catalog = client.repo_skill_paths(&execution.workspace.path).await?;
            let entries = catalog.as_array().context("Skill-Katalog fehlt")?;
            if expected.iter().any(|(id,path)| !entries.iter().any(|entry|
                entry["id"] == **id && entry["path"].as_str().is_some_and(|source| std::path::Path::new(source) == path)
            )) {
                return Ok(progress(&command,AgentPhase::Starting,"Wartet auf Factory-Skill-Katalog in OpenCode"));
            }
        }
        if let Some(ids) = &spec.repo_skills {
            if !ids.is_empty() {
                let catalog = client.repo_skill_paths(&execution.workspace.path).await?;
                let entries = catalog.as_array().context("Skill-Katalog fehlt")?;
                for id in ids {
                    let path = std::path::Path::new(&execution.workspace.path)
                        .join(".opencode/skills").join(id).join("SKILL.md");
                    if !entries.iter().any(|entry| entry["id"] == *id
                        && entry["path"].as_str().is_some_and(|source| std::path::Path::new(source) == path)) {
                        return Ok(progress(&command, AgentPhase::Failed, format!("Repo-Skill {id} fehlt in OpenCode oder stammt aus einer anderen Quelle")));
                    }
                }
            }
        }
        if let Some(continuation) = &spec.continuation {
            let previous = journal
                .record(continuation.previous_command_id)?
                .context("Continuation predecessor journal missing")?;
            let prior = previous
                .agent
                .as_ref()
                .context("Predecessor execution missing")?;
            let reviewer = spec.role == "reviewer";
            let same_review = same_review_intent(spec, &previous.command);
            let recovering_failure = allows_failed_predecessor(spec, &previous.command, &previous.result)
                || same_review && matches!(&previous.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed);
            ensure!(
                previous.command.stream_id == command.stream_id
                    && previous.command.runner_id == command.runner_id
                    && previous.command.ownership_epoch == command.ownership_epoch
                    && previous.command.session_root() == command.session_root()
                    && (!reviewer || same_review)
                    && (matches!(previous.result,Some(CommandOutput::Agent {ref agent}) if matches!(agent.phase, AgentPhase::Succeeded | AgentPhase::Interrupted))
                        || session_stopped_without_result(&previous.result)
                        || recovering_failure)
                    && prior.endpoint == execution.endpoint
                    && same_continuation_workspace(&spec.role, &prior.workspace, &execution.workspace)
                    && prior.runtime == execution.runtime,
                "Continuation predecessor identity or completion differs"
            );
            let locally_captured = factory_protocol::interactive::background_archive(&previous.command)
                && previous.reported && journal.has_conversation_archive(previous.command.id);
            if !previous.archive.finished && !locally_captured && spec.discussion && spec.manual_turn
                // Older journals did not persist the discussion flag. The
                // server validates it on the pinned predecessor at admission.
                && previous.command.agent_spec.as_ref().is_some_and(|prior| prior.read_only)
                && matches!(&previous.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Succeeded)
            {
                if let Some((factory, registration)) = factory {
                    crate::archive::backfill_record(factory, journal, args, registration, previous).await?;
                }
                return Ok(progress(&command, AgentPhase::Starting,
                    "Antwort eingereiht; die vorherige Antwort wird noch archiviert."));
            }
            let unsent = !prior.prompt_attempted
                && previous.command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_some())
                && matches!(&previous.result, Some(CommandOutput::Agent { agent })
                    if agent.summary.starts_with(factory_protocol::releases::CONTINUATION_NOT_SENT));
            let native_chat = factory_protocol::directs::is_chat(&previous.command) && previous.reported;
            ensure!(previous.archive.finished || locally_captured || native_chat || unsent,
                "Continuation predecessor has neither a local capture nor a delivered archive");
            let waiting = refresh_session_questions(client, record).await?;
            tokio::task::block_in_place(|| journal.save(record))?;
            if let Some(progress) = continuation_busy(client, &command).await? {
                // The predecessor can be active precisely because a native
                // factory_handoff permission is awaiting its automatic reply.
                // Keep delivering questions while the next prompt is unsent;
                // otherwise both sides wait forever.
                return Ok(progress);
            }
            if waiting > 0 {
                return Ok(progress(&command, AgentPhase::Starting,
                    format!("OpenCode hat {waiting} offene Fragen oder Tool-Freigaben in {session_id}. Der Folgeprompt wurde noch nicht gesendet.")));
            }
            for kind in ["inbox", "form", "permission"] {
                ensure!(
                    client
                        .session_items(&session_id, kind)
                        .await?
                        .as_array()
                        .context("Invalid session items")?
                        .iter().all(|item| !blocks_session_completion(kind, item)),
                    "Session has pending work before continuation"
                );
            }
            let messages = client
                .session_items(&session_id, "message?type=assistant&order=desc&limit=1")
                .await?;
            let previous_assistant = messages
                .as_array()
                .context("Invalid assistant messages")?
                .first()
                .and_then(|m| m["id"].as_str())
                .map(String::from);
            ensure!(
                previous_assistant.is_some()
                    || matches!(&previous.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Interrupted)
                    || session_stopped_without_result(&previous.result)
                    || recovering_failure,
                "Previous assistant missing"
            );
            record.agent.as_mut().unwrap().previous_assistant = previous_assistant;
            if scoped_mcp_update {
                client.set_session_permissions(&session_id, permissions.as_ref().context("Managed permissions missing")?).await?;
            }
            if !model_matches {
                let prior_spec = previous.command.agent_spec.as_ref().context("Previous model missing")?;
                ensure!(session["model"]["providerID"] == prior_spec.profile.provider_id
                    && session["model"]["id"] == prior_spec.profile.model_id,
                    "OpenCode model is neither the previous nor the selected model");
                client.set_session_model(&session_id, provider, model).await?;
            }
        }
        if spec.discussion && session.get("permissions") != permissions.as_ref() {
            ensure!(spec.continuation.is_some(), "OpenCode did not apply discussion permissions");
            client.set_session_permissions(&session_id, permissions.as_ref().context("Missing discussion rules")?).await?;
        }
        if spec.read_only && !spec.discussion {
            // The preflight above has either verified these exact rules or
            // replaced the verified legacy read-only rules for this continuation.
            ensure!(permissions.as_ref() == session.get("permissions")
                || args.managed_opencode.is_some() && spec.continuation.is_some()
                    && legacy_read_only.as_ref() == session.get("permissions"), "Read-only tool permissions changed");
        }
        // Older Runners archived each review as a one-shot decision. Reopen
        // only after checking the exact predecessor and read-only permissions.
        if spec.role == "reviewer" && spec.continuation.is_some()
            && session["time"]["archived"].as_u64().is_some_and(|time| time > 0)
        {
            client.set_session_archived(&session_id, false).await?;
        }
        let current = tokio::task::block_in_place(|| crate::publication::execution_workspace(journal, record, args, false));
        let current = match current {
            Ok(current) => current,
            Err(error) if spec.role == factory_protocol::releases::AGENT_ROLE => {
                eprintln!("Release Agent checkout verification for {} failed: {error:#}", command.id);
                return Ok(progress(&command, AgentPhase::Failed, factory_protocol::releases::AGENT_CHECKOUT_UNAVAILABLE));
            }
            Err(error) => return Err(error),
        };
        if !same_continuation_workspace(&spec.role, &execution.workspace, &current) {
            if spec.role == factory_protocol::releases::AGENT_ROLE {
                return Ok(progress(&command, AgentPhase::Failed, factory_protocol::releases::AGENT_CHECKOUT_UNAVAILABLE));
            }
            anyhow::bail!("Workspace identity changed before prompt");
        }
        // Mark cache ownership before filesystem writes, including partial preparation failures.
        let input_prompt = if agent_can_handoff(&command) {
            format!("{}\n{}", spec.prompt, factory_core::prompts::implementer_handoff(spec.manual_turn))
        } else if spec.role==factory_protocol::releases::AGENT_ROLE {
            let project=command.workspace_spec.as_ref().context("Project Engineer workspace missing")?.project_id;
            let cache=crate::project_checks::cache(args.workspace_root.as_deref().context("Runner workspace missing")?,project)?;
            format!("Runner-owned project tool/build cache: {}. Validation and Release receive this path as \
                FACTORY_PROJECT_CACHE. Install tools only in this cache or other project-local caches; \
                do not hardcode this machine-specific path into committed scripts.\n\n{}",
                crate::workspace::git_path(&cache)?,spec.prompt)
        } else { spec.prompt.clone() };
        record.agent.as_mut().unwrap().input_prompt = Some(input_prompt.clone());
        tokio::task::block_in_place(|| journal.save(record))?;
        let prompt = match tokio::task::block_in_place(|| {
            crate::input_files::restore_for_command(journal, std::path::Path::new(&current.path), &command)?;
            crate::input_files::prepare_for_command(std::path::Path::new(&current.path), &command, &input_prompt, &spec.files)
        }) {
            Ok(prompt) => prompt,
            Err(error) => {
                eprintln!("Input preparation for {} failed: {error:#}", command.id);
                return Err(error).context("Die Anhänge konnten im verwalteten Arbeitsbereich nicht bereitgestellt werden");
            }
        };
        if !mcp_names.is_empty() {
            // Optional authorization and transport run independently of delivery.
            startup.show("harness", "");
            // Preserve the exact prepared message before any registration write.
            record.agent.as_mut().unwrap().input_prompt = Some(prompt.clone());
            tokio::task::block_in_place(|| journal.save(record))?;
            register_prompt_mcps(client, record, factory).await?;
        }
        startup.show("send", "");
        admit_prepared_prompt_cancellable(client, journal, record, &prompt, factory, admission).await?;
        if interactive_admission {
            // The POST receipt is for the inbox, not delivery. Check the exact
            // message now, so a running turn needn't wait for another Runner poll.
            if let Some(message) = client.message(&session_id, &message_id).await? {
                validate_projected_prompt(&message, &prompt, spec)?;
                crate::startup::report_delivery(&mut record.command, &message, factory).await?;
                return Ok(progress(&command, AgentPhase::Running, "OpenCode received the prompt"));
            }
            return Ok(progress(&command, AgentPhase::Starting, factory_protocol::directs::PROMPT_DELIVERY_WAIT));
        }
        return Ok(progress(
            &command,
            if restartable_controller(spec) {
                AgentPhase::Starting
            } else { AgentPhase::Running },
            "Prompt durably admitted",
        ));
    }
    let message = client.message(&session_id, &message_id).await?;
    let prompt_created = message
        .as_ref()
        .and_then(|m| m.pointer("/time/created"))
        .and_then(|v| v.as_f64());
    let mut prompt_queued = false;
    let mut queued_created = None;
    let admitted = if initial_cancelled {
        true // Only other, unchanged prompts may now use this session.
    } else if let Some(message) = &message {
        validate_projected_prompt(message, execution.input_prompt.as_deref().unwrap_or(&spec.prompt), spec)?;
        crate::startup::report_delivery(&mut record.command, message, factory).await?;
        true
    } else {
        let inbox = client.session_items(&session_id, "inbox").await?;
        let pending = inbox
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == message_id);
        if let Some(pending) = pending {
            prompt_queued = true;
            queued_created = pending.pointer("/time/created").and_then(serde_json::Value::as_f64);
            ensure!(
                pending["payload"]["text"] == execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                "Inbox prompt differs"
            );
            ensure!(
                spec.images.is_empty()
                    || pending["payload"]["metadata"]["factory_images"]
                        == image_digest(&spec.images),
                "Inbox image prompt differs"
            );
            ensure!(
                spec.files.is_empty()
                    || pending["payload"]["metadata"]["factory_files"] == files_digest(&spec.files),
                "Inbox file prompt differs"
            );
        }
        false
    };
    let cancelling = tokio::task::block_in_place(|| journal.failed_inbox_cancellation_requested(command.id))?;
    if cancelling || execution.queued_prompt.is_none() && prompt_queued
        && failed_prompt_outcome(&session, queued_created, false)
        && !client.active(&session_id).await?
    {
        // Persist the cancellation outbox before touching native state. A crash
        // after DELETE must still finish this same command, never replay it.
        if !cancelling {
            tokio::task::block_in_place(|| journal.request_failed_inbox_cancellation(command.id))?;
        }
        client.cancel_inbox_prompt(&session_id, &message_id).await?;
        let inbox = client.session_items(&session_id, "inbox").await?;
        let delivered = client.message(&session_id, &message_id).await?;
        let queued = inbox.as_array().unwrap().iter().any(|item| item["id"] == message_id);
        match failed_inbox_resolution(queued, delivered.is_some()) {
            FailedInboxResolution::Delivered => {
                validate_projected_prompt(delivered.as_ref().unwrap(),
                    execution.input_prompt.as_deref().unwrap_or(&spec.prompt), spec)?;
                tokio::task::block_in_place(|| journal.clear_failed_inbox_cancellation(command.id))?;
                return Ok(progress(&command, AgentPhase::Running, "OpenCode delivered the prompt before inbox cancellation"));
            }
            FailedInboxResolution::Pending => return Ok(progress(&command, AgentPhase::Starting,
                "OpenCode failed before prompt delivery; cancelling its pending inbox item")),
            FailedInboxResolution::Cancelled => return Ok(progress(&command, AgentPhase::Failed,
                "OpenCode failed before prompt delivery; pending inbox item cancelled; prompt and worktree retained")),
        }
    }
    let waiting = refresh_session_questions(client, record).await?;
    if admitted {
        if let Some((factory, registration)) = factory {
            if !process_steering(factory,registration,record,client,&session_id).await {
                return Ok(progress(&command,AgentPhase::Running,
                    "Queue-Aktionen werden mit Factory und OpenCode abgeglichen; automatisches Starten wartet auf die Serverantwort"));
            }
            if let Some(next) = poll_followup(factory, registration, record, false).await? {
                let after=record.agent.as_ref().and_then(|e|e.queued_prompt).map_or(0,|(sequence,_)|sequence);
                let deliveries=factory.poll_prompt_delivery(command.runner_id,registration,command.id,
                    &PromptDeliveryPoll {ownership_epoch:command.ownership_epoch,after,observations:vec![]}).await?;
                if deliveries.iter().any(|s|s.sequence==next.sequence && s.requested==PromptDelivery::Cancel) {
                    // A withdrawal accepted before native admission must not
                    // submit the input merely to delete it afterwards. Persist
                    // the cursor first; reconciliation still checks for a native
                    // item left behind by a previously lost admission receipt.
                    record.agent.as_mut().unwrap().queued_prompt=Some((next.sequence,next.input.request_id));
                    record_idle_observation(journal,record,false)?;
                    tokio::task::block_in_place(||journal.save(record))?;
                    process_steering(factory,registration,record,client,&session_id).await;
                    return Ok(progress(&command,AgentPhase::Running,"Withdrawing the waiting prompt without resubmission"));
                }
                let current = tokio::task::block_in_place(|| crate::publication::execution_workspace(journal, record, args, false))?;
                ensure!(current == execution.workspace, "Workspace identity changed before queued prompt");
                if !next.input.files.is_empty() {
                    record.agent.as_mut().unwrap().input_batches.entry(files_digest(&next.input.files))
                        .or_insert_with(|| next.input.files.clone());
                    record.agent.as_mut().unwrap().inputs_cleaned = false;
                    tokio::task::block_in_place(|| journal.save(record))?;
                }
                let prepared = match tokio::task::block_in_place(|| {
                    crate::input_files::restore_for_command(journal, std::path::Path::new(&current.path), &command)?;
                    crate::input_files::prepare_for_command(std::path::Path::new(&current.path), &command, &next.input.prompt, &next.input.files)
                }) {
                    Ok(prompt) => prompt,
                    Err(error) => {
                        eprintln!("Queued input preparation for {} failed: {error:#}", command.id);
                        return Ok(progress(&command, AgentPhase::Unknown,
                            "Runner-Anhänge nicht verfügbar. Freien Speicher und Zugriffsrechte prüfen; Factory versucht die Bereitstellung erneut. Veränderte Kopien müssen vor einem Neustart gesichert werden."));
                    }
                };
                let prompt = record.agent.as_ref().unwrap().queued_input_prompt.as_ref()
                    .filter(|(request, _)| *request == next.input.request_id)
                    .map(|(_, text)| text.clone()).unwrap_or(prepared);
                record.agent.as_mut().unwrap().queued_input_prompt = Some((next.input.request_id, prompt.clone()));
                tokio::task::block_in_place(|| journal.save(record))?;
                record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::DeliverFollowup);
                if let Err(error) = deliver_followup(client, &session_id, &next, &prompt).await {
                    record_idle_observation(journal, record, false)?;
                    return Ok(progress(&command, AgentPhase::Running,
                        format!("OpenCode-Zwischenprompt wird erneut zugestellt: {error:#}")));
                }
                record.agent.as_mut().unwrap().recovery=None;
                record.agent.as_mut().unwrap().queued_prompt = Some((next.sequence, next.input.request_id));
                record_idle_observation(journal, record, false)?;
                tokio::task::block_in_place(|| journal.save(record))?;
                process_steering(factory, registration, record, client, &session_id).await;
                return Ok(progress(&command, AgentPhase::Running, "Follow-up admitted to the OpenCode queue"));
            }
        }
    }
    if execution.queued_prompt.is_some() {
        record.agent.as_mut().unwrap().recovery = Some(factory_protocol::AgentRecoveryAction::DeliverFollowup);
        match resume_followups(client, &session_id, waiting).await {
            Ok(true) => {
                record.agent.as_mut().unwrap().recovery = None;
                record_idle_observation(journal, record, false)?;
                let summary = if waiting > 0 {
                    format!("Zwischenprompt wartet auf {waiting} offene OpenCode-Fragen/Berechtigungen")
                } else { "Zwischenprompt wird automatisch in derselben OpenCode-Session fortgesetzt".into() };
                return Ok(progress(&command, AgentPhase::Running, summary));
            }
            Ok(false) => record.agent.as_mut().unwrap().recovery = None,
            Err(error) => {
                record_idle_observation(journal, record, false)?;
                return Ok(progress(&command, AgentPhase::Running,
                    format!("OpenCode-Zwischenprompt wird erneut zugestellt: {error:#}")));
            }
        }
    }
    if queues_followups(&command) && prompt_queued {
        if tokio::task::block_in_place(||journal.initial_prompt_cancelled(command.id))? {
            client.cancel_inbox_prompt(&session_id,&message_id).await?;
            return Ok(progress(&command,AgentPhase::Running,"Cancelled prompt removed; queued prompts retained"));
        }
        client.resume_interactive_inbox(&session_id,waiting,|id| id==message_id).await?;
        record_idle_observation(journal, record, false)?;
        return Ok(progress(&command, if waiting>0 {AgentPhase::WaitingInput} else {AgentPhase::Starting},
            factory_protocol::directs::PROMPT_QUEUED_WAIT));
    }
    // Native recovery owns already delivered turns for EVERY role. An idle
    // projection while its durable claim is retained is not a stopped command
    // and must not trigger Factory's legacy implementation-continuation path.
    // Contained/external servers do not expose this managed-host contract.
    if args.managed_opencode.is_some() && execution.runtime.is_none() && admitted
        && client.native_recovery_pending(&session_id).await?
    {
        record_idle_observation(journal, record, false)?;
        return Ok(progress(&command, if waiting > 0 { AgentPhase::WaitingInput } else { AgentPhase::Finalizing },
            if waiting > 0 { "OpenCode wartet auf offene Fragen/Berechtigungen" }
            else { "OpenCode bindet den unterbrochenen Auftrag nativ wieder an; kein erneutes Senden" }));
    }
    // A provider/configuration failure can terminate before an assistant
    // message exists. Old native forms must not keep that failed turn in
    // WaitingInput forever. Bind the terminal receipt to this delivered prompt,
    // never to an older run or a follow-up still waiting in the inbox.
    if admitted && execution.queued_prompt.is_none()
        && failed_prompt_outcome(&session, prompt_created, prompt_queued)
        && !client.active(&session_id).await?
    {
        let messages = client.session_items(&session_id, "message?type=assistant&order=desc&limit=1").await?;
        let summary = if messages.as_array().and_then(|items| items.first()).filter(|message|
            message.pointer("/time/created").and_then(serde_json::Value::as_f64).zip(prompt_created)
                .is_some_and(|(reply, prompt)| reply >= prompt)).is_some_and(transient_provider_failure) {
            PROVIDER_INTERRUPTED_SUMMARY
        } else { "OpenCode execution failed; inspect session history" };
        record_idle_observation(journal, record, false)?;
        return Ok(progress(&command, AgentPhase::Failed, summary));
    }
    if waiting > 0 {
        record_idle_observation(journal, record, false)?;
        if interactive_admission && !admitted {
            return Ok(progress(&command, AgentPhase::Starting, factory_protocol::directs::PROMPT_HISTORY_WAIT));
        }
        return Ok(progress(
            &command,
            AgentPhase::WaitingInput,
            format!("{waiting} pending OpenCode questions/permissions; session {session_id}"),
        ));
    }
    if client.active(&session_id).await? {
        record_idle_observation(journal, record, false)?;
        if interactive_admission && !admitted {
            return Ok(progress(&command, AgentPhase::Starting, factory_protocol::directs::PROMPT_HISTORY_WAIT));
        }
        return Ok(progress(
            &command,
            AgentPhase::Running,
            "OpenCode execution active",
        ));
    }
    if prompt_queued {
        record_idle_observation(journal, record, false)?;
        return Ok(progress(&command, AgentPhase::Starting, factory_protocol::directs::PROMPT_QUEUED_WAIT));
    }
    if !admitted && restartable_controller(spec) {
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::WaitForPromptReceipt);
        ensure!(session.get("permissions") == permissions.as_ref(),
            "Automatic controller recovery requires native tool-denied permissions");
        if record_idle_observation(journal, record, true)? {
            record_idle_observation(journal, record, false)?;
            // Repeat only the immutable, tool-denied review with its SAME
            // message ID. A lost reply is reconciled on the next step.
            record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
            send_current_prompt(client,journal,&command,execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                factory,admission).await?;
            record.agent.as_mut().unwrap().recovery=None;
            return Ok(progress(&command, AgentPhase::Starting, "Controller-Prompt erneut bereitgestellt"));
        }
        return Ok(progress(&command, AgentPhase::Unknown,
            "Controller-Prompt fehlt in der inaktiven Session; automatische Wiederherstellung"));
    }
    if !admitted && interactive_admission {
        // A persisted HTTP attempt is not native admission. In particular a
        // continuation has older history, so pristine-worker recovery cannot
        // recover it. Reconcile again immediately before retrying the SAME ID.
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
        let restored = if let Some(admission) = admission {
            admission.staging.store(true, std::sync::atomic::Ordering::SeqCst);
            client.reconcile_staged_prompt(&session_id, &message_id,
                execution.input_prompt.as_deref().unwrap_or(&spec.prompt), &spec.images, &spec.files, true).await
        } else {
            client.reconcile_materialized_prompt(&session_id, &message_id,
                execution.input_prompt.as_deref().unwrap_or(&spec.prompt), &spec.images, &spec.files).await
        };
        if admission.is_some() && tokio::task::block_in_place(||journal.initial_prompt_cancelled(command.id))? {
            client.cancel_inbox_prompt(&session_id,&message_id).await?;
            return Ok(progress(&command,AgentPhase::Running,"Cancelled prompt removed; queued prompts retained"));
        }
        record_idle_observation(journal, record, false)?;
        return match restored {
            Ok(delivered) => {
                record.agent.as_mut().unwrap().recovery=None;
                Ok(progress(&command, AgentPhase::Starting, if delivered {
                    factory_protocol::directs::PROMPT_DELIVERY_WAIT
                } else {
                    "OpenCode bearbeitet noch einen Turn; der gespeicherte Prompt wird danach erneut zugestellt"
                }))
            }
            Err(error) => Ok(progress(&command, AgentPhase::Starting,
                format!("Prompt-Zustellung fehlgeschlagen: {error:#}. Automatische Wiederholung mit derselben Nachrichten-ID; Text und Anhänge bleiben gespeichert."))),
        };
    }
    if !admitted {
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::WaitForPromptReceipt);
        if pristine_worker(spec, &execution, &session)
            && client.session_items(&session_id, "message?limit=1").await?.as_array().unwrap().is_empty()
            && client.session_items(&session_id, "inbox").await?.as_array().unwrap().is_empty()
            && client.session_log_is_empty(&session_id).await?
        {
            if record_idle_observation(journal, record, true)? {
                record_idle_observation(journal, record, false)?;
                // Creation at sequence zero is allowed; later durable events
                // exclude this initial-delivery recovery.
                // Keep both the session and immutable message ID; never reset attempt flags.
                record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
                send_current_prompt(client,journal,&command,execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                    factory,admission).await?;
                record.agent.as_mut().unwrap().recovery=None;
                return Ok(progress(&command, AgentPhase::Starting, "Initialer Prompt in leerer OpenCode-Session erneut bereitgestellt"));
            }
            return Ok(progress(&command, AgentPhase::Starting, "Initialer Prompt fehlt; automatische Zustellung nach kurzer Wartefrist"));
        }
        record_idle_observation(journal, record, false)?;
    }
    ensure!(
        admitted,
        "OpenCode hat den Prompt weder als Nachricht noch in seiner Inbox gespeichert"
    );
    let prompt_created = if let Some((_, request)) = execution.queued_prompt {
        let id = queued_prompt_message_id(request);
        // Inbox first: OpenCode can deliver an item between these reads.
        let inbox = client.session_items(&session_id, "inbox").await?;
        // A steered prompt can overtake older queued prompts. Keep the command
        // alive until those prompts are also delivered, not just the last admission.
        if inbox.as_array().unwrap().iter().any(|item| item["id"].as_str()
            .is_some_and(|id| id.starts_with("msg_factory_queue_"))) {
            return Ok(progress(&command, AgentPhase::Running, "Follow-up queued in OpenCode"));
        }
        let latest = client.message(&session_id, &id).await?.context("Queued prompt no longer in OpenCode inbox or history")?;
        Some(latest.pointer("/time/created").and_then(|v| v.as_f64()).context("Queued prompt time missing")?)
    } else {
        prompt_created
    };
    let messages = client
        .session_items(&session_id, "message?type=assistant&order=desc&limit=1")
        .await?;
    let session = if execution.queued_prompt.is_some() {
        // The first session/active reads may predate delivery of the last inbox
        // item. Re-read both after observing its projected message and reply.
        if client.active(&session_id).await? {
            record_idle_observation(journal, record, false)?;
            return Ok(progress(&command, AgentPhase::Running, "OpenCode execution active"));
        }
        client.session(&session_id).await?.context("OpenCode session missing after queued prompt")?
    } else {
        session
    };
    let last = messages.as_array().unwrap().first();
    let current_reply = (spec.continuation.is_none() && execution.queued_prompt.is_none())
        || last.is_some_and(
                |m| m["id"].as_str() != execution.previous_assistant.as_deref()
                    && m.pointer("/time/created")
                        .and_then(|v| v.as_f64())
                        .zip(prompt_created)
                        .is_some_and(|(reply, prompt)| reply >= prompt)
            );
    if current_reply && session["outcome"] == "failed" {
        if client.active(&session_id).await? {
            return Ok(progress(&command, AgentPhase::Running, "OpenCode execution active"));
        }
        if last.is_some_and(transient_provider_failure) {
            return Ok(progress(&command, AgentPhase::Failed,
                PROVIDER_INTERRUPTED_SUMMARY));
        }
        return Ok(progress(
            &command,
            AgentPhase::Failed,
            "OpenCode execution failed; inspect session history",
        ));
    }
    if let Some(last) = last.filter(|_| current_reply) {
        if session["outcome"] == "succeeded"
            && last["finish"] == "stop"
            && last
                .pointer("/time/completed")
                .is_some_and(|v| v.is_number())
        {
            let summary = last["content"]
                .as_array()
                .context("Assistant content missing")?
                .iter()
                .filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if !final_response_follows_form(last, &summary, crate::questions::last_form_reply_boundary(record)) {
                return settle_inactive(journal, record, client, &command).await;
            }
            // Session and message reads are not atomic. A turn can resume
            // between the first active read and this terminal response.
            if client.active(&session_id).await? {
                return Ok(progress(&command, AgentPhase::Running, "OpenCode execution active"));
            }
            if !factory_protocol::directs::is_chat(&command)
                && (manual_session || spec.manual_turn || spec.discussion) {
                let session = client.session(&session_id).await?.context("OpenCode session missing")?;
                let signal = factory_opencode::turn_signal::TurnSignal::parse(&session["metadata"]["factory_turn_signal"]);
                let mut valid = None;
                if let Some(signal) = signal {
                    if let Some(source) = client.message(&session_id, &signal.message_id).await? {
                        if prompt_created.is_some_and(|prompt| signal.belongs_to_turn(&source, prompt, last)) {
                            valid = Some(signal);
                        }
                    }
                }
                match valid {
                    // Attention metadata describes what the user should do
                    // next, not whether OpenCode is still executing this
                    // turn. Both valid signals end an inactive, completed
                    // response. Native forms/permissions are handled above
                    // and continue to keep their actual waiter alive.
                    Some(_) => {}
                    None => {
                        let reply_id = last["id"].as_str().context("Assistant message ID missing")?;
                        let repair_id = format!("msg_factory_signal_{}", reply_id.trim_start_matches("msg_"));
                        client.prompt(&session_id, &repair_id,
                            "Factory turn metadata is missing or invalid. Correct it now using factory_turn_signal (idle or needs_input with a short reason). needs_input includes necessary answers, decisions, approvals and offered actions such as Intent/Release creation. Do not execute offered actions, repeat, shorten or replace your previous answer; it remains visible. This is a protocol repair in the same conversation, not a new user task.").await?;
                        return Ok(progress(&command, AgentPhase::Running, "Turn-Metadaten werden automatisch nachgeliefert"));
                    }
                }
            }
            // Byte-bound the wire result without splitting UTF-8 characters.
            let mut end = summary.len().min(24000);
            while !summary.is_char_boundary(end) {
                end -= 1;
            }
            return Ok(progress(
                &command,
                AgentPhase::Succeeded,
                summary[..end].to_string(),
            ));
        }
    }
    settle_inactive(journal, record, client, &command).await
}

async fn register_prompt_mcps(client: &OpenCodeClient, record: &mut Record,
    factory: Option<(&FactoryClient, RegistrationId)>) -> Result<()>
{
    record.agent.as_mut().context("Agent journal missing")?.mcp_retry_after_ms = 0;
    let execution = record.agent.as_ref().context("Agent journal missing")?;
    // Admission may already have succeeded even when its HTTP reply was lost.
    // Never re-register or reset the durable delivery boundary in that case.
    if execution.prompt_attempted { return Ok(()); }
    crate::local_mcp::configure(client, &execution.workspace.path, factory, &record.command).await?;
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/admit_prepared_prompt.rs"));

async fn admit_prepared_prompt_cancellable(client: &OpenCodeClient, journal: &Journal, record: &mut Record,
    prompt: &str, factory: Option<(&FactoryClient, RegistrationId)>, admission: Option<&PromptAdmission>) -> Result<()> {
    let execution = record.agent.as_mut().context("Agent journal missing")?;
    if execution.prompt_attempted { return Ok(()); }
    execution.input_prompt = Some(prompt.to_owned());
    execution.prompt_attempted = true;
    execution.recovery = Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
    tokio::task::block_in_place(|| journal.save(record))?;
    send_current_prompt(client,journal,&record.command,prompt,factory,admission).await?;
    record.agent.as_mut().unwrap().recovery = None;
    Ok(())
}

async fn send_current_prompt(client: &OpenCodeClient, journal: &Journal, command: &RunnerCommand,
    prompt: &str, factory: Option<(&FactoryClient, RegistrationId)>, admission: Option<&PromptAdmission>) -> Result<()> {
    let spec = command.agent_spec.as_ref().context("Agent spec missing")?;
    let session = command.session_id();
    let message = agent_message_id(command.id);
    if let Some(admission) = admission {
        admission.staging.store(true, std::sync::atomic::Ordering::SeqCst);
        client.stage_materialized_prompt(&session, &message, prompt, &spec.images, &spec.files).await?;
        if admission.cancelled.load(std::sync::atomic::Ordering::SeqCst)
            || tokio::task::block_in_place(||journal.initial_prompt_cancelled(command.id))? {
            client.cancel_inbox_prompt(&session,&message).await?;
            return Ok(());
        }
        if let Some((factory, registration)) = factory {
            if factory.poll_session_interrupt(command.runner_id,registration,command.id,
                &factory_protocol::SessionInterruptPoll {ownership_epoch:command.ownership_epoch,settled:None,native_session_present:None}).await?.is_some() {
                return Ok(()); // The next priority pass settles and removes this item.
            }
        }
        // Wake only after the staging receipt and the final cancellation read.
        client.steer_inbox_prompt(&session, &message).await?;
        admission.staging.store(false, std::sync::atomic::Ordering::SeqCst);
    } else {
        client.prompt_with_materialized_files(&session, &message, prompt, &spec.images, &spec.files, false).await?;
    }
    Ok(())
}

fn same_review_intent(spec: &AgentSpec, previous: &RunnerCommand) -> bool {
    spec.role == "reviewer" && spec.read_only && !spec.discussion && !spec.manual_turn
        && spec.review_of.is_some() && previous.agent_spec.as_ref().is_some_and(|prior|
            prior.role == spec.role && prior.read_only && !prior.discussion && !prior.manual_turn
                && prior.review_of == spec.review_of)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/manual_continue_after_provider_failure_preserves_role_and_completion_guards.rs"));

fn failed_prompt_outcome(session: &serde_json::Value, prompt_created: Option<f64>, queued: bool) -> bool {
    if queued || session["outcome"] != "failed" { return false; }
    let idle = session.pointer("/time/idle").and_then(serde_json::Value::as_f64);
    prompt_created.zip(idle).is_some_and(|(prompt, idle)| idle >= prompt
        && session.pointer("/time/busy").and_then(serde_json::Value::as_f64).is_none_or(|busy| busy <= idle))
}

#[derive(Debug, PartialEq, Eq)]
enum FailedInboxResolution { Pending, Delivered, Cancelled }

fn failed_inbox_resolution(queued: bool, delivered: bool) -> FailedInboxResolution {
    if delivered { FailedInboxResolution::Delivered }
    else if queued { FailedInboxResolution::Pending }
    else { FailedInboxResolution::Cancelled }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/failed_inbox_cancellation_reconciles_delivery_races_and_never_replays_the_prompt.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/failed_turn_without_an_assistant_ends_only_its_delivered_prompt.rs"));

fn transient_provider_failure(message: &serde_json::Value) -> bool {
    let error = &message["error"];
    let text = error["message"].as_str().or_else(|| error.as_str()).unwrap_or_default();
    if matches!(error["status"].as_u64(),Some(502|503|504))
        && error["type"].as_str().is_some_and(|kind|kind.starts_with("provider.")) {
        return true;
    }
    text.contains("Provider request failed with HTTP")
        && (text.contains("HTTP 404: 404 page not found")
            || [502, 503, 504].iter().any(|status| text.contains(&format!("HTTP {status}:"))))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/rollout_provider_errors_are_recoverable_but_model_and_auth_errors_are_not.rs"));

async fn settle_inactive(
    journal: &Journal, record: &mut Record, client: &OpenCodeClient, command: &RunnerCommand,
) -> Result<AgentProgress> {
    // A confirmed answer can briefly disappear before execution becomes active.
    if crate::questions::recently_answered(record) {
        record_idle_observation(journal, record, false)?;
        return Ok(progress(command, AgentPhase::Running, "OpenCode resuming after a confirmed answer"));
    }
    if record_idle_observation(journal, record, true)? {
        let session = command.session_id();
        if command.agent_spec.as_ref().is_some_and(|spec|
            factory_protocol::directs::is_manual_role(&spec.role) || spec.manual_turn) {
            let message = record.agent.as_ref().and_then(|e| e.queued_prompt)
                .map_or_else(||agent_message_id(command.id),|(_,request)|queued_prompt_message_id(request));
            use factory_opencode::InteractiveTurn;
            match client.observe_interactive_turn(&session, &message).await? {
                InteractiveTurn::Interrupted | InteractiveTurn::Stopped => return Ok(progress(command, AgentPhase::Failed,
                    format!("{SESSION_STOPPED_PREFIX}\nOpenCode execution stopped; session, history and worktree retained. Queued prompts continue automatically."))),
                InteractiveTurn::Failed => return Ok(progress(command, AgentPhase::Failed,
                    "OpenCode execution failed; session and worktree retained")),
                InteractiveTurn::NeedsInput => return Ok(progress(command, AgentPhase::WaitingInput,
                    "OpenCode is waiting for an answer")),
                InteractiveTurn::Working => return Ok(progress(command, AgentPhase::Running,
                    "OpenCode execution active")),
                InteractiveTurn::Recovering | InteractiveTurn::Delivering =>
                    return Ok(progress(command, AgentPhase::Finalizing,
                    "Reconciling the native turn result; automatic retry")),
                // Native success alone cannot bypass the Runner's attention /
                // handoff contract. Its bounded settlement below still applies.
                InteractiveTurn::Succeeded => {}
            }
        }
        for kind in ["inbox", "form", "permission"] {
            // A synthetic steer notification is background context, not a
            // pending user prompt. It cannot keep an idle turn alive forever.
            if client.session_items(&session, kind).await?
                .as_array().context("Invalid session items")?.iter().any(|item|
                    blocks_session_completion(kind, item))
            {
                record_idle_observation(journal, record, false)?;
                return Ok(progress(command, AgentPhase::Finalizing,
                    "OpenCode has pending session items; checking their status"));
            }
        }
        if client.active(&session).await? {
            record_idle_observation(journal, record, false)?;
            return Ok(progress(command, AgentPhase::Running, "OpenCode execution active"));
        }
        return Ok(progress(command, AgentPhase::Failed,
            format!("{SESSION_STOPPED_PREFIX}\nOpenCode session stopped without a final response; worktree retained.")));
    }
    Ok(progress(command, AgentPhase::Finalizing, "OpenCode session is idle; checking for a final response"))
}
fn same_continuation_workspace(role: &str, prior: &Workspace, current: &Workspace) -> bool {
    // The Release Agent uses the live checkout. Its base_commit is the HEAD
    // observed at the start of each turn, not a pinned worktree base.
    if role == factory_protocol::releases::AGENT_ROLE {
        prior.path == current.path && prior.branch == current.branch
    } else {
        prior == current
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/release_continuation_accepts_a_new_head_in_the_same_checkout.rs"));

fn blocks_session_completion(kind: &str, item: &serde_json::Value) -> bool {
    kind != "inbox" || item["type"] != "synthetic" || item["delivery"] != "steer"
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/agent/support/synthetic_steer_does_not_block_completion_or_continuation.rs"));
fn final_response_follows_form(message: &serde_json::Value, summary: &str, boundary: Option<u64>) -> bool {
    boundary.is_none_or(|boundary| {
        !summary.trim().is_empty() && message.pointer("/time/created").and_then(|v| v.as_f64())
            .is_some_and(|created| created >= boundary as f64)
    })
}

fn managed_mcp_denials() -> Vec<serde_json::Value> {
    ["yf-", "yfr-"].into_iter().flat_map(|prefix| [
        serde_json::json!({"action":format!("{prefix}*_*"),"resource":"*","effect":"deny"}),
        serde_json::json!({"action":"opencode_list_mcp_resources","resource":format!("{prefix}*"),"effect":"deny"}),
        serde_json::json!({"action":"opencode_read_mcp_resource","resource":format!("{prefix}*"),"effect":"deny"}),
    ]).collect()
}

fn project_knowledge_permission() -> serde_json::Value {
    serde_json::json!({"action":factory_protocol::project_knowledge::TOOL,"resource":"*","effect":"allow"})
}

fn chat_analysis_permissions() -> Vec<serde_json::Value> {
    factory_protocol::settings_values::ANALYSIS_TOOLS.iter()
        .copied()
        // Tool visibility is not authority: every write requires a live,
        // explicit server-side Chat capability and resource grant.
        .chain(factory_protocol::chat_admin::TOOLS.iter().copied())
        .chain(factory_protocol::settings_values::TOOLS[..2].iter().copied())
        .chain([factory_protocol::project_knowledge::TOOL, "factory_list_runners", "factory_runner_logs"])
        .map(|action| serde_json::json!({"action":action,"resource":"*","effect":"allow"})).collect()
}

fn prepend_mcp_denials(permissions: &mut Option<serde_json::Value>, scope: &[serde_json::Value]) {
    let mut rules = scope.to_vec();
    if let Some(serde_json::Value::Array(existing)) = permissions.take() { rules.extend(existing); }
    *permissions = Some(serde_json::Value::Array(rules));
}

fn mcp_permission_change(old: &[String], new: &[String], observed: Option<&serde_json::Value>, desired: Option<&serde_json::Value>) -> bool {
    fn split(names: &[String], rules: Option<&serde_json::Value>) -> Option<Vec<serde_json::Value>> {
        let scope = factory_opencode::session_permissions(false, None, &[], names, false);
        let rules = match rules { Some(rules) => rules.as_array()?.as_slice(), None => &[] };
        let denials = managed_mcp_denials();
        let mut rules = rules.strip_prefix(denials.as_slice()).unwrap_or(rules).to_vec();
        if let Some(scope) = scope.as_ref().and_then(|rules| rules.as_array()) {
            for rule in scope {
                let position = rules.iter().position(|candidate| candidate == rule)?;
                rules.remove(position);
            }
        }
        Some(rules)
    }
    old != new && split(old,observed).zip(split(new,desired)).is_some_and(|(old,new)| old == new)
}

fn legacy_chat_permissions(spec: &AgentSpec, observed: Option<&serde_json::Value>, desired: Option<&serde_json::Value>) -> bool {
    if spec.role != factory_protocol::directs::ROLE || spec.continuation.is_none() || spec.read_only { return false; }
    let Some(desired) = desired.and_then(|rules| rules.as_array()) else { return false; };
    let tools=chat_analysis_permissions();
    // Recognize exactly the pre-administration, pre-analysis and old native
    // question rulesets. Never override a user denial or other custom rule.
    // Exposing the transport grants no server-side administrative authority.
    for generation in 0..3 {
        let mut legacy=desired.clone();
        for rule in &tools {
            let admin=factory_protocol::chat_admin::TOOLS.iter().any(|name|rule["action"]==*name);
            if generation==2 || generation==1 && admin {
                if let Some(position)=legacy.iter().position(|candidate|candidate==rule) {
                    legacy.remove(position);
                }
            }
        }
        if observed==Some(&serde_json::Value::Array(legacy.clone())) {return true;}
        if let Some(position)=legacy.iter().position(|rule|rule["action"]==factory_protocol::directs::INTENT_APPROVAL) {
            legacy.insert(position,serde_json::json!({"action":"question","resource":"*","effect":"deny"}));
            if observed==Some(&serde_json::Value::Array(legacy)) {return true;}
        }
    }
    false
}

fn continuation_permission_upgrade(
    spec: &AgentSpec,
    skills: &[String],
    mcps: &[String],
    observed: Option<&serde_json::Value>,
) -> bool {
    if spec.continuation.is_none() || spec.read_only {
        return false;
    }
    let matches = |expected: Option<serde_json::Value>| {
        expected.as_ref() == observed
            || (expected.is_none() && observed.is_some_and(|v| v.as_array().is_some_and(Vec::is_empty)))
    };
    // Only add the scoped handoff action to an exactly known existing ruleset;
    // never replace arbitrary user permissions or upgrade another agent role.
    if spec.factory_handoff && !spec.discussion && matches!(spec.role.as_str(), "" | "implementer")
        && matches(factory_opencode::session_permissions(
        false, spec.repo_skills.as_deref(), skills, mcps, true,
    )) {
        return true;
    }
    if skills.is_empty() && matches(factory_opencode::session_permissions(
        false, spec.repo_skills.as_deref(), &[], mcps, false,
    )) {
        return true;
    }
    // An older session may not yet have a repo allowlist. Only replace a
    // verified known old ruleset, and only with an empty repo allowlist.
    spec.repo_skills.as_ref().is_some_and(Vec::is_empty)
        && (matches(factory_opencode::session_permissions(false, None, skills, mcps, true))
            || (skills.is_empty()
                && matches(factory_opencode::session_permissions(false, None, &[], mcps, false))))
}

#[cfg(test)]
#[path = "../tests/unit/agent/tests.rs"]
mod tests;
