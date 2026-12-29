use super::*;

const SYNC_CONFLICT_NOTE: &str = "Ein Gitkonflikt in der Projektsynchronisierung verhindert einen gemeinsamen Ausgangsstand für neue Aufträge.";

fn synchronization_blocker(
    sync: &factory_protocol::project_sync::State,
    capacity_full: bool,
) -> (TicketState, String) {
    if sync.head.is_none() && !sync.conflict.is_empty() {
        return (
            TicketState::SourceGitConflict,
            format!(
                "{}; betroffene Git-Stände: {}.",
                SYNC_CONFLICT_NOTE.trim_end_matches('.'),
                sync.conflict.join(", ")
            ),
        );
    }
    if !sync.blocked.is_empty() {
        return (
            TicketState::SourceUnavailable,
            format!(
                "Die Projektsynchronisierung meldet: {}",
                sync.blocked
                    .iter()
                    .map(|(runner, cause)| format!("{runner}: {cause}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        );
    }
    if capacity_full {
        return (
            TicketState::WaitingCapacity,
            TicketState::WaitingCapacity.explanation(true).into(),
        );
    }
    (TicketState::WaitingSynchronization,
        "Die Runner synchronisieren den Projektstand; die Factory startet den Intent automatisch, sobald eine aktuelle Projektkopie bereitsteht.".into())
}

fn assignment_blocker(
    sync: Option<&factory_protocol::project_sync::State>,
    any_runner: bool,
    capacity_full: bool,
) -> (TicketState, String) {
    if let Some(sync) = sync {
        if any_runner || sync.head.is_none() || !sync.conflict.is_empty() {
            return synchronization_blocker(sync, capacity_full);
        }
    }
    (TicketState::WaitingRunner,
        "Wartet auf einen verfügbaren Ausführungsrunner; die Factory startet den Intent automatisch.".into())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/scheduler/support/stateless_no_intents_waits_for_an_execution_runner_with_or_without_project_sync.rs"));
use std::collections::{BTreeMap, BTreeSet};
mod capacity;
mod logic;
mod tick;
pub(super) use capacity::capacity_available;
use capacity::*;

// Follow only the proposed dependency closure. UNION (not UNION ALL) also
// terminates for an already-corrupt cycle without loading historical inputs.
const DEPENDENCY_CHECK_SQL: &str = "WITH RECURSIVE reachable(id) AS (
    SELECT unnest($1::text[]) COLLATE \"C\"
    UNION
    SELECT d.dependency_id FROM reachable r JOIN tickets t ON t.id=r.id
        JOIN ticket_dependencies d ON d.ticket_id=t.id
        WHERE t.project_id=$2 AND t.id<>$3
    )
    SELECT EXISTS(SELECT 1 FROM reachable WHERE id=$3) AS cycle,
        EXISTS(SELECT 1 FROM reachable r LEFT JOIN tickets t ON t.id=r.id
            WHERE t.id IS NULL OR t.project_id<>$2) AS foreign_dependency";

const DEPENDENCIES_READY_SQL: &str = "NOT EXISTS(
    SELECT 1 FROM ticket_dependencies d LEFT JOIN tickets dependency ON dependency.id=d.dependency_id
    WHERE d.ticket_id=t.id AND (dependency.id IS NULL OR dependency.project_id<>t.project_id OR factory_intent_lifecycle(dependency.status)<>'done'))";
const WORK_PAGE_SIZE: usize = 32;

#[derive(Clone, Debug)]
struct ReadyIntent {
    id: TicketId,
    ordinary: bool,
    inverse_priority: i32,
    created_ms: u64,
    assigned: bool,
}

fn ready_page_sql() -> String {
    format!("SELECT t.id,NOT (t.id=ANY($2::text[])) AS ordinary,-t.priority AS inverse_priority,t.created_ms,
        EXISTS(SELECT 1 FROM stream_tickets st WHERE st.ticket_id=t.id) AS assigned
        FROM tickets t WHERE t.project_id=$1 AND NOT t.draft AND factory_intent_lifecycle(t.status) IN ('backlog','ready')
            AND {DEPENDENCIES_READY_SQL}
            AND (($8::boolean AND NOT EXISTS(SELECT 1 FROM stream_tickets st WHERE st.ticket_id=t.id))
                OR (t.execution_command IS NULL AND t.requested_session IS NOT NULL AND t.session_prompt_request IS NOT NULL))
            AND ($3::boolean IS NULL OR (NOT (t.id=ANY($2::text[])),-t.priority,t.created_ms,t.id)
                >($3::boolean,$4::smallint,$5::bigint,$6::text))
        ORDER BY ordinary,inverse_priority,t.created_ms,t.id LIMIT $7 FOR NO KEY UPDATE OF t SKIP LOCKED")
}

fn ready_intent_row(row: &pg::Row) -> pg::Result<ReadyIntent> {
    Ok(ReadyIntent {
        id: row
            .get::<_, String>("id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        ordinary: row.get("ordinary")?,
        inverse_priority: row.get("inverse_priority")?,
        created_ms: row.get("created_ms")?,
        assigned: row.get("assigned")?,
    })
}

fn ready_page(
    tx: &Transaction<'_>,
    project: ProjectId,
    priority: &BTreeSet<TicketId>,
    before: Option<&ReadyIntent>,
    slots: usize,
) -> Result<Vec<ReadyIntent>> {
    let mut statement = tx.prepare(&ready_page_sql())?;
    Ok(statement
        .query_map(
            params![
                project.to_string(),
                priority.iter().map(ToString::to_string).collect::<Vec<_>>(),
                before.map(|c| c.ordinary),
                before.map(|c| c.inverse_priority),
                before.map(|c| c.created_ms),
                before.map(|c| c.id.to_string()),
                slots.clamp(1, WORK_PAGE_SIZE),
                slots > 0
            ],
            ready_intent_row,
        )?
        .collect::<pg::Result<Vec<_>>>()?)
}

#[cfg(test)]
#[path = "../../tests/unit/store/scheduler/relational_scheduler_query_tests.rs"]
mod relational_scheduler_query_tests;
pub(super) fn policy(tx: &Transaction<'_>, id: ProjectId) -> Result<Option<SchedulerPolicy>> {
    super::scheduler_policy::load(tx, id)
}
fn save_policy(tx: &Transaction<'_>, p: &SchedulerPolicy) -> Result<()> {
    super::scheduler_policy::save(tx, p)?;
    event(tx, "scheduler.policy", p.project_id.to_string(), p)
}

fn live_runner_hardware(
    tx: &Transaction<'_>,
    since: u64,
) -> Result<BTreeMap<RunnerId, (logic::Hardware, bool, u64)>> {
    let now = super::super::unix_ms();
    let mut statement = tx.prepare("SELECT l.runner_id,l.logical_cpus,l.memory_bytes,l.checkpoint,l.host_cpu_percent,l.cpu_captured_ms
        FROM live_automatic_runners l WHERE l.seen_ms>=$1
          AND NOT EXISTS(SELECT 1 FROM runner_identities i WHERE i.id=l.runner_id AND i.no_intents)")?;
    statement
        .query_map([since], |row| {
            Ok((
                row.get::<_, String>(0)?,
                logic::Hardware {
                    cpus: row.get(1)?,
                    memory: row.get(2)?,
                },
                row.get::<_, bool>(3)?,
                logic::cpu_pressure(row.get(4)?, row.get(5)?, now),
            ))
        })?
        .map(|row| {
            let (id, hardware, checkpoint, cpu) = row?;
            Ok((
                id.parse().map_err(|_| StoreError::Internal)?,
                (hardware, checkpoint, cpu),
            ))
        })
        .collect()
}

fn strongest_runner(
    eligible: Vec<RunnerId>,
    live: &BTreeMap<RunnerId, (logic::Hardware, bool, u64)>,
    counts: &BTreeMap<RunnerId, logic::Load>,
) -> Option<RunnerId> {
    strongest_runner_with_mcps(eligible, live, counts, &BTreeMap::new())
}
fn strongest_runner_with_mcps(
    eligible: Vec<RunnerId>,
    live: &BTreeMap<RunnerId, (logic::Hardware, bool, u64)>,
    counts: &BTreeMap<RunnerId, logic::Load>,
    missing_mcps: &BTreeMap<RunnerId, usize>,
) -> Option<RunnerId> {
    let runners = eligible.into_iter().map(|id| {
        (
            id,
            live.get(&id).map_or_else(logic::Hardware::default, |v| v.0),
            counts.get(&id).copied().unwrap_or_default(),
            live.get(&id).map_or(0, |v| v.2),
        )
    });
    logic::strongest_with_mcps(runners.collect(), missing_mcps)
}
fn bind_project_runner(project: &mut Project, runner: RunnerId) {
    let binding = project
        .runner_bindings
        .entry(runner)
        .or_insert_with(|| ProjectLocation {
            repository_path: String::new(),
            service_registration: String::new(),
        });
    project.setup = Some(ProjectSetup {
        runner_id: runner,
        repository_source: project.repository.clone(),
        repository_path: binding.repository_path.clone(),
        service_registration: binding.service_registration.clone(),
        harness: project
            .setup
            .as_ref()
            .and_then(|setup| setup.harness.clone()),
    });
}

pub(super) fn activate_prompts(tx: &Transaction<'_>, id: ProjectId) -> Result<()> {
    if let Some(mut p) = policy(tx, id)? {
        if !p.enabled {
            p.enabled = true;
            p.revision.0 += 1;
            save_policy(tx, &p)?;
        }
    }
    Ok(())
}
pub(super) fn save_ticket(tx: &Transaction<'_>, t: &mut Ticket) -> Result<()> {
    super::intent_state::refine(tx, t)?;
    save_refined_ticket(tx, t)
}

pub(super) fn save_refined_ticket(tx: &Transaction<'_>, t: &mut Ticket) -> Result<()> {
    t.revision.0 += 1;
    t.updated_unix_ms = super::super::unix_ms();
    super::relational::save_ticket_header(tx, t)?;
    event(tx, "ticket.updated", t.id.to_string(), t)
}
fn latest_command(tx: &Transaction<'_>, stream: StreamId) -> Result<RunnerCommand> {
    super::command_storage::select(
        tx,
        "SELECT id FROM commands WHERE stream_id=$1
        ORDER BY rowid DESC NULLS LAST,id DESC LIMIT 1",
        [stream.to_string()],
    )?
    .pop()
    .ok_or(StoreError::NotFound)
}

fn checkpoint_runner_ready(tx: &Transaction<'_>, runner: RunnerId, since: u64) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM live_automatic_runners
        WHERE runner_id=$1 AND seen_ms>=$2 AND checkpoint=1)",
        params![runner.to_string(), since],
        |row| row.get(0),
    )?)
}

fn failover_target(
    tx: &Transaction<'_>,
    source: RunnerId,
    ticket: &Ticket,
    since: u64,
) -> Result<Option<RunnerId>> {
    let live = live_runner_hardware(tx, since)?;
    automatic_target(tx, Some(source), ticket, &live, &runner_load(tx)?)
}

/// Among the runners eligible for an Intent, a free one that has the MCPs it needs, else the least used one.
fn best_for(
    tx: &Transaction<'_>,
    ticket: &Ticket,
    eligible: Vec<RunnerId>,
    live: &BTreeMap<RunnerId, (logic::Hardware, bool, u64)>,
    counts: &BTreeMap<RunnerId, logic::Load>,
) -> Result<Option<RunnerId>> {
    let missing_mcps = super::mcp::missing_on(tx, ticket, &eligible)?;
    Ok(strongest_runner_with_mcps(
        eligible,
        live,
        counts,
        &missing_mcps,
    ))
}

fn automatic_target(
    tx: &Transaction<'_>,
    exclude: Option<RunnerId>,
    ticket: &Ticket,
    live: &BTreeMap<RunnerId, (logic::Hardware, bool, u64)>,
    counts: &BTreeMap<RunnerId, logic::Load>,
) -> Result<Option<RunnerId>> {
    let local_only = super::models::ticket_requires_local(tx, ticket)?;
    let mut eligible = Vec::new();
    for (&id, &(_, checkpoint, _)) in live {
        if Some(id) == exclude || !checkpoint {
            continue;
        }
        if !local_only || super::models::claude_ticket_ready(tx, ticket, id)? {
            eligible.push(id);
        }
    }
    best_for(tx, ticket, eligible, live, counts)
}

fn restart_on_runner(
    tx: &Transaction<'_>,
    mut owner: Workstream,
    ticket: &Ticket,
    checkpoint: Option<&RunnerCommand>,
    pending: Option<RunnerCommand>,
    target: RunnerId,
) -> Result<bool> {
    if super::models::ticket_requires_local(tx, ticket)?
        && !super::models::claude_ticket_ready(tx, ticket, target)?
    {
        return Ok(false);
    }
    let import = match checkpoint {
        Some(checkpoint) => match &checkpoint.result {
            Some(CommandOutput::Checkpoint {
                checkpoint: artifact,
            }) if checkpoint.state == CommandState::Succeeded
                && checkpoint.runner_id == owner.runner_id
                && checkpoint.ownership_epoch == owner.ownership_epoch =>
            {
                super::checkpoints::verify_bundle(tx, checkpoint.id, artifact)?;
                Some(CheckpointImport {
                    command_id: checkpoint.id,
                    commit: artifact.commit.clone(),
                    bundle_sha256: artifact.bundle_sha256.clone(),
                    bundle_bytes: artifact.bundle_bytes,
                })
            }
            _ => return Ok(false),
        },
        None => None,
    };
    if super::controls::load(tx, owner.id)?.is_some_and(|state| state.state != PauseState::Released)
        || super::termination::active(tx, owner.id)?
    {
        return Ok(false);
    }
    if let Some(mut old) = pending {
        // Start authorization and this transfer serialize in the same store.
        // An acknowledgement reserves a job; it does not authorize OpenCode writes.
        let native_stopped = super::checkpoints::native_reboot_stopped(tx, &old)?;
        if !matches!(old.state, CommandState::Pending | CommandState::Accepted)
            || !matches!(
                old.kind,
                CommandKind::RunAgent | CommandKind::PrepareWorkspace
            )
            || (old.state == CommandState::Accepted && !native_stopped)
            || super::termination::binding(tx, old.id)?.is_some()
        {
            return Ok(false);
        }
        old.state = CommandState::Failed;
        super::work::save_command(tx, &old, "failed")?;
        if native_stopped {
            super::questions::close(tx, old.id)?;
            super::compaction::terminate(tx, old.id)?;
            tx.execute(
                "UPDATE scheduler_runs SET prompt=prompt || $1 WHERE ticket_id=$2",
                params![
                    embedded_prompt!("implementer/recover-runner-reboot.md"),
                    ticket.id.to_string(),
                ],
            )?;
            event(
                tx,
                "scheduler.native_reboot_recovery",
                old.id.to_string(),
                &owner.id,
            )?;
        }
    }
    owner.runner_id = target;
    owner.ownership_epoch = owner
        .ownership_epoch
        .checked_add(1)
        .ok_or(StoreError::Internal)?;
    owner.branch = format!("factory/{}-epoch-{}", owner.id, owner.ownership_epoch);
    owner.checkpoint = import;
    super::work::save_stream(tx, &mut owner, StreamState::Idle)?;
    let prepare = Store::enqueue_in(
        tx,
        owner.id,
        &EnqueueCommand {
            request_id: RequestId::new(),
            expected_revision: owner.revision,
            kind: CommandKind::PrepareWorkspace,
            prompt: None,
        },
        None,
        false,
    )?;
    tx.execute(
        "UPDATE scheduler_runs SET prepare_id=$1, agent_id=NULL WHERE ticket_id=$2",
        params![prepare.id.to_string(), ticket.id.to_string()],
    )?;
    let mut ticket = ticket.clone();
    ticket.execution_command = Some(prepare.id);
    ticket.status = TicketState::ImplementationPreparing;
    ticket.routing_note = if checkpoint.is_some() {
        "Bestätigter Neustart: Projektstand wird aus dem Checkpoint auf dem neuen Runner vorbereitet. Die native Session bleibt beim ursprünglichen Runner."
    } else {
        "Bestätigter Neustart: Der neue Runner verwendet seinen verfügbaren Projektstand. Nur auf dem Original-Runner vorhandene Änderungen und die native Session werden nicht übertragen."
    }.into();
    save_ticket(tx, &mut ticket)?;
    event(
        tx,
        "scheduler.runner_failover",
        owner.id.to_string(),
        &owner,
    )?;
    Ok(true)
}

fn restart_source_runner(
    tx: &Transaction<'_>,
    project: &Project,
    ticket: &Ticket,
    previous: RunnerId,
    since: u64,
) -> Result<Option<RunnerId>> {
    let local_only = super::models::ticket_requires_local(tx, ticket)?;
    let sync = super::project_sync::state(tx, project.id)?;
    let mut candidates = tx.prepare(
        "SELECT runner_id FROM live_automatic_runners l
        WHERE runner_id<>$1 AND seen_ms>=$2
          AND NOT EXISTS(SELECT 1 FROM runner_identities i WHERE i.id=l.runner_id AND i.no_intents)
        ORDER BY server_runner DESC,runner_id",
    )?;
    let rows = candidates.query_map(params![previous.to_string(), since], |r| {
        r.get::<_, String>(0)
    })?;
    for row in rows {
        let runner = row?.parse().map_err(|_| StoreError::Internal)?;
        if local_only && !super::models::claude_ticket_ready(tx, ticket, runner)? {
            continue;
        }
        let usable = if let Some(sync) = &sync {
            if let Some(head) = &sync.head {
                !super::project_sync::ready(tx, project.id, Some(runner), head)?.is_empty()
            } else {
                false
            }
        } else {
            project.runner_bindings.contains_key(&runner)
                && has_runner_repository_source(tx, project, runner)?
        };
        if usable {
            return Ok(Some(runner));
        }
    }
    Ok(None)
}

pub(super) fn offline_restart_available(
    db: &Connection,
    ticket: &factory_protocol::desktop_reads::IntentRow,
) -> Result<bool> {
    if !logic::offline_restart_eligible(
        ticket.draft,
        ticket.execution_command.is_some(),
        ticket.status,
    ) {
        return Ok(false);
    }
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM scheduler_runs r JOIN streams s ON s.id=r.stream_id
        JOIN automatic_runner_contacts a ON a.runner_id=s.runner_id
        WHERE r.ticket_id=$1 AND a.seen_ms<$2)",
        params![
            ticket.id.to_string(),
            super::super::unix_ms().saturating_sub(RUNNER_LEASE_MS)
        ],
        |r| r.get(0),
    )?)
}

pub(super) fn set_limit(tx: &Transaction<'_>, id: ProjectId, limit: u8) -> Result<()> {
    if let Some(mut p) = policy(tx, id)? {
        p.max_parallel = limit;
        p.revision.0 += 1;
        save_policy(tx, &p)?;
    }
    Ok(())
}

pub(super) fn is_local_repository(repository: &str) -> bool {
    repository.starts_with('/')
        || repository.starts_with("\\\\")
        || matches!(repository.as_bytes(), [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
}

pub(super) fn has_runner_repository_source(
    tx: &Transaction<'_>,
    project: &Project,
    runner: RunnerId,
) -> Result<bool> {
    if !is_local_repository(&project.repository)
        || project
            .runner_bindings
            .get(&runner)
            .is_some_and(|binding| !binding.repository_path.is_empty())
    {
        return Ok(true);
    }
    let registration: Option<(bool, bool)> = tx
        .query_row(
            "SELECT local_source,server_runner FROM live_automatic_runners WHERE runner_id=$1",
            [runner.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(logic::repository_source_available(
        &project.repository,
        false,
        registration,
        project
            .setup
            .as_ref()
            .is_none_or(|setup| setup.runner_id == runner),
    ))
}

fn refresh_automatic_runner(
    tx: &Transaction<'_>,
    policy: &mut SchedulerPolicy,
    live: &BTreeMap<RunnerId, (logic::Hardware, bool, u64)>,
) -> Result<()> {
    let mut project = super::relational::load_project(tx, policy.project_id)?;
    let mut candidates = Vec::new();
    for &id in live.keys() {
        if !has_runner_repository_source(tx, &project, id)? {
            continue;
        }
        // Keep the project's source anchor while usable. Implementation
        // placement is independent and determined per Intent below.
        if policy.runner_ids.contains(&id) {
            return Ok(());
        }
        candidates.push(id);
    }
    let Some(id) = strongest_runner(candidates, live, &BTreeMap::new()) else {
        // Keep the stored source anchor, but never schedule this tick's
        // controllers onto an offline Runner merely because no replacement exists.
        policy.runner_ids.clear();
        return Ok(());
    };
    bind_project_runner(&mut project, id);
    project.revision.0 += 1;
    super::relational::save_project(tx, &project)?;
    event(
        tx,
        "project.automatic_setup",
        project.id.to_string(),
        &project,
    )?;
    policy.runner_ids = vec![id];
    policy.revision.0 += 1;
    save_policy(tx, policy)
}

fn portable_source(
    tx: &Transaction<'_>,
    project: ProjectId,
    since: u64,
) -> Result<Option<(Project, ProjectSetup, bool)>> {
    let project = super::relational::load_project(tx, project)?;
    let Some(source) = project.setup.clone().filter(|source| {
        source.repository_source == project.repository
            && super::work::absolute_runner_path(&project.repository)
    }) else {
        return Ok(None);
    };
    let offline: bool = tx.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM live_automatic_runners WHERE runner_id=$1 AND seen_ms>=$2)
           AND (EXISTS(SELECT 1 FROM automatic_runner_contacts WHERE runner_id=$1)
                OR EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                          JOIN checkpoints cp ON cp.command_id=c.id
                          WHERE s.project_id=$3 AND c.runner_id=$1
                          AND cp.committed_only))",
        params![source.runner_id.to_string(), since, project.id.to_string()],
        |row| row.get(0),
    )?;
    if offline || super::checkpoints::has_unreturned_portable_result(tx, &project, &source)? {
        Ok(Some((project, source, offline)))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/scheduler/automatic_runner_tests.rs"]
mod automatic_runner_tests;

impl Store {
    pub(crate) fn observe_runner_hardware(
        &self,
        id: RunnerId,
        ready: bool,
        local_source: bool,
        checkpoint: bool,
        server_runner: bool,
        merger: bool,
        resources: Option<&factory_core::resources::ResourceUsage>,
    ) -> Result<()> {
        let mut connection = self.0.observation().map_err(|_| StoreError::Internal)?;
        let db = connection.observation_transaction()?;
        if super::runner_identities::is_removed(&db, id)? {
            return Ok(());
        }
        let now = super::super::unix_ms();
        db.execute(
            "INSERT INTO automatic_runner_contacts(runner_id,seen_ms) VALUES($1,$2)
            ON CONFLICT(runner_id) DO UPDATE SET seen_ms=excluded.seen_ms",
            params![id.to_string(), now],
        )?;
        super::sync_targets::observe_merger_worker(&db, id, merger)?;
        let cpus = resources
            .and_then(|sample| sample.logical_cpus)
            .unwrap_or(0);
        let memory = resources.map_or(0, |sample| {
            sample.host_memory_total_bytes.min(i64::MAX as u64)
        });
        // The heartbeat already stamps accepted telemetry with the server clock.
        // Preserve that timestamp even when a later heartbeat reuses its sample.
        let host_cpu = resources
            .and_then(|sample| sample.host_cpu_percent)
            .map(f64::from);
        let cpu_captured = resources.map(|sample| sample.captured_unix_ms);
        let previously_ready: Option<(bool, bool, bool, u32, u64)> = db.query_row(
            "SELECT local_source,checkpoint,server_runner,logical_cpus,memory_bytes FROM live_automatic_runners WHERE runner_id=$1 AND seen_ms >= $2",
            params![id.to_string(), now.saturating_sub(RUNNER_LEASE_MS)], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        ).optional()?;
        if ready {
            db.execute("INSERT INTO live_automatic_runners(runner_id,seen_ms,local_source,checkpoint,server_runner,logical_cpus,memory_bytes,host_cpu_percent,cpu_captured_ms)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)
                ON CONFLICT(runner_id) DO UPDATE SET seen_ms=excluded.seen_ms,local_source=excluded.local_source,
                    checkpoint=excluded.checkpoint,server_runner=excluded.server_runner,
                    logical_cpus=excluded.logical_cpus,memory_bytes=excluded.memory_bytes,
                    host_cpu_percent=excluded.host_cpu_percent,cpu_captured_ms=excluded.cpu_captured_ms",
                params![id.to_string(), now, local_source, checkpoint, server_runner, cpus, memory, host_cpu, cpu_captured])?;
        } else {
            db.execute(
                "DELETE FROM live_automatic_runners WHERE runner_id=$1",
                [id.to_string()],
            )?;
        }
        if previously_ready
            != ready.then_some((local_source, checkpoint, server_runner, cpus, memory))
        {
            runner_inputs_changed(&db, id)?;
        }
        db.commit()?;
        if previously_ready
            != ready.then_some((local_source, checkpoint, server_runner, cpus, memory))
        {
            self.wake_scheduler();
        }
        Ok(())
    }
}

include!("scheduler/runner_recovery.rs");

pub(super) fn runner_inputs_changed(tx: &Transaction<'_>, runner: RunnerId) -> Result<()> {
    tx.wake_runner_on_commit(runner);
    tx.execute("WITH affected AS (
        SELECT s.project_id FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE c.runner_id=$1 AND c.state IN ('pending','accepted')
        UNION SELECT project_id FROM project_runner_checkouts WHERE runner_id=$1
        UNION SELECT project_id FROM project_sync_ready WHERE runner_id=$1
        UNION SELECT project_id FROM scheduler_policy_runners WHERE runner_id=$1
        UNION SELECT project_id FROM tickets WHERE NOT draft AND factory_intent_lifecycle(status)
            IN ('backlog','ready','recovery_queued','rework_queued','validating')
        UNION SELECT s.project_id FROM local_project_recovery l JOIN commands c ON c.id=l.command_id
            JOIN streams s ON s.id=c.stream_id WHERE c.runner_id=$1 AND l.replacement_id IS NULL
        UNION SELECT id FROM active_projects p WHERE NOT EXISTS(
            SELECT 1 FROM scheduler_policy_runners r WHERE r.project_id=p.id))
        INSERT INTO background_work(kind,project_id)
        SELECT 'scheduler',a.project_id FROM affected a JOIN active_projects p ON p.id=a.project_id
        UNION SELECT 'desktop',project_id FROM affected
        UNION SELECT 'orchestration',project_id FROM project_integrations WHERE status<>'integrated'
        UNION SELECT 'orchestration',project_id FROM project_engineer_requests WHERE command_id IS NULL
        UNION SELECT 'supervisor',project_id FROM supervisor_policies WHERE enabled AND remaining_evaluations>0
        ON CONFLICT(kind,project_id,producer) DO NOTHING",[runner.to_string()])?;
    Ok(())
}

impl Store {
    pub fn scheduler_policy(&self, id: ProjectId) -> Result<Option<SchedulerPolicy>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        policy(&tx, id)
    }
    pub fn set_scheduler(&self, id: ProjectId, b: SetScheduler) -> Result<SchedulerPolicy> {
        self.mutate(
            b.request_id,
            &format!("scheduler.configure/{id}"),
            &b,
            |tx| Self::set_scheduler_in(tx, id, &b),
        )
    }
    pub(super) fn set_scheduler_in(
        tx: &Transaction<'_>,
        id: ProjectId,
        b: &SetScheduler,
    ) -> Result<SchedulerPolicy> {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound);
        }
        if b.enabled {
            let project = super::relational::load_project(tx, id)?;
            if let Some(model) = super::models::role_selection(tx, id, "implementer")? {
                super::models::require_available(tx, &model)?;
            } else if project.setup.is_none()
                || !project.profile.provider_id.is_empty()
                || !project.profile.model_id.is_empty()
            {
                line(&project.profile.provider_id, 120)?;
                line(&project.profile.model_id, 200)?;
            }
        }
        if b.runner_ids.is_empty()
            || b.runner_ids.len() > 16
            || b.runner_ids.iter().collect::<BTreeSet<_>>().len() != b.runner_ids.len()
            || !(1..=16).contains(&b.max_parallel)
        {
            return Err(StoreError::Invalid(
                "Scheduler needs 1..16 unique runners and parallelism 1..16",
            ));
        }
        let previous = policy(tx, id)?.map_or(Revision(0), |p| p.revision);
        if previous != b.expected_revision {
            return Err(StoreError::RevisionConflict(previous));
        }
        let p = SchedulerPolicy {
            project_id: id,
            revision: Revision(previous.0 + 1),
            enabled: b.enabled,
            runner_ids: b.runner_ids.clone(),
            max_parallel: b.max_parallel,
        };
        save_policy(tx, &p)?;
        let mut project = super::relational::load_project(tx, id)?;
        if project.max_sessions != p.max_parallel {
            project.max_sessions = p.max_parallel;
            project.revision.0 += 1;
            super::relational::save_project(tx, &project)?;
            event(tx, "project.session_limit", id.to_string(), &project)?;
        }
        Ok(p)
    }
    pub fn set_dependencies(&self, id: TicketId, b: SetDependencies) -> Result<Ticket> {
        self.mutate(
            b.request_id,
            &format!("ticket.dependencies/{id}"),
            &b,
            |tx| {
                let mut t = super::relational::load_ticket(tx, id)?;
                if t.revision != b.expected_revision {
                    return Err(StoreError::RevisionConflict(t.revision));
                }
                if b.depends_on.len() > 100
                    || b.depends_on.iter().collect::<BTreeSet<_>>().len() != b.depends_on.len()
                {
                    return Err(StoreError::Invalid("Invalid dependency count or duplicate"));
                }
                let assigned: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM stream_tickets WHERE ticket_id=$1)",
                    [id.to_string()],
                    |r| r.get(0),
                )?;
                if assigned {
                    return Err(StoreError::WorkConflict);
                }
                let (cycle, foreign_dependency): (bool, bool) = tx.query_row(
                    DEPENDENCY_CHECK_SQL,
                    params![
                        b.depends_on
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>(),
                        t.project_id.to_string(),
                        id.to_string()
                    ],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                if cycle {
                    return Err(StoreError::Invalid("Dependency cycle"));
                }
                if foreign_dependency {
                    return Err(StoreError::Invalid(
                        "Dependencies must belong to the same project",
                    ));
                }
                t.depends_on = b.depends_on.clone();
                super::relational::replace_ticket_dependencies(tx, &t)?;
                save_ticket(tx, &mut t)?;
                Ok(t)
            },
        )
    }
    pub fn scheduler_tick(&self) -> Result<()> {
        self.scheduler_tick_in(None)
    }

    pub(crate) fn scheduler_project_tick(&self, project: ProjectId) -> Result<()> {
        self.scheduler_tick_in(Some(project))
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/scheduler/support/impl_Store.rs"
));

mod restarts;
use restarts::*;

mod dispatch;
