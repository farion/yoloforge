//! PostgreSQL writes, request deduplication and event creation share one transaction.
mod bootstrap;
mod snapshot_reads;
use crate::database::{
    self as pg, params, Connection, OptionalExtension, Transaction, TransactionBehavior,
};
use factory_core::*;
use factory_protocol::*;
use serde::{de::DeserializeOwned, Serialize};
pub(crate) mod project_checks;
pub(crate) mod releases;
use sha2::{Digest, Sha256};
mod agent_policy;
mod checkpoint_storage;
mod controller_lifecycle;
mod desktop_observations;
mod failures;
mod intent_knowledge;
pub(crate) mod settings_values;
mod termination_storage;
use std::{path::Path, sync::Arc};

#[derive(Debug, Clone)]
pub enum StoreError {
    Forbidden(&'static str),
    Invalid(&'static str),
    ValueInput(String),
    NotFound,
    RequestConflict,
    RevisionConflict(Revision),
    Internal,
    DatabaseBug { code: String, message: String },
    UsageEvaluation(String),
    WorkConflict,
    WorkState(&'static str),
    WorkBusy(&'static str),
    WorkOwnership(&'static str),
    SessionPurging,
    ReadProjectionPending,
}
type Result<T> = std::result::Result<T, StoreError>;
pub const SCHEMA_VERSION: u32 = 208;
impl From<pg::Error> for StoreError {
    fn from(error: pg::Error) -> Self {
        eprintln!("Store database operation failed: {error:?}");
        if let pg::Error::Driver(driver) = &error {
            if let Some(error) = driver.as_db_error() {
                if failures::sql_is_bug(error.code()) {
                    return Self::DatabaseBug {
                        code: error.code().code().into(),
                        message: error.message().into(),
                    };
                }
            }
        }
        Self::Internal
    }
}
impl From<serde_json::Error> for StoreError {
    fn from(_: serde_json::Error) -> Self {
        Self::Internal
    }
}

#[derive(Clone)]
pub struct Store(
    pub(crate) Arc<pg::Pool>,
    Arc<tokio::sync::Notify>,
    Arc<std::path::PathBuf>,
    Option<Arc<settings_values::Vault>>,
    Arc<std::sync::Mutex<read_observations::Observations>>,
    Arc<std::sync::RwLock<usage_totals::Cache>>,
);

#[derive(Default)]
pub struct DurableSnapshot {
    pub execution_workspaces: std::collections::BTreeMap<CommandId, String>,
    pub runner_names: std::collections::BTreeMap<RunnerId, String>,
    pub intent_archive: Option<std::collections::BTreeMap<ProjectId, IntentArchiveSummary>>,
    pub intent_archive_context: Vec<Ticket>,
    pub project_sync: std::collections::BTreeMap<ProjectId, factory_protocol::project_sync::State>,
    pub release_failures: Vec<factory_protocol::releases::FailureNotice>,
    pub intent_routing_commands: std::collections::BTreeMap<TicketId, CommandId>,
    pub intent_integration_activity:
        std::collections::BTreeMap<TicketId, factory_protocol::desktop_reads::IntegrationPreview>,
    pub manual_sessions: Vec<CommandId>,
    pub prompt_deliveries: Vec<PromptDeliveryState>,
    pub deferred_manual_turns: Vec<RunnerCommand>,
    pub draft_resets: Vec<DraftReset>,
    pub intent_problems: Vec<IntentProblem>,
    pub directs: Vec<factory_protocol::directs::Direct>,
    pub token_totals: ObservedTokenTotals,
    pub intent_line_counts: std::collections::BTreeMap<TicketId, IntentLineCounts>,
    pub session_activity_unix_ms: std::collections::BTreeMap<String, u64>,
    pub command_failed_unix_ms: std::collections::BTreeMap<CommandId, u64>,
    pub editable_tasks: std::collections::BTreeMap<TicketId, Revision>,
    pub session_titles: std::collections::BTreeMap<String, String>,
    pub intent_session_activity: std::collections::BTreeMap<TicketId, String>,
    pub session_closures: Vec<SessionClosure>,
    pub session_models:
        std::collections::BTreeMap<CommandId, factory_protocol::models::ModelSelection>,
    pub session_reasoning: std::collections::BTreeMap<CommandId, Reasoning>,
    pub compactions: Vec<Compaction>,
    pub runtime_terminations: Vec<RuntimeTermination>,
    pub token_budgets: Vec<TokenBudget>,
    pub scheduler_policies: Vec<SchedulerPolicy>,
    pub projects: Vec<Project>,
    pub tickets: Vec<Ticket>,
    pub cursor: u64,
    pub streams: Vec<Workstream>,
    pub commands: Vec<RunnerCommand>,
    pub questions: Vec<Question>,
    pub controls: Vec<StreamControl>,
}

impl Store {
    pub fn scheduler_wakeup(&self) -> Arc<tokio::sync::Notify> {
        self.1.clone()
    }

    fn wake_scheduler(&self) {
        self.1.notify_one();
    }

    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Self::open_with_git_root(path, None)
    }

    pub fn open_with_git_root(path: &Path, root: Option<&Path>) -> anyhow::Result<Self> {
        let mut store = Self::initialize(path, Connection::open(path)?)?;
        if let Some(root) = root {
            anyhow::ensure!(
                root.is_absolute(),
                "Factory Git storage path must be absolute"
            );
            let root = root.canonicalize()?;
            std::fs::File::open(&root)?.sync_all()?;
            tempfile::NamedTempFile::new_in(&root)?
                .as_file()
                .sync_all()?;
            store.verify_git_root(&root)?;
            store.2 = Arc::new(root);
        }
        eprintln!(
            "Factory Git storage (server filesystem): {}",
            store.2.display()
        );
        Ok(store)
    }

    #[doc(hidden)]
    pub fn open_test(path: &Path) -> anyhow::Result<Self> {
        Self::initialize(path, Connection::open_test(path)?)
    }

    fn mutate<T: Serialize + DeserializeOwned>(
        &self,
        id: RequestId,
        operation: &str,
        body: &impl Serialize,
        change: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        self.mutate_with_legacy(id, operation, body, None, change)
    }

    /// Receipt-backed admission with a current-state response. Replays validate
    /// the request header but never reconstruct a historical response document.
    fn mutate_current<T: Serialize>(
        &self,
        id: RequestId,
        operation: &str,
        body: &impl Serialize,
        current: impl FnOnce(&Transaction<'_>, bool) -> Result<T>,
    ) -> Result<T> {
        let fingerprint = mutation::fingerprint(operation, body)?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        lock_request(&tx, id)?;
        let applied = structured_storage::request_receipt_applied(&tx, id, &fingerprint, None)?;
        if applied {
            // Admission already committed. Revalidate ownership and read the
            // current result in one snapshot, without taking workflow locks
            // against the scheduler advancing this same command's ticket.
            tx.commit()?;
            let snapshot = db.read_transaction()?;
            return current(&snapshot, true);
        }
        let response = current(&tx, false)?;
        structured_storage::insert_request_receipt(
            &tx,
            id,
            &fingerprint,
            &serde_json::to_value(&response)?,
            Some(std::any::type_name::<T>()),
        )?;
        tx.commit()?;
        Ok(response)
    }

    fn mutate_with_legacy<T: Serialize + DeserializeOwned, B: Serialize>(
        &self,
        id: RequestId,
        operation: &str,
        body: &B,
        legacy: Option<&B>,
        change: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        self.mutate_guarded(id, operation, body, legacy, |_| Ok(()), change)
    }

    fn mutate_guarded<T: Serialize + DeserializeOwned, B: Serialize>(
        &self,
        id: RequestId,
        operation: &str,
        body: &B,
        legacy: Option<&B>,
        authorize: impl FnOnce(&Transaction<'_>) -> Result<()>,
        change: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let fingerprint_for = |body: &B| mutation::fingerprint(operation, body);
        let fingerprint = fingerprint_for(body)?;
        let legacy = legacy.map(fingerprint_for).transpose()?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        lock_request(&tx, id)?;
        let response = mutation::apply(
            || authorize(&tx),
            || structured_storage::load_request_receipt(&tx, id, &fingerprint, legacy.as_deref()),
            || change(&tx),
            |response| {
                structured_storage::insert_request_receipt(
                    &tx,
                    id,
                    &fingerprint,
                    &serde_json::to_value(response)?,
                    Some(std::any::type_name::<T>()),
                )
            },
        )?;
        tx.commit()?;
        Ok(response)
    }

    pub fn snapshot(&self) -> Result<DurableSnapshot> {
        self.snapshot_with_usage(false, false)
    }

    pub fn desktop_snapshot(&self) -> Result<DurableSnapshot> {
        self.snapshot_with_usage(true, false)
    }

    pub fn desktop_snapshot_with_intent_archive(&self) -> Result<DurableSnapshot> {
        self.snapshot_with_usage(true, true)
    }

    pub fn runner_snapshot(
        &self,
        runner: RunnerId,
    ) -> Result<(Vec<Project>, Vec<Workstream>, Vec<RunnerCommand>)> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let projects=relational::query_projects(&tx,"WHERE NOT p.deleted AND (
            EXISTS(SELECT 1 FROM streams s WHERE s.project_id=p.id AND s.runner_id=$1)
            OR EXISTS(SELECT 1 FROM project_runner_bindings r WHERE r.project_id=p.id AND r.runner_id=$1)
            OR EXISTS(SELECT 1 FROM project_setups s WHERE s.project_id=p.id AND s.runner_id=$1))
            ORDER BY p.rowid",[runner.to_string()])?;
        let streams = relational::query_streams(
            &tx,
            "WHERE s.runner_id=$1 ORDER BY s.rowid,s.id",
            [runner.to_string()],
        )?;
        let commands = command_storage::select(
            &tx,
            "SELECT id FROM commands WHERE runner_id=$1 ORDER BY rowid NULLS FIRST",
            [runner.to_string()],
        )?;
        tx.commit()?;
        Ok((projects, streams, commands))
    }

    pub fn runner_presence_candidates(&self, runner: RunnerId) -> Result<Vec<RunnerCommand>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let commands = command_storage::presence(&tx, runner)?;
        tx.commit()?;
        Ok(commands)
    }

    pub fn events(&self, after: u64, limit: u32) -> Result<EventPage> {
        self.read_events(after, limit, false)
    }

    pub(crate) fn health_probe(&self) -> Result<()> {
        let mut timing = DbTiming::new("health");
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        timing.acquired();
        let _: u32 = db.query_row("SELECT version FROM factory_schema", [], |row| row.get(0))?;
        Ok(())
    }

    fn read_events(&self, after: u64, limit: u32, health: bool) -> Result<EventPage> {
        if after > i64::MAX as u64 || !(1..=500).contains(&limit) {
            return Err(StoreError::Invalid("Invalid event cursor or limit"));
        }
        let mut timing = health.then(|| DbTiming::new("health"));
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        if let Some(timing) = &mut timing {
            timing.acquired();
        }
        let events = structured_storage::query_events(
            &db,
            "SELECT sequence,kind,aggregate_id,created_unix_ms,history_id FROM factory_event_feed WHERE sequence>$1 ORDER BY sequence NULLS FIRST LIMIT $2",
            params![after, limit],
        )?;
        let next_cursor = events.last().map_or(after, |e| e.sequence);
        Ok(EventPage {
            events,
            next_cursor,
        })
    }
}
struct DbTiming {
    operation: &'static str,
    started: std::time::Instant,
    acquired: Option<std::time::Instant>,
}

impl DbTiming {
    fn new(operation: &'static str) -> Self {
        Self {
            operation,
            started: std::time::Instant::now(),
            acquired: None,
        }
    }
    fn acquired(&mut self) {
        self.acquired = Some(std::time::Instant::now());
    }
}

impl Drop for DbTiming {
    fn drop(&mut self) {
        let finished = std::time::Instant::now();
        if finished.duration_since(self.started).as_millis() >= 500 {
            let acquired = self.acquired.unwrap_or(finished);
            eprintln!(
                "factory_db_timing operation={} pool_wait_ms={} work_ms={}",
                self.operation,
                acquired.duration_since(self.started).as_millis(),
                finished.duration_since(acquired).as_millis()
            );
        }
    }
}
mod google_usage;
mod models;
pub use models::enable_factory_claude_agent;
mod factory_skills;
mod mcp;
mod remote_mcp;
mod skills;

mod archive;
mod archive_blobs;
mod archive_observations;
mod archive_state_storage;
mod archive_stream;
mod catalog_storage;
mod checkpoints;
mod command_storage;
mod compaction;
mod controls;
mod conversation_order;
mod desktop;
mod desktop_reads;
mod integration_observations;
mod prepared_intents;
mod read_observations;
mod session_navigation;
mod structured_storage;
mod subagent_assets;
mod workflow_storage;
pub use desktop_reads::DesktopRead;
mod agent_handoff;
mod chat_checkout_sync;
mod checkout_repairs;
mod delivery;
mod devices;
mod directs;
mod draft_resets;
mod excerpts;
mod factory_engineer;
pub mod factory_merger;
pub mod factory_orchestrator;
mod git_journal;
mod git_tags;
mod harness_storage;
mod intent_actions;
mod intent_inputs;
mod intent_state;
mod knowledge;
mod legacy_completion;
mod main_delivery;
mod manual_sessions;
mod memory;
mod merger;
mod project_integrations;
mod project_merger;
pub(crate) mod project_sync;
mod project_sync_storage;
mod push;
mod question_answers;
mod question_orchestrator;
mod question_payloads;
mod questions;
mod relational;
mod release_returns;
mod review_storage;
mod reviews;
mod routing;
mod runner_identities;
mod runner_work;
mod scheduler;
mod scheduler_policy;
mod session_options;
mod session_prompt_queue;
mod sessions;
mod setup;
mod supervisor;
mod supervisor_policy;
mod sync_targets;
mod sync_worker;
mod tasks;
mod validation;
pub use legacy_completion::LegacyCompletionProof;
mod input_purges;
mod numbering;
mod snapshots;
mod statistics;
mod statistics_native;
mod task_history;
mod termination;
mod token_budgets;
mod usage;
mod usage_totals;
pub(crate) mod work;
mod workspace_recovery;

// A receipt does not yet exist at first admission. Fence that request identity
// only; READ COMMITTED then sees the winning receipt after a concurrent replay.
fn lock_request(tx: &Transaction<'_>, id: RequestId) -> Result<()> {
    tx.query_row(
        "SELECT pg_advisory_xact_lock(hashtextextended($1,74320197))",
        [id.to_string()],
        |_| Ok(()),
    )?;
    Ok(())
}

fn append_event(tx: &Connection, kind: &str, id: &str, payload: &impl Serialize) -> Result<u64> {
    structured_storage::insert_event(tx, kind, id, &serde_json::to_value(payload)?)
}
fn event(tx: &Transaction<'_>, kind: &str, id: String, payload: &impl Serialize) -> Result<()> {
    let payload = serde_json::to_value(payload)?;
    structured_storage::insert_event(tx, kind, &id, &payload)?;
    tx.wake_events_on_commit();
    // Workstream/command events already carry their execution owner. Other
    // command inputs (answers, compaction, steering) identify the command.
    // This closes the old timer-only wakeup gap without polling or waking
    // unrelated runners for a session-local input.
    if matches!(kind, "stream.control.retry" | "question.updated")
        || kind == "session.compaction" && payload["state"] == "requested"
    {
        if let Some(runner) = payload["runner_id"].as_str().and_then(|id| id.parse().ok()) {
            if let Some(command) = payload["command_id"]
                .as_str()
                .and_then(|id| id.parse().ok())
            {
                tx.wake_command_on_commit(runner, command);
            } else {
                tx.wake_runner_on_commit(runner);
            }
        } else if let Some(command) = payload["command_id"].as_str() {
            let owner: Option<(String, String)> = tx
                .query_row(
                    "SELECT c.runner_id,COALESCE(a.continuation_root,c.id)
                FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id WHERE c.id=$1",
                    [command],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if let Some((runner, root)) = owner {
                tx.wake_command_on_commit(
                    runner.parse().map_err(|_| StoreError::Internal)?,
                    root.parse().map_err(|_| StoreError::Internal)?,
                );
            }
        }
    }
    if crate::sync_work::project_event(kind) {
        tx.wake_sync_on_commit();
    }
    if matches!(
        kind,
        "project.updated"
            | "project.paused"
            | "project.deleted"
            | "project.session_limit"
            | "models.factory_changed"
            | "models.project_changed"
    ) {
        tx.wake_all_on_commit();
    }
    Ok(())
}

impl Store {
    pub fn events_changed(&self) -> &Arc<tokio::sync::Notify> {
        &self.0.work_wakeups.events
    }
}
fn project_fields(name: &str, repository: &str, base_branch: &str) -> Result<()> {
    line(name, 120)?;
    line(repository, 2048)?;
    line(base_branch, 200)?;
    // Repository metadata is not a credential store. SSH usernames are allowed.
    if repository.contains("://") {
        let url = url::Url::parse(repository)
            .map_err(|_| StoreError::Invalid("Invalid repository URL"))?;
        if url.password().is_some()
            || (matches!(url.scheme(), "http" | "https") && !url.username().is_empty())
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(StoreError::Invalid(
                "Repository URL must not contain credentials, query or fragment",
            ));
        }
    }
    Ok(())
}
fn update_mirror(project: &mut Project, mirror: &SetProjectMirror) -> Result<()> {
    if project.repository != "factory:managed" {
        return Err(StoreError::Invalid(
            "Local mirrors require a Factory-managed project",
        ));
    }
    if mirror.path.is_empty() {
        project.mirrors.remove(&mirror.runner_id);
        return Ok(());
    }
    if mirror.path.len() > 4096
        || mirror.path.chars().any(char::is_control)
        || !work::absolute_runner_path(&mirror.path)
    {
        return Err(StoreError::Invalid(
            "Mirror path must be absolute on its runner",
        ));
    }
    project.mirrors.insert(
        mirror.runner_id,
        ProjectMirror {
            path: mirror.path.clone(),
        },
    );
    Ok(())
}

fn line(value: &str, max: usize) -> Result<()> {
    if value.trim().is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err(StoreError::Invalid(
            "Empty, oversized or invalid single-line field",
        ));
    }
    Ok(())
}
fn ticket_fields(title: &str, description: &str, criteria: &str, priority: u8) -> Result<()> {
    line(title, 240)?;
    if priority > 3
        || [description, criteria].iter().any(|s| {
            s.len() > 32768
                || s.chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        })
    {
        return Err(StoreError::Invalid("Invalid priority or multiline text"));
    }
    Ok(())
}
mod chat_admin;
mod chat_tools;
mod mutation;
mod project_agents;

mod project_changes;
