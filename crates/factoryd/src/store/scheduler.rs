use super::*;

const SYNC_CONFLICT_NOTE: &str = "Ein Gitkonflikt in der Projektsynchronisierung verhindert einen gemeinsamen Ausgangsstand für neue Aufträge.";

fn synchronization_blocker(sync:&factory_protocol::project_sync::State, capacity_full:bool)->(TicketState,String) {
    if sync.head.is_none() && !sync.conflict.is_empty() {
        return (TicketState::SourceGitConflict,format!("{}; betroffene Git-Stände: {}.",
            SYNC_CONFLICT_NOTE.trim_end_matches('.'),sync.conflict.join(", ")));
    }
    if !sync.blocked.is_empty() {
        return (TicketState::SourceUnavailable,format!("Die Projektsynchronisierung meldet: {}",
            sync.blocked.iter().map(|(runner,cause)|format!("{runner}: {cause}")).collect::<Vec<_>>().join("; ")));
    }
    if capacity_full {
        return (TicketState::WaitingCapacity,TicketState::WaitingCapacity.explanation(true).into());
    }
    (TicketState::WaitingSynchronization,
        "Die Runner synchronisieren den Projektstand; die Factory startet den Intent automatisch, sobald eine aktuelle Projektkopie bereitsteht.".into())
}

fn assignment_blocker(sync:Option<&factory_protocol::project_sync::State>, any_runner:bool,
    capacity_full:bool)->(TicketState,String) {
    if let Some(sync)=sync {
        if any_runner || sync.head.is_none() || !sync.conflict.is_empty() {
            return synchronization_blocker(sync,capacity_full);
        }
    }
    (TicketState::WaitingRunner,
        "Wartet auf einen verfügbaren Ausführungsrunner; die Factory startet den Intent automatisch.".into())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/scheduler/support/stateless_no_intents_waits_for_an_execution_runner_with_or_without_project_sync.rs"));
use std::collections::{BTreeMap, BTreeSet};
mod logic;
mod tick;
mod capacity;
use capacity::*;
pub(super) use capacity::capacity_available;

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

#[derive(Clone,Debug)]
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
        ORDER BY ordinary,inverse_priority,t.created_ms,t.id LIMIT $7")
}

fn ready_intent_row(row: &pg::Row) -> pg::Result<ReadyIntent> {
    Ok(ReadyIntent {
        id:row.get::<_,String>("id")?.parse().map_err(|_|pg::Error::Conversion)?,
        ordinary:row.get("ordinary")?,inverse_priority:row.get("inverse_priority")?,
        created_ms:row.get("created_ms")?,assigned:row.get("assigned")?,
    })
}

fn ready_page(tx: &Transaction<'_>, project: ProjectId, priority: &BTreeSet<TicketId>, before: Option<&ReadyIntent>, slots: usize) -> Result<Vec<ReadyIntent>> {
    let mut statement=tx.prepare(&ready_page_sql())?;
    Ok(statement.query_map(params![project.to_string(),priority.iter().map(ToString::to_string).collect::<Vec<_>>(),
        before.map(|c|c.ordinary),before.map(|c|c.inverse_priority),before.map(|c|c.created_ms),
        before.map(|c|c.id.to_string()),slots.clamp(1,WORK_PAGE_SIZE),slots>0],ready_intent_row)?
        .collect::<pg::Result<Vec<_>>>()?)
}

#[cfg(test)]
#[path = "../../tests/unit/store/scheduler/relational_scheduler_query_tests.rs"]
mod relational_scheduler_query_tests;
pub(super) fn policy(tx: &Transaction<'_>, id: ProjectId) -> Result<Option<SchedulerPolicy>> {
    super::scheduler_policy::load(tx,id)
}
fn save_policy(tx: &Transaction<'_>, p: &SchedulerPolicy) -> Result<()> {
    super::scheduler_policy::save(tx,p)?;
    event(tx, "scheduler.policy", p.project_id.to_string(), p)
}

fn live_runner_hardware(tx: &Transaction<'_>, since: u64) -> Result<BTreeMap<RunnerId, (logic::Hardware, bool, u64)>> {
    let now = super::super::unix_ms();
    let mut statement = tx.prepare("SELECT l.runner_id,l.logical_cpus,l.memory_bytes,l.checkpoint,l.host_cpu_percent,l.cpu_captured_ms
        FROM live_automatic_runners l WHERE l.seen_ms>=$1
          AND NOT EXISTS(SELECT 1 FROM runner_identities i WHERE i.id=l.runner_id AND i.no_intents)")?;
    statement.query_map([since], |row| {
        Ok((row.get::<_, String>(0)?, logic::Hardware { cpus: row.get(1)?, memory: row.get(2)? }, row.get::<_, bool>(3)?,
            logic::cpu_pressure(row.get(4)?, row.get(5)?, now)))
    })?.map(|row| {
        let (id, hardware, checkpoint, cpu) = row?;
        Ok((id.parse().map_err(|_| StoreError::Internal)?, (hardware, checkpoint, cpu)))
    }).collect()
}

fn strongest_runner(eligible: Vec<RunnerId>, live: &BTreeMap<RunnerId, (logic::Hardware, bool, u64)>,
    counts: &BTreeMap<RunnerId, logic::Load>) -> Option<RunnerId> {
    logic::strongest(eligible.into_iter().map(|id| {
        (id, live.get(&id).map_or_else(logic::Hardware::default, |v| v.0), counts.get(&id).copied().unwrap_or_default(),
            live.get(&id).map_or(0, |v| v.2))
    }))
}
fn bind_project_runner(project: &mut Project, runner: RunnerId) {
    let binding = project.runner_bindings.entry(runner).or_insert_with(|| ProjectLocation {
        repository_path: String::new(),
        service_registration: String::new(),
    });
    project.setup = Some(ProjectSetup {
        runner_id: runner,
        repository_source: project.repository.clone(),
        repository_path: binding.repository_path.clone(),
        service_registration: binding.service_registration.clone(),
        harness: project.setup.as_ref().and_then(|setup| setup.harness.clone()),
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
    super::intent_state::refine(tx,t)?;
    t.revision.0 += 1;
    t.updated_unix_ms = super::super::unix_ms();
    super::relational::save_ticket_header(tx,t)?;
    event(tx, "ticket.updated", t.id.to_string(), t)
}
fn latest_command(tx: &Transaction<'_>, stream: StreamId) -> Result<RunnerCommand> {
    super::command_storage::select(tx,"SELECT id FROM commands WHERE stream_id=$1
        ORDER BY rowid DESC NULLS LAST,id DESC LIMIT 1",[stream.to_string()])?.pop().ok_or(StoreError::NotFound)
}

fn checkpoint_runner_ready(tx: &Transaction<'_>, runner: RunnerId, since: u64) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM live_automatic_runners
        WHERE runner_id=$1 AND seen_ms>=$2 AND checkpoint=1)",
        params![runner.to_string(), since], |row| row.get(0))?)
}

fn failover_target(tx: &Transaction<'_>, source: RunnerId, ticket: &Ticket, since: u64) -> Result<Option<RunnerId>> {
    let live = live_runner_hardware(tx, since)?;
    automatic_target(tx, Some(source), ticket, &live, &runner_load(tx)?)
}

fn automatic_target(
    tx: &Transaction<'_>, exclude: Option<RunnerId>, ticket: &Ticket,
    live: &BTreeMap<RunnerId, (logic::Hardware, bool, u64)>, counts: &BTreeMap<RunnerId, logic::Load>,
) -> Result<Option<RunnerId>> {
    let local_only = super::models::ticket_requires_local(tx, ticket)?;
    let mut eligible = Vec::new();
    for (&id, &(_, checkpoint, _)) in live {
        if Some(id) == exclude || !checkpoint { continue; }
        if !local_only || super::models::claude_ticket_ready(tx, ticket, id)? {
            eligible.push(id);
        }
    }
    Ok(strongest_runner(eligible, live, counts))
}

fn restart_on_runner(
    tx: &Transaction<'_>, mut owner: Workstream, ticket: &Ticket, checkpoint: Option<&RunnerCommand>,
    pending: Option<RunnerCommand>, target: RunnerId,
) -> Result<bool> {
    if super::models::ticket_requires_local(tx, ticket)? && !super::models::claude_ticket_ready(tx, ticket, target)? {
        return Ok(false);
    }
    let import = match checkpoint {
        Some(checkpoint) => match &checkpoint.result {
        Some(CommandOutput::Checkpoint { checkpoint: artifact })
            if checkpoint.state == CommandState::Succeeded
                && checkpoint.runner_id == owner.runner_id
                && checkpoint.ownership_epoch == owner.ownership_epoch =>
        {
            super::checkpoints::verify_bundle(tx, checkpoint.id, artifact)?;
            Some(CheckpointImport {
                command_id: checkpoint.id, commit: artifact.commit.clone(),
                bundle_sha256: artifact.bundle_sha256.clone(), bundle_bytes: artifact.bundle_bytes,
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
            || !matches!(old.kind, CommandKind::RunAgent | CommandKind::PrepareWorkspace)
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
            tx.execute("UPDATE scheduler_runs SET prompt=prompt || $1 WHERE ticket_id=$2", params![
                embedded_prompt!("implementer/recover-runner-reboot.md"),
                ticket.id.to_string(),
            ])?;
            event(tx, "scheduler.native_reboot_recovery", old.id.to_string(), &owner.id)?;
        }
    }
    owner.runner_id = target;
    owner.ownership_epoch = owner.ownership_epoch.checked_add(1).ok_or(StoreError::Internal)?;
    owner.branch = format!("factory/{}-epoch-{}", owner.id, owner.ownership_epoch);
    owner.checkpoint = import;
    super::work::save_stream(tx, &mut owner, StreamState::Idle)?;
    let prepare = Store::enqueue_in(tx, owner.id, &EnqueueCommand {
        request_id: RequestId::new(), expected_revision: owner.revision,
        kind: CommandKind::PrepareWorkspace, prompt: None,
    }, None, false)?;
    tx.execute("UPDATE scheduler_runs SET prepare_id=$1, agent_id=NULL WHERE ticket_id=$2",
        params![prepare.id.to_string(), ticket.id.to_string()])?;
    let mut ticket = ticket.clone();
    ticket.execution_command = Some(prepare.id);
    ticket.status=TicketState::ImplementationPreparing;
    ticket.routing_note = if checkpoint.is_some() {
        "Bestätigter Neustart: Projektstand wird aus dem Checkpoint auf dem neuen Runner vorbereitet. Die native Session bleibt beim ursprünglichen Runner."
    } else {
        "Bestätigter Neustart: Der neue Runner verwendet seinen verfügbaren Projektstand. Nur auf dem Original-Runner vorhandene Änderungen und die native Session werden nicht übertragen."
    }.into();
    save_ticket(tx, &mut ticket)?;
    event(tx, "scheduler.runner_failover", owner.id.to_string(), &owner)?;
    Ok(true)
}

fn restart_source_runner(tx: &Transaction<'_>, project: &Project, ticket: &Ticket, previous: RunnerId, since: u64) -> Result<Option<RunnerId>> {
    let local_only = super::models::ticket_requires_local(tx, ticket)?;
    let sync = super::project_sync::state(tx, project.id)?;
    let mut candidates = tx.prepare("SELECT runner_id FROM live_automatic_runners l
        WHERE runner_id<>$1 AND seen_ms>=$2
          AND NOT EXISTS(SELECT 1 FROM runner_identities i WHERE i.id=l.runner_id AND i.no_intents)
        ORDER BY server_runner DESC,runner_id")?;
    let rows = candidates.query_map(params![previous.to_string(),since], |r|r.get::<_,String>(0))?;
    for row in rows {
        let runner = row?.parse().map_err(|_| StoreError::Internal)?;
        if local_only && !super::models::claude_ticket_ready(tx, ticket, runner)? { continue; }
        let usable = if let Some(sync) = &sync {
            if let Some(head) = &sync.head { !super::project_sync::ready(tx, project.id, Some(runner), head)?.is_empty() }
            else { false }
        } else {
            project.runner_bindings.contains_key(&runner) && has_runner_repository_source(tx, project, runner)?
        };
        if usable { return Ok(Some(runner)); }
    }
    Ok(None)
}

pub(super) fn offline_restart_available(db: &Connection, ticket: &factory_protocol::desktop_reads::IntentRow) -> Result<bool> {
    if !logic::offline_restart_eligible(ticket.draft, ticket.execution_command.is_some(), ticket.status) {
        return Ok(false);
    }
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM scheduler_runs r JOIN streams s ON s.id=r.stream_id
        JOIN automatic_runner_contacts a ON a.runner_id=s.runner_id
        WHERE r.ticket_id=$1 AND a.seen_ms<$2)",
        params![ticket.id.to_string(), super::super::unix_ms().saturating_sub(30_000)], |r|r.get(0))?)
}

impl Store {
    pub fn restart_offline_intent(&self, id: TicketId, body: factory_protocol::desktop_reads::RestartOffline) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("intent.restart_offline/{id}"), &body, |tx| {
            let ticket = super::relational::load_ticket(tx, id)?;
            let visible: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM active_projects p WHERE p.id=$1)
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=$2)",
                params![ticket.project_id.to_string(), id.to_string()], |r|r.get(0))?;
            if ticket.revision != body.expected_revision || !visible {
                return Err(StoreError::WorkConflict);
            }
            let project = super::relational::load_project(tx, ticket.project_id)?;
            if project.paused {
                return Err(StoreError::Invalid("Projekt zuerst fortsetzen."));
            }
            let stream: String = tx.query_row("SELECT stream_id FROM scheduler_runs WHERE ticket_id=$1",[id.to_string()],|r|r.get(0)).optional()?.ok_or(StoreError::WorkConflict)?;
            let owner = super::work::stream(tx, stream.parse().map_err(|_| StoreError::Internal)?)?;
            let since = super::super::unix_ms().saturating_sub(30_000);
            let offline: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM automatic_runner_contacts WHERE runner_id=$1 AND seen_ms<$2)",
                params![owner.runner_id.to_string(),since], |r|r.get(0))?;
            if !offline || !logic::offline_restart_eligible(ticket.draft, true, ticket.status)
                || owner.ticket_ids.as_slice() != [ticket.id]
                || super::manual_sessions::held(tx,owner.id)? {
                return Err(StoreError::WorkConflict);
            }
            let latest = latest_command(tx,owner.id)?;
            if latest.requires_target_git() || latest.runner_id != owner.runner_id || latest.ownership_epoch != owner.ownership_epoch {
                return Err(StoreError::WorkConflict);
            }
            let checkpoint = super::checkpoints::automatic_baseline(tx,&owner)?;
            let checkpoint_target = if checkpoint.is_some() { failover_target(tx,owner.runner_id,&ticket,since)? } else { None };
            let (target, checkpoint) = match checkpoint_target {
                Some(target) => (target, checkpoint.as_ref()),
                None => (restart_source_runner(tx,&project,&ticket,owner.runner_id,since)?
                    .ok_or(StoreError::Invalid("Kein nutzbarer Projektstand auf einem kompatiblen Ersatz-Runner. Projektquelle dort einrichten oder den Original-Runner wieder verbinden."))?, None),
            };
            let stopped = latest.state == CommandState::Failed
                && super::termination::load(tx, latest.id)?.is_some_and(|t|t.state==TerminationState::Stopped && t.proof.is_some());
            let baseline = checkpoint.is_some_and(|checkpoint| latest.id == checkpoint.id);
            let safe = logic::restart_disposition(logic::RestartFacts {
                kind: latest.kind, state: latest.state, baseline, stopped,
                current_execution: false, reboot_stopped: false, runtime_bound: false,
            }) == logic::RestartDisposition::Safe;
            let pending = if safe { None } else {
                let current_execution = latest.id == ticket.execution_command.ok_or(StoreError::WorkConflict)?;
                let disposition = logic::restart_disposition(logic::RestartFacts {
                    kind: latest.kind, state: latest.state, baseline, stopped, current_execution,
                    reboot_stopped: latest.state == CommandState::Accepted
                        && super::checkpoints::native_reboot_stopped(tx, &latest)?,
                    runtime_bound: super::termination::binding(tx, latest.id)?.is_some(),
                });
                match disposition {
                    logic::RestartDisposition::FencePending => Some(latest),
                    _ => return Err(StoreError::Invalid("Bisherige Ausführung zuerst am Original-Runner sicher beenden.")),
                }
            };
            if !restart_on_runner(tx, owner, &ticket, checkpoint, pending, target)? {
                return Err(StoreError::WorkConflict);
            }
            super::relational::load_ticket(tx,ticket.id)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }
}

fn export_portable_results(tx: &Transaction<'_>, project: ProjectId, since: u64) -> Result<()> {
    let completed_commands = super::command_storage::select(tx, "SELECT c.id FROM scheduler_runs r
        JOIN tickets t ON t.id=r.ticket_id JOIN commands c ON c.id=r.agent_id
        JOIN command_workspaces w ON w.command_id=c.id
        WHERE t.project_id=$1 AND c.state='succeeded'
          AND factory_intent_lifecycle(t.status) NOT IN ('validating','rework_queued','recovery_queued','cancelled')
          AND c.kind='run_agent'
          AND w.setup_source IN ($2,$3)
          AND c.rowid=(SELECT MAX(latest.rowid) FROM commands latest WHERE latest.stream_id=c.stream_id)
        ORDER BY c.rowid NULLS FIRST",
        params![project.to_string(), CHECKPOINT_REPOSITORY, "factory:managed"])?;
    for completed in completed_commands {
        let owner = super::work::stream(tx, completed.stream_id)?;
        if !checkpoint_runner_ready(tx, owner.runner_id, since)?
            || completed.runner_id != owner.runner_id || completed.ownership_epoch != owner.ownership_epoch
        {
            continue;
        }
        if let Some(origin) = super::checkpoints::portable_result_origin(tx, &owner, &completed)? {
            tx.execute_batch("SAVEPOINT export_project_result")?;
            match Store::enqueue_portable_result(tx, &owner, origin) {
                Ok(_) => {}
                Err(StoreError::WorkConflict | StoreError::Invalid(_) | StoreError::RevisionConflict(_)) =>
                    tx.execute_batch("ROLLBACK TO export_project_result")?,
                Err(error) => return Err(error),
            }
            tx.execute_batch("RELEASE export_project_result")?;
        }
    }
    Ok(())
}

fn return_portable_result(tx: &Transaction<'_>, project_id: ProjectId, since: u64) -> Result<()> {
    let project=super::relational::load_project(tx,project_id)?;
    let Some(source) = &project.setup else { return Ok(()); };
    if !checkpoint_runner_ready(tx, source.runner_id, since)? {
        return Ok(());
    }
    let Some(seed) = super::checkpoints::offline_project_seed(tx, &project, source)? else { return Ok(()); };
    if !super::checkpoints::load(tx, seed.command_id)?.is_some_and(|spec| spec.project_result.is_some()) {
        return Ok(());
    }
    let path = if source.repository_path.is_empty() { &source.repository_source } else { &source.repository_path };
    if !super::work::absolute_runner_path(path) {
        return Ok(());
    }
    let now = super::super::unix_ms();
    let obsolete = super::command_storage::select(tx, "SELECT c.id FROM commands c
        JOIN streams s ON s.id=c.stream_id JOIN command_workspaces w ON w.command_id=c.id
        WHERE s.project_id=$1 AND c.runner_id=$2 AND c.state='pending'
          AND w.setup_source=$3 AND w.checkpoint_command<>$4",
        params![project.id.to_string(), source.runner_id.to_string(),
            CHECKPOINT_RETURN, seed.command_id.to_string()])?;
    for mut command in obsolete {
        command.state = CommandState::Failed;
        super::work::save_command(tx, &command, "failed")?;
        let mut stream = super::work::stream(tx, command.stream_id)?;
        super::work::save_stream(tx, &mut stream, StreamState::Blocked)?;
    }
    let already_scheduled: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
           JOIN command_workspaces w ON w.command_id=c.id
           WHERE s.project_id=$1 AND c.runner_id=$2
             AND w.setup_source=$3
             AND (c.state IN ('pending','accepted') OR
                  (w.checkpoint_command=$4
                   AND (c.state='succeeded' OR EXISTS(SELECT 1 FROM events e
                      WHERE e.aggregate_id=c.id AND e.kind='command.updated' AND e.created_unix_ms>$5)))))",
        params![project.id.to_string(), source.runner_id.to_string(), CHECKPOINT_RETURN,
            seed.command_id.to_string(), now.saturating_sub(300_000)], |row| row.get(0),
    )?;
    if already_scheduled {
        return Ok(());
    }
    let mut stream = Store::create_stream_in(tx, &CreateStream {
        request_id: RequestId::new(), project_id, runner_id: source.runner_id,
        goal: "Projektstand lokal übernehmen".into(), ticket_ids: vec![],
    })?;
    super::checkpoints::seed_stream(tx, &mut stream, Some(&seed))?;
    let command = Store::enqueue_portable_return(tx, &stream, path)?;
    event(tx, "scheduler.project_return", project.id.to_string(), &command)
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
    tx: &Transaction<'_>, project: &Project, runner: RunnerId,
) -> Result<bool> {
    if !is_local_repository(&project.repository)
        || project.runner_bindings.get(&runner).is_some_and(|binding| !binding.repository_path.is_empty())
    {
        return Ok(true);
    }
    let registration: Option<(bool, bool)> = tx.query_row(
        "SELECT local_source,server_runner FROM live_automatic_runners WHERE runner_id=$1",
        [runner.to_string()], |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional()?;
    Ok(logic::repository_source_available(
        &project.repository, false, registration,
        project.setup.as_ref().is_none_or(|setup| setup.runner_id == runner),
    ))
}

fn refresh_automatic_runner(tx: &Transaction<'_>, policy: &mut SchedulerPolicy,
    live: &BTreeMap<RunnerId, (logic::Hardware, bool, u64)>) -> Result<()> {
    let mut project=super::relational::load_project(tx,policy.project_id)?;
    let mut candidates = Vec::new();
    for &id in live.keys() {
        if !has_runner_repository_source(tx, &project, id)? { continue; }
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
    super::relational::save_project(tx,&project)?;
    event(tx, "project.automatic_setup", project.id.to_string(), &project)?;
    policy.runner_ids = vec![id];
    policy.revision.0 += 1;
    save_policy(tx, policy)
}

fn portable_source(tx: &Transaction<'_>, project: ProjectId, since: u64) -> Result<Option<(Project, ProjectSetup, bool)>> {
    let project=super::relational::load_project(tx,project)?;
    let Some(source) = project.setup.clone().filter(|source| {
        source.repository_source == project.repository && super::work::absolute_runner_path(&project.repository)
    }) else { return Ok(None); };
    let offline: bool = tx.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM live_automatic_runners WHERE runner_id=$1 AND seen_ms>=$2)
           AND (EXISTS(SELECT 1 FROM automatic_runner_contacts WHERE runner_id=$1)
                OR EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                          JOIN checkpoints cp ON cp.command_id=c.id
                          WHERE s.project_id=$3 AND c.runner_id=$1
                          AND cp.committed_only))",
        params![source.runner_id.to_string(), since, project.id.to_string()], |row| row.get(0),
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
        &self, id: RunnerId, ready: bool, local_source: bool, checkpoint: bool, server_runner: bool,
        resources: Option<&factory_core::resources::ResourceUsage>,
    ) -> Result<()> {
        let mut connection = self.0.observation().map_err(|_| StoreError::Internal)?;
        let db = connection.observation_transaction()?;
        if super::runner_identities::is_removed(&db, id)? { return Ok(()); }
        let now = super::super::unix_ms();
        db.execute("INSERT INTO automatic_runner_contacts VALUES($1,$2)
            ON CONFLICT(runner_id) DO UPDATE SET seen_ms=excluded.seen_ms",
            params![id.to_string(), now])?;
        let cpus = resources.and_then(|sample| sample.logical_cpus).unwrap_or(0);
        let memory = resources.map_or(0, |sample| sample.host_memory_total_bytes.min(i64::MAX as u64));
        // The heartbeat already stamps accepted telemetry with the server clock.
        // Preserve that timestamp even when a later heartbeat reuses its sample.
        let host_cpu = resources.and_then(|sample| sample.host_cpu_percent).map(f64::from);
        let cpu_captured = resources.map(|sample| sample.captured_unix_ms);
        let previously_ready: Option<(bool, bool, bool, u32, u64)> = db.query_row(
            "SELECT local_source,checkpoint,server_runner,logical_cpus,memory_bytes FROM live_automatic_runners WHERE runner_id=$1 AND seen_ms >= $2",
            params![id.to_string(), now.saturating_sub(30_000)], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        ).optional()?;
        db.execute("DELETE FROM live_automatic_runners WHERE seen_ms < $1", [now.saturating_sub(60_000)])?;
        if ready {
            db.execute("INSERT INTO live_automatic_runners(runner_id,seen_ms,local_source,checkpoint,server_runner,logical_cpus,memory_bytes,host_cpu_percent,cpu_captured_ms)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)
                ON CONFLICT(runner_id) DO UPDATE SET seen_ms=excluded.seen_ms,local_source=excluded.local_source,
                    checkpoint=excluded.checkpoint,server_runner=excluded.server_runner,
                    logical_cpus=excluded.logical_cpus,memory_bytes=excluded.memory_bytes,
                    host_cpu_percent=excluded.host_cpu_percent,cpu_captured_ms=excluded.cpu_captured_ms",
                params![id.to_string(), now, local_source, checkpoint, server_runner, cpus, memory, host_cpu, cpu_captured])?;
        } else {
            db.execute("DELETE FROM live_automatic_runners WHERE runner_id=$1", [id.to_string()])?;
        }
        if previously_ready != ready.then_some((local_source, checkpoint, server_runner, cpus, memory)) {
            db.wake_all_on_commit();
            // Availability/configuration is a software event. Routine telemetry
            // and repeated heartbeats do not wake workflow or aggregate scans.
            db.execute("INSERT INTO background_work(kind,project_id)
                SELECT kind,p.id FROM active_projects p CROSS JOIN
                (VALUES('orchestration'),('desktop')) work(kind)
                ON CONFLICT(kind,project_id) DO UPDATE SET revision=excluded.revision,ready_ms=0",[])?;
        }
        db.commit()?;
        if previously_ready != ready.then_some((local_source, checkpoint, server_runner, cpus, memory)) {
            self.wake_scheduler();
        }
        Ok(())
    }

    pub fn recover_local_projects(&self, runner: RunnerId) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let commands = super::command_storage::select(&tx,
            "SELECT c.id FROM local_project_recovery r JOIN commands c ON c.id=r.command_id WHERE r.replacement_id IS NULL AND c.runner_id=$1",
            [runner.to_string()])?;
        for old in commands {
            let owner = super::work::stream(&tx, old.stream_id)?;
            let latest: String = tx.query_row(
                "SELECT id FROM commands WHERE stream_id=$1 ORDER BY rowid DESC NULLS LAST LIMIT 1",
                [owner.id.to_string()],
                |r| r.get(0),
            )?;
            if latest != old.id.to_string()
                || owner.runner_id != runner
                || owner.ownership_epoch != old.ownership_epoch
            {
                continue;
            }
            tx.execute_batch("SAVEPOINT local_project_retry")?;
            match Self::enqueue_in(
                &tx,
                owner.id,
                &EnqueueCommand {
                    request_id: RequestId::new(),
                    expected_revision: owner.revision,
                    kind: CommandKind::PrepareWorkspace,
                    prompt: None,
                },
                None,
                false,
            ) {
                Ok(new) => {
                    // Never replay a previous attempt against changed project configuration.
                    if new.workspace_spec != old.workspace_spec {
                        tx.execute_batch("ROLLBACK TO local_project_retry")?;
                    } else {
                        tx.execute("UPDATE local_project_recovery SET replacement_id=$1 WHERE command_id=$2",params![new.id.to_string(),old.id.to_string()])?;
                        tx.execute("UPDATE scheduler_runs SET prepare_id=$1 WHERE prepare_id=$2 AND agent_id IS NULL",params![new.id.to_string(),old.id.to_string()])?;
                        let rows=tx.prepare("SELECT t.id,r.discussion FROM scheduler_runs r
                            JOIN tickets t ON t.id=r.ticket_id WHERE r.prepare_id=$1
                            AND r.agent_id IS NULL AND t.execution_command=$2
                            AND NOT t.draft AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
                            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)")?
                            .query_map(params![new.id.to_string(),old.id.to_string()],
                                |r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?)))?
                            .collect::<pg::Result<Vec<_>>>()?;
                        let ids=rows.iter().map(|(id,_)|id.parse().map_err(|_|StoreError::Internal))
                            .collect::<Result<Vec<TicketId>>>()?;
                        for (mut ticket,(_,discussion)) in super::relational::tickets_for_ids(&tx,&ids)?
                            .into_iter().zip(rows) {
                            ticket.execution_command=Some(new.id);
                            ticket.status=if discussion {TicketState::DiscussionPreparing}
                                else {TicketState::ImplementationPreparing};
                            ticket.routing_note="Neuer Arbeitsbereich wird auf dem ursprünglichen Runner vorbereitet. Originalauftrag und Verlauf bleiben erhalten.".into();
                            save_ticket(&tx,&mut ticket)?;
                        }
                        event(
                            &tx,
                            "project.folder_retry",
                            owner.id.to_string(),
                            &serde_json::json!({"previous_command":old.id,"replacement_command":new.id}),
                        )?;
                    }
                }
                Err(
                    StoreError::WorkConflict
                    | StoreError::Invalid(_)
                    | StoreError::RevisionConflict(_),
                ) => {
                    tx.execute_batch("ROLLBACK TO local_project_retry")?;
                }
                Err(e) => return Err(e),
            }
            tx.execute_batch("RELEASE local_project_retry")?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn autostart_runner(&self, runner: RunnerId) -> Result<()> {
        self.autostart_runner_at(runner, false)
    }

    pub(crate) fn autostart_runner_at(&self, runner: RunnerId, server_runner: bool) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if super::runner_identities::is_removed(&tx, runner)? { return Ok(()); }
        let projects=super::relational::query_projects(&tx,"WHERE NOT p.deleted AND (
            NOT EXISTS(SELECT 1 FROM scheduler_policies policy WHERE policy.project_id=p.id)
            OR (EXISTS(SELECT 1 FROM scheduler_policies policy
                WHERE policy.project_id=p.id AND NOT EXISTS(
                    SELECT 1 FROM scheduler_policy_runners r WHERE r.project_id=policy.project_id))))
            ORDER BY p.rowid",[])?;
        for mut p in projects {
            {
                // A server registration cannot claim an unbound desktop path.
                if server_runner && super::work::absolute_runner_path(&p.repository) {
                    continue;
                }
                let tasks: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM tickets WHERE project_id=$1)",
                    [p.id.to_string()],
                    |r| r.get(0),
                )?;
                let used: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM streams WHERE project_id=$1)",
                    [p.id.to_string()],
                    |r| r.get(0),
                )?;
                if p.setup.is_none() && (!tasks || used) {
                    continue;
                }
                if !p.repository.contains("://")
                    && !is_local_repository(&p.repository)
                    && !p.repository.contains('@')
                {
                    p.repository = "factory:managed".into();
                }
                bind_project_runner(&mut p, runner);
                p.revision.0 += 1;
                super::relational::save_project(&tx,&p)?;
                event(&tx, "project.automatic_setup", p.id.to_string(), &p)?;
            }
            if let Some(mut existing) = policy(&tx, p.id)? {
                existing.runner_ids = vec![runner];
                existing.revision.0 += 1;
                save_policy(&tx, &existing)?;
            } else {
                save_policy(&tx, &SchedulerPolicy {
                    project_id: p.id,
                    revision: Revision(1),
                    enabled: true,
                    runner_ids: vec![runner],
                    max_parallel: p.max_sessions,
                })?;
            }
        }
        tx.commit()?;
        Ok(())
    }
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
            |tx| Self::set_scheduler_in(tx,id,&b),
        )
    }
    pub(super) fn set_scheduler_in(tx: &Transaction<'_>, id: ProjectId, b: &SetScheduler) -> Result<SchedulerPolicy> {
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
                    [id.to_string()],
                    |r| r.get(0),
                )?;
                if !exists {
                    return Err(StoreError::NotFound);
                }
                if b.enabled {
                    let project=super::relational::load_project(tx,id)?;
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
                let mut project=super::relational::load_project(tx,id)?;
                if project.max_sessions != p.max_parallel {
                    project.max_sessions = p.max_parallel;
                    project.revision.0 += 1;
                    super::relational::save_project(tx,&project)?;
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
                let mut t=super::relational::load_ticket(tx,id)?;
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
                let (cycle,foreign_dependency):(bool,bool)=tx.query_row(DEPENDENCY_CHECK_SQL,
                    params![b.depends_on.iter().map(ToString::to_string).collect::<Vec<_>>(),
                        t.project_id.to_string(),id.to_string()],|r|Ok((r.get(0)?,r.get(1)?)))?;
                if cycle {return Err(StoreError::Invalid("Dependency cycle"));}
                if foreign_dependency {return Err(StoreError::Invalid(
                    "Dependencies must belong to the same project"));}
                t.depends_on = b.depends_on.clone();
                super::relational::replace_ticket_dependencies(tx,&t)?;
                save_ticket(tx, &mut t)?;
                Ok(t)
            },
        )
    }
    pub fn scheduler_tick(&self) -> Result<()> {
        self.scheduler_tick_in(None)
    }

    pub(crate) fn scheduler_project_tick(&self, project:ProjectId)->Result<()> {
        self.scheduler_tick_in(Some(project))
    }

}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/scheduler/support/impl_Store.rs"));
