//! PostgreSQL writes, request deduplication and event creation share one transaction.
use factory_core::*;
use factory_protocol::*;
use crate::database::{self as pg, params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{de::DeserializeOwned, Serialize};
pub(crate) mod releases;
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::Arc,
};

#[derive(Debug)]
pub enum StoreError {
    Invalid(&'static str),
    NotFound,
    RequestConflict,
    RevisionConflict(Revision),
    Internal,
    WorkConflict,
}
type Result<T> = std::result::Result<T, StoreError>;
pub const SCHEMA_VERSION: u32 = 70;
impl From<pg::Error> for StoreError {
    fn from(_: pg::Error) -> Self {
        Self::Internal
    }
}
impl From<serde_json::Error> for StoreError {
    fn from(_: serde_json::Error) -> Self {
        Self::Internal
    }
}

#[derive(Clone)]
pub struct Store(Arc<pg::Pool>, Arc<tokio::sync::Notify>, Arc<std::path::PathBuf>, Arc<std::path::PathBuf>);

pub struct DurableSnapshot {
    pub intent_archive: Option<std::collections::BTreeMap<ProjectId, IntentArchiveSummary>>,
    pub intent_archive_context: Vec<Ticket>,
    pub project_sync: std::collections::BTreeMap<ProjectId, factory_protocol::project_sync::State>,
    pub(crate) project_sync_overview: project_sync::Overview,
    pub release_failures: Vec<factory_protocol::releases::FailureNotice>,
    pub intent_routing_commands: std::collections::BTreeMap<TicketId, CommandId>,
    pub manual_sessions: Vec<CommandId>,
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
        Self::initialize(path, Connection::open(path)?)
    }

    #[doc(hidden)]
    pub fn open_test(path: &Path) -> anyhow::Result<Self> {
        Self::initialize(path, Connection::open_test(path)?)
    }

    fn initialize(path: &Path, mut db: Connection) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let initialized: bool = tx.query_row(
            "SELECT to_regclass('factory_schema') IS NOT NULL", [], |row| row.get(0))?;
        if !initialized {
            tx.execute_batch(include_str!("../postgres/001_initial.sql"))?;
        }
        let mut version: u32 = tx.query_row("SELECT version FROM factory_schema", [], |row| row.get(0))?;
        if version == 60 {
            tx.execute_batch(include_str!("../postgres/061_read_indexes.sql"))?;
            version = 61;
        }
        if version == 61 {
            tx.execute_batch(include_str!("../postgres/062_scheduler_indexes.sql"))?;
            version = 62;
        }
        if version == 62 {
            tx.execute_batch(include_str!("../postgres/063_snapshot_metadata.sql"))?;
            version = 63;
        }
        if version == 63 {
            tx.execute_batch(include_str!("../postgres/064_snapshot_reads.sql"))?;
            version = 64;
        }
        if version == 64 {
            tx.execute_batch(include_str!("../postgres/065_idle_memory_index.sql"))?;
            version = 65;
        }
        if version == 65 {
            tx.execute_batch(include_str!("../postgres/066_input_purges.sql"))?;
            version = 66;
        }
        if version == 66 {
            tx.execute_batch(include_str!("../postgres/067_intent_titles.sql"))?;
            version = 67;
        }
        if version == 67 {
            tx.execute_batch(include_str!("../postgres/068_intent_archive.sql"))?;
            version = 68;
        }
        if version == 68 {
            tx.execute_batch(include_str!("../postgres/069_archive_unicode.sql"))?;
            version = 69;
        }
        if version == 69 {
            tx.execute_batch(include_str!("../postgres/070_hot_path_metadata.sql"))?;
            version = 70;
        }
        anyhow::ensure!(version == SCHEMA_VERSION, "unsupported Factory database schema version");
        releases::fail_active(&tx, None)
            .map_err(|error| anyhow::anyhow!("Could not recover interrupted releases: {error:?}"))?;
        tx.commit()?;
        let pool = pg::Pool::new(db)?;
        let mut push_path = path.as_os_str().to_os_string();
        push_path.push(".android-push.json");
        let mut sync_path = path.as_os_str().to_os_string();
        sync_path.push(".project-sync");
        Ok(Self(Arc::new(pool), Arc::new(tokio::sync::Notify::new()), Arc::new(push_path.into()), Arc::new(sync_path.into())))
    }

    fn mutate<T: Serialize + DeserializeOwned>(
        &self,
        id: RequestId,
        operation: &str,
        body: &impl Serialize,
        change: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let mut hash = Sha256::new();
        hash.update(operation.as_bytes());
        hash.update([0]);
        hash.update(serde_json::to_vec(body)?);
        let fingerprint = format!("{:x}", hash.finalize());
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous: Option<(String, String)> = tx
            .query_row(
                "SELECT fingerprint, response FROM requests WHERE id=$1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((original, response)) = previous {
            if original != fingerprint {
                return Err(StoreError::RequestConflict);
            }
            return Ok(serde_json::from_str(&response)?);
        }
        let response = change(&tx)?;
        tx.execute(
            "INSERT INTO requests(id,fingerprint,response) VALUES($1,$2,$3)",
            params![
                id.to_string(),
                fingerprint,
                serde_json::to_string(&response)?
            ],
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
            let mut project = Project {
                logo: body.logo.clone(),
                runner_mapping: None,
                key: numbering::project_key(tx,&body.name,body.key.as_deref(),None)?,
                deleted: false,
                max_sessions: default_session_limit(),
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
            if let Some(mapping) = body.runner_mapping {
                scheduler::map_project_runner(tx, &mut project, mapping)?;
            }
            tx.execute(
                "INSERT INTO projects(id,data) VALUES($1,$2)",
                params![project.id.to_string(), serde_json::to_string(&project)?],
            )?;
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
            let ticket = Ticket {
                key: numbering::next_reference(tx,body.project_id)?,
                draft: false,
                files: vec![],
                execution_command: None,
                requested_session: None,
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
            tx.execute(
                "INSERT INTO tickets(id,project_id,revision,data) VALUES($1,$2,$3,$4)",
                params![
                    ticket.id.to_string(),
                    ticket.project_id.to_string(),
                    1,
                    serde_json::to_string(&ticket)?
                ],
            )?;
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
                if releases::locked(tx, id)? { return Err(StoreError::WorkConflict); }
                let data: Option<String> = tx
                    .query_row(
                        "SELECT data FROM active_projects WHERE id=$1",
                        [id.to_string()],
                        |r| r.get(0),
                    )
                    .optional()?;
                let mut project: Project =
                    serde_json::from_str(&data.ok_or(StoreError::NotFound)?)?;
                if project.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(project.revision));
                }
                if body.name.is_none() && body.repository.is_none() && body.base_branch.is_none() && body.key.is_none() && body.runner_mapping.is_none() && body.logo.is_none() {
                    return Err(StoreError::Invalid("Project update is empty"));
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
                if let Some(mapping) = body.runner_mapping {
                    scheduler::map_project_runner(tx, &mut project, mapping)?;
                }
                project.revision.0 = project
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                tx.execute(
                    "UPDATE projects SET data=$1 WHERE id=$2",
                    params![serde_json::to_string(&project)?, id.to_string()],
                )?;
                event(tx, "project.updated", id.to_string(), &project)?;
                Ok(project)
            },
        )
    }
    pub fn set_project_mirror(&self, id: ProjectId, body: SetProjectMirror) -> Result<Project> {
        self.mutate(body.request_id, &format!("project.mirror/{id}"), &body, |tx| {
            tasks::require_no_publication_recovery(tx, id)?;
            let data: Option<String> = tx.query_row(
                "SELECT data FROM active_projects WHERE id=$1",
                [id.to_string()],
                |row| row.get(0),
            ).optional()?;
            let mut project: Project = serde_json::from_str(&data.ok_or(StoreError::NotFound)?)?;
            if project.revision != body.expected_revision {
                return Err(StoreError::RevisionConflict(project.revision));
            }
            update_mirror(&mut project, &body)?;
            project.revision.0 += 1;
            tx.execute(
                "UPDATE projects SET data=$1 WHERE id=$2",
                params![serde_json::to_string(&project)?, id.to_string()],
            )?;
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
                let data: Option<String> = tx
                    .query_row(
                        "SELECT t.data FROM tickets t WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                        [id.to_string()],
                        |r| r.get(0),
                    )
                    .optional()?;
                let mut ticket: Ticket = serde_json::from_str(&data.ok_or(StoreError::NotFound)?)?;
                if ticket.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(ticket.revision));
                }
                let cancelling = body.status == Some(TicketState::Cancelled) && ticket.status != TicketState::Cancelled;
                if cancelling {
                    tasks::require_no_publication_recovery(tx, ticket.project_id)?;
                    draft_resets::require_not_resetting(tx, id)?;
                    if ticket.status == TicketState::Done {
                        return Err(StoreError::WorkConflict);
                    }
                    ticket.draft = false;
                    ticket.routing_note = "Vom Benutzer abgebrochen".into();
                    tasks::stop_deleted_intent(tx, &ticket)?;
                }
                if body.status == Some(TicketState::Done) && ticket.status == TicketState::Blocked {
                    draft_resets::require_not_resetting(tx, id)?;
                    tasks::require_no_publication_recovery(tx, ticket.project_id)?;
                    if let Some(command) = ticket.execution_command {
                        let busy: bool = tx.query_row(
                            "SELECT EXISTS(SELECT 1 FROM commands active JOIN commands old ON old.stream_id=active.stream_id
                              WHERE old.id=$1 AND active.state IN ('pending','accepted'))",
                            [command.to_string()], |row| row.get(0),
                        )?;
                        if busy { return Err(StoreError::WorkConflict); }
                    }
                    ticket.routing_note = "Vom Benutzer als bereits umgesetzt bestätigt".into();
                }
                if matches!(body.status, Some(TicketState::Validating | TicketState::ReworkQueued))
                    || (matches!(ticket.status, TicketState::Validating | TicketState::ReworkQueued)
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
                let changed = tx.execute(
                    "UPDATE tickets SET revision=$1,data=$2 WHERE id=$3 AND revision=$4",
                    params![
                        ticket.revision.0,
                        serde_json::to_string(&ticket)?,
                        id.to_string(),
                        body.expected_revision.0
                    ],
                )?;
                if changed != 1 {
                    return Err(StoreError::Internal);
                }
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
        let mut projects: Vec<Project> = records(&tx, "SELECT data FROM active_projects ORDER BY rowid NULLS FIRST")?;
        let mut statement = tx.prepare("SELECT data FROM streams WHERE data::jsonb->>'runner_id'=$1 ORDER BY rowid NULLS FIRST")?;
        let streams: Vec<Workstream> = statement.query_map([runner.to_string()], |r| r.get::<_, String>(0))?
            .map(|r| Ok(serde_json::from_str(&r?)?)).collect::<Result<_>>()?;
        let mut statement = tx.prepare("SELECT data FROM commands WHERE runner_id=$1 ORDER BY rowid NULLS FIRST")?;
        let commands = statement.query_map([runner.to_string()], |r| r.get::<_, String>(0))?
            .map(|r| Ok(serde_json::from_str(&r?)?)).collect::<Result<Vec<RunnerCommand>>>()?;
        projects.retain(|p| streams.iter().any(|s| s.project_id == p.id)
            || p.runner_bindings.contains_key(&runner)
            || p.setup.as_ref().is_some_and(|setup| setup.runner_id == runner));
        tx.commit()?;
        Ok((projects, streams, commands))
    }

    fn snapshot_with_usage(&self, include_usage: bool, paged_intents: bool) -> Result<DurableSnapshot> {
        let mut timing = DbTiming::new(if include_usage { "desktop_snapshot" } else { "snapshot" });
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        timing.acquired();
        let tx = db.read_transaction()?;
        let cursor = tx.query_row("SELECT COALESCE(MAX(sequence),0) FROM events", [], |r| {
            r.get(0)
        })?;
        let projects = records(&tx, "SELECT data FROM active_projects ORDER BY rowid NULLS FIRST")?;
        let (tickets, intent_archive_context, intent_archive) = if paged_intents {
            let (tickets, context, summary) = snapshots::paged_intent_tickets(&tx)?;
            (tickets, context, Some(summary))
        } else {
            (records(&tx, if include_usage { snapshots::TICKETS } else {
                "SELECT t.data FROM tickets t WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id) ORDER BY t.rowid NULLS FIRST"
            })?, Vec::new(), None)
        };
        let intent_problems = desktop::intent_problems(&tx)?;
        let draft_resets = records(&tx, "SELECT data FROM draft_resets WHERE completed=0 ORDER BY rowid NULLS FIRST")?;
        let mut editable_tasks = std::collections::BTreeMap::new();
        for ticket in &tickets {
            if tasks::editable(&tx, ticket)? {
                editable_tasks.insert(ticket.id, ticket.revision);
            }
        }
        let streams = records(&tx, "SELECT data FROM streams ORDER BY rowid NULLS FIRST")?;
        let commands: Vec<RunnerCommand> =
            records(&tx, if include_usage { snapshots::COMMANDS } else {
                "SELECT data FROM commands ORDER BY rowid NULLS FIRST"
            })?;
        let questions = records(&tx, "SELECT data FROM questions ORDER BY rowid NULLS FIRST")?;
        let controls = records(&tx, "SELECT data FROM controls ORDER BY rowid NULLS FIRST")?;
        let scheduler_policies =
            records(&tx, "SELECT data FROM scheduler_policies ORDER BY rowid NULLS FIRST")?;
        let token_budgets = records(&tx, "SELECT data FROM token_budgets ORDER BY rowid NULLS FIRST")?;
        let session_closures = records(&tx, "SELECT data FROM session_closures ORDER BY rowid NULLS FIRST")?;
        let compactions = records(&tx, "SELECT data FROM compactions ORDER BY rowid NULLS FIRST")?;
        let runtime_terminations =
            records(&tx, "SELECT data FROM runtime_terminations ORDER BY rowid NULLS FIRST")?;
        let session_titles = {
            let mut stmt=tx.prepare("SELECT e.snapshot_metadata->>'session_id',e.snapshot_metadata->>'session_title' FROM excerpts e JOIN commands c ON c.id=e.command_id WHERE jsonb_typeof(e.snapshot_metadata->'session_title')='string' ORDER BY (c.desktop_metadata->>'created_unix_ms')::bigint NULLS FIRST,(e.snapshot_metadata->>'captured_unix_ms')::bigint NULLS FIRST")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut titles = std::collections::BTreeMap::new();
            for row in rows {
                let (id, title) = row?;
                if !title.trim().is_empty() {
                    titles.insert(id, title);
                }
            }
            titles
        };
        let session_activity_unix_ms = {
            let mut statement=tx.prepare(
                "SELECT c.id,MAX(e.created_unix_ms) FROM commands c JOIN events e ON e.aggregate_id=c.id AND e.kind IN ('command.created','command.updated') GROUP BY c.id
                 UNION ALL
                 SELECT q.command_id,MAX(e.created_unix_ms) FROM questions q JOIN events e ON e.aggregate_id=q.id AND e.kind IN ('question.created','question.updated') GROUP BY q.command_id")?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?))
            })?;
            let mut by_command = std::collections::BTreeMap::<String, u64>::new();
            for row in rows {
                let (id, time) = row?;
                by_command
                    .entry(id)
                    .and_modify(|value| *value = (*value).max(time))
                    .or_insert(time);
            }
            let mut activity = std::collections::BTreeMap::<String, u64>::new();
            for command in commands.iter().filter(|c| c.kind == CommandKind::RunAgent) {
                let time = by_command
                    .get(&command.id.to_string())
                    .copied()
                    .unwrap_or(command.created_unix_ms)
                    .max(command.created_unix_ms);
                activity
                    .entry(command.session_id())
                    .and_modify(|value| *value = (*value).max(time))
                    .or_insert(time);
            }
            activity
        };
        let command_failed_unix_ms = {
            let mut stmt = tx.prepare(
                "SELECT c.id,MIN(e.created_unix_ms) FROM commands c
                 JOIN events e ON e.aggregate_id=c.id AND e.kind='command.updated'
                  WHERE c.state='failed' AND e.snapshot_metadata->>'state'='failed'
                 GROUP BY c.id",
            )?;
            let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))?;
            let mut failed = std::collections::BTreeMap::new();
            for row in rows {
                let (id, time) = row?;
                failed.insert(id.parse().map_err(|_| StoreError::Internal)?, time);
            }
            failed
        };
        let token_totals = if include_usage {
            usage::observed_token_totals(&tx, &commands)?
        } else {
            ObservedTokenTotals::default()
        };
        let intent_session_activity = if include_usage {
            let current = paged_intents.then(|| tickets.iter().map(|t| t.id).collect::<Vec<_>>());
            excerpts::intent_activity(&tx, current.as_deref())?
        } else {
            Default::default()
        };
        let directs = directs::list(&tx, None)?;
        let intent_routing_commands = {
            let mut stmt = tx.prepare("SELECT r.ticket_id,((r.data)::jsonb #>> ARRAY['command'])
                FROM task_routing r JOIN tickets t ON t.id=r.ticket_id
                WHERE (((r.data)::jsonb #>> ARRAY['resolved'])::boolean::integer)=0
                AND ((r.data)::jsonb #>> ARRAY['input']) NOT LIKE 'title-only:%'
                AND ((t.data)::jsonb #>> ARRAY['status']) IN ('backlog','ready')
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.map(|row| {
                let (ticket, command) = row?;
                Ok((ticket.parse().map_err(|_| StoreError::Internal)?,
                    command.parse().map_err(|_| StoreError::Internal)?))
            }).collect::<Result<_>>()?
        };
        let manual_sessions = manual_sessions::list(&tx)?;
        let deferred_manual_turns = manual_sessions::deferred_turns(&tx)?;
        let release_failures = releases::failure_notices(&tx)?;
        let project_sync = project_sync::states(&tx)?;
        let project_sync_overview = project_sync::Overview::load(&tx, project_sync.clone(), crate::unix_ms())?;
        tx.commit()?;
        Ok(DurableSnapshot {
            intent_archive,
            intent_archive_context,
            project_sync,
            project_sync_overview,
            release_failures,
            intent_routing_commands,
            manual_sessions,
            deferred_manual_turns,
            draft_resets,
            intent_problems,
            directs,
            token_totals,
            session_activity_unix_ms,
            command_failed_unix_ms,
            editable_tasks,
            session_titles,
            intent_session_activity,
            session_closures,
            compactions,
            runtime_terminations,
            token_budgets,
            scheduler_policies,
            projects,
            tickets,
            cursor,
            streams,
            commands,
            questions,
            controls,
        })
    }

    pub fn events(&self, after: u64, limit: u32) -> Result<EventPage> {
        self.read_events(after, limit, false)
    }

    pub(crate) fn health_probe(&self) -> Result<()> {
        let mut timing = DbTiming::new("health");
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        timing.acquired();
        let _: u32 = db.query_row("SELECT version FROM factory_schema", [], |row| row.get(0))?;
        Ok(())
    }

    fn read_events(&self, after: u64, limit: u32, health: bool) -> Result<EventPage> {
        if after > i64::MAX as u64 || !(1..=500).contains(&limit) {
            return Err(StoreError::Invalid("Invalid event cursor or limit"));
        }
        let mut timing = health.then(|| DbTiming::new("health"));
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        if let Some(timing) = &mut timing {
            timing.acquired();
        }
        let mut stmt = db.prepare("SELECT sequence,kind,aggregate_id,created_unix_ms,payload FROM events WHERE sequence>$1 ORDER BY sequence NULLS FIRST LIMIT $2")?;
        let rows = stmt.query_map(params![after, limit], |r| {
            Ok((
                r.get::<_, u64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, u64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut events = Vec::new();
        for row in rows {
            let (sequence, kind, aggregate_id, created_unix_ms, payload) = row?;
            events.push(FactoryEvent {
                sequence,
                kind,
                aggregate_id,
                created_unix_ms,
                payload: serde_json::from_str(&payload)?,
            });
        }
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
mod mcp;
mod remote_mcp;
mod skills;
mod factory_skills;

mod archive;
mod archive_blobs;
mod checkpoints;
mod compaction;
mod controls;
mod desktop;
mod draft_resets;
mod devices;
mod excerpts;
mod knowledge;
mod memory;
mod push;
mod android_push;
mod delivery;
mod question_orchestrator;
mod questions;
mod reviews;
mod routing;
mod runner_restart;
mod scheduler;
#[path = "store/project_sync.rs"]
pub(crate) mod project_sync;
mod validation;
mod sessions;
mod directs;
mod manual_sessions;
mod agent_handoff;
mod session_prompt_queue;
mod merger;
mod setup;
mod supervisor;
mod tasks;
mod intent_actions;
mod task_history;
mod numbering;
mod termination;
mod input_purges;
mod token_budgets;
mod usage;
mod snapshots;
mod work;
mod workspace_recovery;

fn records<T: DeserializeOwned>(tx: &Transaction<'_>, sql: &str) -> Result<Vec<T>> {
    let mut stmt = tx.prepare(sql)?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut result = Vec::new();
    for row in rows {
        result.push(serde_json::from_str(&row?)?);
    }
    Ok(result)
}
fn append_event(tx: &Connection, kind: &str, id: &str, payload: &impl Serialize) -> Result<u64> {
    tx.query_row(
        "INSERT INTO events(kind,aggregate_id,created_unix_ms,payload) VALUES($1,$2,$3,$4) RETURNING sequence",
        params![kind, id, super::unix_ms(), serde_json::to_string(payload)?],
        |row| row.get(0),
    ).map_err(StoreError::from)
}
fn event(tx: &Transaction<'_>, kind: &str, id: String, payload: &impl Serialize) -> Result<()> {
    let sequence = append_event(tx, kind, &id, payload)?;
    if matches!(
        kind,
        "question.created" | "question.updated" | "scheduler.blocked" | INTENT_ATTENTION_EVENT
    ) {
        desktop::record_notification(tx, sequence, kind, &id, &serde_json::to_value(payload)?)?;
    }
    Ok(())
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
