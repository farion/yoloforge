//! PostgreSQL writes, request deduplication and event creation share one transaction.
mod bootstrap;
mod snapshot_reads;
use factory_core::*;
use factory_protocol::*;
use crate::database::{self as pg, params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{de::DeserializeOwned, Serialize};
pub(crate) mod releases;
pub(crate) mod project_checks;
use sha2::{Digest, Sha256};
mod termination_storage;
mod checkpoint_storage;
mod intent_knowledge;
mod desktop_observations;
mod controller_lifecycle;
mod agent_policy;
pub(crate) mod settings_values;
use std::{
    path::Path,
    sync::Arc,
};

#[derive(Debug, Clone)]
pub enum StoreError {
    Forbidden(&'static str),
    Invalid(&'static str),
    ValueInput(String),
    NotFound,
    RequestConflict,
    RevisionConflict(Revision),
    Internal,
    UsageEvaluation(String),
    WorkConflict,
    WorkState(&'static str),
    WorkBusy(&'static str),
    WorkOwnership(&'static str),
    SessionPurging,
    ReadProjectionPending,
}
type Result<T> = std::result::Result<T, StoreError>;
pub const SCHEMA_VERSION: u32 = 204;
impl From<pg::Error> for StoreError {
    fn from(_error: pg::Error) -> Self {
        eprintln!("Store database operation failed: {_error:?}");
        Self::Internal
    }
}
impl From<serde_json::Error> for StoreError {
    fn from(_: serde_json::Error) -> Self {
        Self::Internal
    }
}

#[derive(Clone)]
pub struct Store(pub(crate) Arc<pg::Pool>, Arc<tokio::sync::Notify>, Arc<std::path::PathBuf>, Option<Arc<settings_values::Vault>>,
    Arc<std::sync::Mutex<read_observations::Observations>>,
    Arc<std::sync::RwLock<usage_totals::Cache>>);

#[derive(Default)]
pub struct DurableSnapshot {
    pub execution_workspaces: std::collections::BTreeMap<CommandId, String>,
    pub runner_names: std::collections::BTreeMap<RunnerId, String>,
    pub intent_archive: Option<std::collections::BTreeMap<ProjectId, IntentArchiveSummary>>,
    pub intent_archive_context: Vec<Ticket>,
    pub project_sync: std::collections::BTreeMap<ProjectId, factory_protocol::project_sync::State>,
    pub release_failures: Vec<factory_protocol::releases::FailureNotice>,
    pub intent_routing_commands: std::collections::BTreeMap<TicketId, CommandId>,
    pub intent_integration_activity: std::collections::BTreeMap<TicketId, factory_protocol::desktop_reads::IntegrationPreview>,
    pub manual_sessions: Vec<CommandId>,
    pub prompt_deliveries: Vec<PromptDeliveryState>,
    pub deferred_manual_turns: Vec<RunnerCommand>,
    pub draft_resets: Vec<DraftReset>,
    pub intent_problems: Vec<IntentProblem>,
    pub directs: Vec<factory_protocol::directs::Direct>,
    pub token_totals: ObservedTokenTotals,
    pub session_activity_unix_ms: std::collections::BTreeMap<String, u64>,
    pub command_failed_unix_ms: std::collections::BTreeMap<CommandId, u64>,
    pub editable_tasks: std::collections::BTreeMap<TicketId, Revision>,
    pub session_titles: std::collections::BTreeMap<String, String>,
    pub intent_session_activity: std::collections::BTreeMap<TicketId, String>,
    pub session_closures: Vec<SessionClosure>,
    pub session_models: std::collections::BTreeMap<CommandId, factory_protocol::models::ModelSelection>,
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
            anyhow::ensure!(root.is_absolute(), "Factory Git storage path must be absolute");
            let root = root.canonicalize()?;
            std::fs::File::open(&root)?.sync_all()?;
            tempfile::NamedTempFile::new_in(&root)?.as_file().sync_all()?;
            store.verify_git_root(&root)?;
            store.2 = Arc::new(root);
        }
        eprintln!("Factory Git storage (server filesystem): {}", store.2.display());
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
    fn mutate_current<T:Serialize>(&self,id:RequestId,operation:&str,body:&impl Serialize,
        current:impl FnOnce(&Transaction<'_>,bool)->Result<T>)->Result<T> {
        let fingerprint=mutation::fingerprint(operation,body)?;
        let mut db=self.0.get().map_err(|_|StoreError::Internal)?;
        let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        lock_request(&tx,id)?;
        let applied=structured_storage::request_receipt_applied(&tx,id,&fingerprint,None)?;
        if applied {
            // Admission already committed. Revalidate ownership and read the
            // current result in one snapshot, without taking workflow locks
            // against the scheduler advancing this same command's ticket.
            tx.commit()?;
            let snapshot=db.read_transaction()?;
            return current(&snapshot,true);
        }
        let response=current(&tx,false)?;
        structured_storage::insert_request_receipt(&tx,id,&fingerprint,
            &serde_json::to_value(&response)?,Some(std::any::type_name::<T>()))?;
        tx.commit()?;
        Ok(response)
    }

    fn mutate_with_legacy<T: Serialize + DeserializeOwned, B: Serialize>(
        &self, id: RequestId, operation: &str, body: &B, legacy: Option<&B>,
        change: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        self.mutate_guarded(id,operation,body,legacy, |_| Ok(()),change)
    }

    fn mutate_guarded<T: Serialize + DeserializeOwned, B: Serialize>(
        &self, id: RequestId, operation: &str, body: &B, legacy: Option<&B>,
        authorize: impl FnOnce(&Transaction<'_>) -> Result<()>,
        change: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let fingerprint_for = |body: &B| mutation::fingerprint(operation,body);
        let fingerprint = fingerprint_for(body)?;
        let legacy = legacy.map(fingerprint_for).transpose()?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        lock_request(&tx,id)?;
        let response=mutation::apply(
            ||authorize(&tx),
            ||structured_storage::load_request_receipt(&tx,id,&fingerprint,legacy.as_deref()),
            ||change(&tx),
            |response|structured_storage::insert_request_receipt(&tx,id,&fingerprint,
                &serde_json::to_value(response)?,Some(std::any::type_name::<T>())),
        )?;
        tx.commit()?;
        Ok(response)
    }

    pub fn create_project(&self, body: CreateProject) -> Result<Project> {
        self.mutate(body.request_id, "project.create", &body, |tx| {
            project_fields(&body.name, &body.repository, &body.base_branch)?;
            if let Some(logo) = &body.logo {
                logo.png_bytes().map_err(StoreError::Invalid)?;
            }
            let project = Project {
                logo: body.logo.clone(),
                runner_mapping: Some(ProjectRunnerMapping::Automatic),
                key: numbering::project_key(tx,&body.name,body.key.as_deref(),None)?,
                deleted: false,
                max_sessions: default_session_limit(),
                cross_project_logs: false,
                paused: false,
                runner_bindings: Default::default(),
                mirrors: Default::default(),
                setup: None,
                id: ProjectId::new(),
                revision: Revision(1),
                name: body.name.clone(),
                repository: body.repository.clone(),
                base_branch: body.base_branch.clone(),
                created_unix_ms: super::unix_ms(),
                profile: ExecutionProfile::default(),
            };
            relational::save_project(tx,&project)?;
            event(tx, "project.created", project.id.to_string(), &project)?;
            numbering::reserve_key(tx,project.id,&project.key)?;
            Ok(project)
        })
    }

    pub fn create_ticket(&self, body: CreateTicket) -> Result<Ticket> {
        self.mutate(body.request_id, "ticket.create", &body, |tx| {
            ticket_fields(
                &body.title,
                &body.description,
                &body.acceptance_criteria,
                body.priority,
            )?;
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
                [body.project_id.to_string()],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(StoreError::NotFound);
            }
            let now = super::unix_ms();
            let mut ticket = Ticket {
                state_changed_unix_ms: now,
                key: numbering::next_reference(tx,body.project_id)?,
                draft: false,
                files: vec![],
                execution_command: None,
                requested_session: None,
                requested_runner: None,
                session_prompt_request: None,
                routing_note: String::new(),
                intent_title: None,
                intent_title_requested_unix_ms: None,
                prompt: None,
                images: vec![],
                depends_on: vec![],
                id: TicketId::new(),
                project_id: body.project_id,
                revision: Revision(1),
                title: body.title.clone(),
                description: body.description.clone(),
                acceptance_criteria: body.acceptance_criteria.clone(),
                priority: body.priority,
                status: TicketState::Backlog,
                created_unix_ms: now,
                updated_unix_ms: now,
            };
            relational::save_ticket(tx,&mut ticket)?;
            event(tx, "ticket.created", ticket.id.to_string(), &ticket)?;
            Ok(ticket)
        })
    }

    pub fn update_project(&self, id: ProjectId, body: UpdateProject) -> Result<Project> {
        self.mutate(
            body.request_id,
            &format!("project.update/{id}"),
            &body,
            |tx| {
                tasks::require_no_publication_recovery(tx, id)?;
                let mut project=relational::load_project(tx,id)?;
                if project.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(project.revision));
                }
                if body.name.is_none() && body.repository.is_none() && body.base_branch.is_none() && body.key.is_none() && body.logo.is_none() && body.cross_project_logs.is_none() {
                    return Err(StoreError::Invalid("Project update is empty"));
                }
                if let Some(enabled) = body.cross_project_logs {
                    project.cross_project_logs = enabled;
                }
                if body
                    .repository
                    .as_ref()
                    .is_some_and(|v| v != &project.repository)
                    || body
                        .base_branch
                        .as_ref()
                        .is_some_and(|v| v != &project.base_branch)
                {
                    if releases::locked(tx, id)? { return Err(StoreError::WorkConflict); }
                    let has_streams: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM streams WHERE project_id=$1)",
                        [id.to_string()],
                        |r| r.get(0),
                    )?;
                    if has_streams {
                        return Err(StoreError::WorkConflict);
                    }
                }
                if let Some(v) = &body.name {
                    project.name = v.clone();
                }
                if let Some(change) = &body.logo {
                    if let Some(logo) = &change.image {
                        logo.png_bytes().map_err(StoreError::Invalid)?;
                    }
                    project.logo = change.image.clone();
                }
                if let Some(key) = &body.key {
                    if key.trim().is_empty() {return Err(StoreError::Invalid("Projektkürzel darf nicht leer sein"));}
                    let key=numbering::project_key(tx,&project.name,Some(key),Some(id))?;
                    if key!=project.key {
                        numbering::rename(tx,id,&key)?;
                        project.key=key;
                    }
                }
                if let Some(v) = &body.repository {
                    project.repository = v.clone();
                    if let Some(setup) = &mut project.setup {
                        setup.repository_source = v.clone();
                    }
                }
                if let Some(v) = &body.base_branch {
                    project.base_branch = v.clone();
                }
                if project.repository != "factory:managed" && !project.mirrors.is_empty() {
                    return Err(StoreError::WorkConflict);
                }
                project_fields(&project.name, &project.repository, &project.base_branch)?;
                project.revision.0 = project
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                relational::save_project(tx,&project)?;
                event(tx, "project.updated", id.to_string(), &project)?;
                Ok(project)
            },
        )
    }
    pub fn set_project_mirror(&self, id: ProjectId, body: SetProjectMirror) -> Result<Project> {
        self.set_project_mirror_inner(id, body, None)
    }
    pub(crate) fn set_verified_project_mirror(&self, id: ProjectId, body: SetProjectMirror, base: &str) -> Result<Project> {
        self.set_project_mirror_inner(id, body, Some(base))
    }
    pub(crate) fn mirror_checkout_base(&self, id: ProjectId) -> Result<String> {
        project_sync::confirmed_checkout_base(&*self.0.read().map_err(|_| StoreError::Internal)?
            .read_transaction().map_err(|_| StoreError::Internal)?, id)
    }
    fn set_project_mirror_inner(&self, id: ProjectId, body: SetProjectMirror, verified_base: Option<&str>) -> Result<Project> {
        self.mutate(body.request_id, &format!("project.mirror/{id}"), &body, |tx| {
            tasks::require_no_publication_recovery(tx, id)?;
            let mut project=relational::load_project(tx,id)?;
            if project.revision != body.expected_revision {
                return Err(StoreError::RevisionConflict(project.revision));
            }
            if let Some(base) = verified_base {
                if project_sync::confirmed_checkout_base(tx, id)? != base {
                    return Err(StoreError::Invalid("Der Factory-Stand hat sich geändert. Arbeitskopie erneut prüfen."));
                }
            }
            update_mirror(&mut project, &body)?;
            project.revision.0 += 1;
            relational::save_project(tx,&project)?;
            event(tx, "project.mirror", id.to_string(), &project)?;
            Ok(project)
        })
    }

    pub fn update_ticket(&self, id: TicketId, body: UpdateTicket) -> Result<Ticket> {
        self.mutate(
            body.request_id,
            &format!("ticket.update/{id}"),
            &body,
            |tx| {
                let mut ticket=relational::load_visible_ticket(tx,id)?;
                if let Some(state)=body.status {
                    if state!=ticket.status && state!=TicketState::Cancelled {
                        return Err(StoreError::Invalid("Intent-Zustand nur über eine fachliche Aktion ändern"));
                    }
                    if state==TicketState::Cancelled && !ticket.status.permits("cancel") {
                        return Err(StoreError::WorkConflict);
                    }
                }
                if ticket.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(ticket.revision));
                }
                let cancelling = body.status == Some(TicketState::Cancelled) && ticket.status != TicketState::Cancelled;
                if cancelling {
                    tasks::require_no_publication_recovery(tx, ticket.project_id)?;
                    draft_resets::require_not_resetting(tx, id)?;
                    if ticket.status.completed() {
                        return Err(StoreError::WorkConflict);
                    }
                    ticket.draft = false;
                    ticket.routing_note = "Vom Benutzer abgebrochen".into();
                }
                if body.status.is_some_and(|s|matches!(s.lifecycle(),TicketState::Validating|TicketState::ReworkQueued))
                    || (matches!(ticket.status.lifecycle(), TicketState::Validating | TicketState::ReworkQueued)
                        && body.status != Some(TicketState::Cancelled))
                {
                    return Err(StoreError::Invalid("Ticket validation is managed by the Reviewer"));
                }
                ticket.revision.0 = ticket
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                if body.title.is_none()
                    && body.description.is_none()
                    && body.acceptance_criteria.is_none()
                    && body.priority.is_none()
                    && body.status.is_none()
                {
                    return Err(StoreError::Invalid("Ticket update is empty"));
                }
                if let Some(value) = &body.title {
                    ticket.title = value.clone();
                }
                if let Some(value) = &body.description {
                    ticket.description = value.clone();
                }
                if let Some(value) = &body.acceptance_criteria {
                    ticket.acceptance_criteria = value.clone();
                }
                if let Some(value) = body.priority {
                    ticket.priority = value;
                }
                if let Some(value) = body.status {
                    ticket.status = value;
                }
                ticket_fields(
                    &ticket.title,
                    &ticket.description,
                    &ticket.acceptance_criteria,
                    ticket.priority,
                )?;
                ticket.updated_unix_ms = super::unix_ms();
                let changed=relational::update_ticket_header(tx,&mut ticket,body.expected_revision)?;
                if changed != 1 {
                    return Err(StoreError::Internal);
                }
                // Persist the terminal state before closing native questions:
                // their synchronous observers must not revive this Intent or
                // advance its optimistic revision during cancellation.
                if cancelling {tasks::stop_deleted_intent(tx,&ticket)?;}
                event(tx, "ticket.updated", id.to_string(), &ticket)?;
                Ok(ticket)
            },
        )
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

    pub fn runner_snapshot(&self, runner: RunnerId) -> Result<(Vec<Project>, Vec<Workstream>, Vec<RunnerCommand>)> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let projects=relational::query_projects(&tx,"WHERE NOT p.deleted AND (
            EXISTS(SELECT 1 FROM streams s WHERE s.project_id=p.id AND s.runner_id=$1)
            OR EXISTS(SELECT 1 FROM project_runner_bindings r WHERE r.project_id=p.id AND r.runner_id=$1)
            OR EXISTS(SELECT 1 FROM project_setups s WHERE s.project_id=p.id AND s.runner_id=$1))
            ORDER BY p.rowid",[runner.to_string()])?;
        let streams=relational::query_streams(&tx,"WHERE s.runner_id=$1 ORDER BY s.rowid,s.id",[runner.to_string()])?;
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
        let commands = command_storage::presence(
            &tx,
            "WITH agents AS (
                SELECT c.id,c.rowid,COALESCE(a.continuation_root,c.id) AS root,
                    MAX(c.rowid) OVER(PARTITION BY COALESCE(a.continuation_root,c.id)) AS latest
                FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
                WHERE c.runner_id=$1 AND c.kind='run_agent'
             ), workspaces AS (
                SELECT c.id,c.rowid,MAX(c.rowid) OVER(PARTITION BY c.stream_id) AS latest
                FROM commands c
                WHERE c.runner_id=$1 AND c.kind='prepare_workspace' AND c.state='succeeded'
             ), candidates AS (
                SELECT id,rowid FROM agents a
                WHERE (rowid=latest OR rowid IS NULL)
                    AND NOT EXISTS(SELECT 1 FROM session_closures sc WHERE sc.root_command_id=a.root)
                UNION ALL
                SELECT id,rowid FROM workspaces WHERE rowid=latest OR rowid IS NULL
             ) SELECT id FROM candidates ORDER BY rowid NULLS FIRST",
            [runner.to_string()],
        )?;
        tx.commit()?;
        Ok(commands)
    }

    pub fn events(&self, after: u64, limit: u32) -> Result<EventPage> {
        self.read_events(after, limit, false)
    }

    pub(crate) fn health_probe(&self) -> Result<()> {
        let mut timing = DbTiming::new("health");
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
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
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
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
        Self { operation, started: std::time::Instant::now(), acquired: None }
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
            eprintln!("factory_db_timing operation={} pool_wait_ms={} work_ms={}",
                self.operation, acquired.duration_since(self.started).as_millis(),
                finished.duration_since(acquired).as_millis());
        }
    }
}
mod models;
mod google_usage;
pub use models::enable_factory_claude_agent;
mod mcp;
mod remote_mcp;
mod skills;
mod factory_skills;

mod archive;
mod archive_observations;
mod prepared_intents;
mod archive_stream;
mod session_navigation;
mod conversation_order;
mod subagent_assets;
mod archive_blobs;
mod archive_state_storage;
mod catalog_storage;
mod structured_storage;
mod workflow_storage;
mod checkpoints;
mod compaction;
mod command_storage;
mod controls;
mod desktop;
mod desktop_reads;
mod read_observations;
mod integration_observations;
pub use desktop_reads::DesktopRead;
mod relational;
mod harness_storage;
mod question_answers;
mod question_payloads;
mod draft_resets;
mod devices;
mod excerpts;
mod knowledge;
mod memory;
mod push;
mod delivery;
mod question_orchestrator;
mod questions;
mod reviews;
mod review_storage;
mod routing;
mod runner_work;
mod runner_identities;
mod scheduler;
mod scheduler_policy;
#[path = "store/project_sync.rs"]
pub(crate) mod project_sync;
mod git_tags;
mod project_integrations;
mod release_returns;
pub mod factory_merger;
pub mod factory_orchestrator;
mod factory_engineer;
mod git_journal;
mod project_merger;
mod sync_targets;
mod chat_checkout_sync;
mod checkout_repairs;
mod sync_worker;
mod project_sync_storage;
mod validation;
mod sessions;
mod directs;
mod session_options;
mod manual_sessions;
mod agent_handoff;
mod session_prompt_queue;
mod intent_inputs;
mod merger;
mod main_delivery;
mod setup;
mod supervisor;
mod supervisor_policy;
mod tasks;
mod intent_actions;
mod intent_state;
mod legacy_completion;
pub use legacy_completion::LegacyCompletionProof;
mod task_history;
mod numbering;
mod termination;
mod input_purges;
mod token_budgets;
mod usage;
mod usage_totals;
mod statistics;
mod statistics_native;
mod snapshots;
pub(crate) mod work;
mod workspace_recovery;

// A receipt does not yet exist at first admission. Fence that request identity
// only; READ COMMITTED then sees the winning receipt after a concurrent replay.
fn lock_request(tx:&Transaction<'_>,id:RequestId)->Result<()> {
    tx.query_row("SELECT pg_advisory_xact_lock(hashtextextended($1,74320197))",
        [id.to_string()],|_|Ok(()))?;
    Ok(())
}

fn append_event(tx: &Connection, kind: &str, id: &str, payload: &impl Serialize) -> Result<u64> {
    structured_storage::insert_event(tx, kind, id, &serde_json::to_value(payload)?)
}
fn event(tx: &Transaction<'_>, kind: &str, id: String, payload: &impl Serialize) -> Result<()> {
    let payload=serde_json::to_value(payload)?;
    structured_storage::insert_event(tx,kind,&id,&payload)?;
    tx.wake_events_on_commit();
    // Workstream/command events already carry their execution owner. Other
    // command inputs (answers, compaction, steering) identify the command.
    // This closes the old timer-only wakeup gap without polling or waking
    // unrelated runners for a session-local input.
    if matches!(kind,"stream.control.retry"|"question.updated")
        || kind=="session.compaction" && payload["state"]=="requested" {
        if let Some(runner)=payload["runner_id"].as_str().and_then(|id|id.parse().ok()) {
            if let Some(command)=payload["command_id"].as_str().and_then(|id|id.parse().ok()) {
                tx.wake_command_on_commit(runner,command);
            } else {tx.wake_runner_on_commit(runner);}
        } else if let Some(command)=payload["command_id"].as_str() {
            let owner:Option<(String,String)>=tx.query_row("SELECT c.runner_id,COALESCE(a.continuation_root,c.id)
                FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id WHERE c.id=$1",
                [command],|row|Ok((row.get(0)?,row.get(1)?))).optional()?;
            if let Some((runner,root))=owner {
                tx.wake_command_on_commit(runner.parse().map_err(|_|StoreError::Internal)?,
                    root.parse().map_err(|_|StoreError::Internal)?);
            }
        }
    }
    if crate::sync_work::project_event(kind) {
        tx.wake_sync_on_commit();
    }
    if matches!(kind, "project.updated" | "project.paused" | "project.deleted" | "project.session_limit" | "models.factory_changed" | "models.project_changed") {
        tx.wake_all_on_commit();
    }
    Ok(())
}

impl Store {
    pub fn events_changed(&self) -> &tokio::sync::Notify { &self.0.work_wakeups.events }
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
        return Err(StoreError::Invalid("Local mirrors require a Factory-managed project"));
    }
    if mirror.path.is_empty() {
        project.mirrors.remove(&mirror.runner_id);
        return Ok(());
    }
    if mirror.path.len() > 4096
        || mirror.path.chars().any(char::is_control)
        || !work::absolute_runner_path(&mirror.path)
    {
        return Err(StoreError::Invalid("Mirror path must be absolute on its runner"));
    }
    project.mirrors.insert(mirror.runner_id, ProjectMirror { path: mirror.path.clone() });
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
mod project_agents;
mod chat_tools;
mod chat_admin;
mod mutation;
