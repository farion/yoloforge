use super::*;

impl Store {
    pub fn restart_offline_intent(
        &self,
        id: TicketId,
        body: factory_protocol::desktop_reads::RestartOffline,
    ) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("intent.restart_offline/{id}"), &body, |tx| {
            let ticket = super::super::relational::load_ticket(tx, id)?;
            let visible: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM active_projects p WHERE p.id=$1)
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=$2)",
                params![ticket.project_id.to_string(), id.to_string()], |r|r.get(0))?;
            if ticket.revision != body.expected_revision || !visible {
                return Err(StoreError::WorkConflict);
            }
            let project = super::super::relational::load_project(tx, ticket.project_id)?;
            if project.paused {
                return Err(StoreError::Invalid("Projekt zuerst fortsetzen."));
            }
            let stream: String = tx.query_row("SELECT stream_id FROM scheduler_runs WHERE ticket_id=$1",[id.to_string()],|r|r.get(0)).optional()?.ok_or(StoreError::WorkConflict)?;
            let owner = super::super::work::stream(tx, stream.parse().map_err(|_| StoreError::Internal)?)?;
            let since = crate::unix_ms().saturating_sub(RUNNER_LEASE_MS);
            let offline: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM automatic_runner_contacts WHERE runner_id=$1 AND seen_ms<$2)",
                params![owner.runner_id.to_string(),since], |r|r.get(0))?;
            if !offline || !logic::offline_restart_eligible(ticket.draft, true, ticket.status)
                || owner.ticket_ids.as_slice() != [ticket.id]
                || super::super::manual_sessions::held(tx,owner.id)? {
                return Err(StoreError::WorkConflict);
            }
            let latest = latest_command(tx,owner.id)?;
            if latest.requires_target_git() || latest.runner_id != owner.runner_id || latest.ownership_epoch != owner.ownership_epoch {
                return Err(StoreError::WorkConflict);
            }
            let checkpoint = super::super::checkpoints::automatic_baseline(tx,&owner)?;
            let checkpoint_target = if checkpoint.is_some() { failover_target(tx,owner.runner_id,&ticket,since)? } else { None };
            let (target, checkpoint) = match checkpoint_target {
                Some(target) => (target, checkpoint.as_ref()),
                None => (restart_source_runner(tx,&project,&ticket,owner.runner_id,since)?
                    .ok_or(StoreError::Invalid("Kein nutzbarer Projektstand auf einem kompatiblen Ersatz-Runner. Projektquelle dort einrichten oder den Original-Runner wieder verbinden."))?, None),
            };
            let stopped = latest.state == CommandState::Failed
                && super::super::termination::load(tx, latest.id)?.is_some_and(|t|t.state==TerminationState::Stopped && t.proof.is_some());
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
                        && super::super::checkpoints::native_reboot_stopped(tx, &latest)?,
                    runtime_bound: super::super::termination::binding(tx, latest.id)?.is_some(),
                });
                match disposition {
                    logic::RestartDisposition::FencePending => Some(latest),
                    _ => return Err(StoreError::Invalid("Bisherige Ausführung zuerst am Original-Runner sicher beenden.")),
                }
            };
            if !restart_on_runner(tx, owner, &ticket, checkpoint, pending, target)? {
                return Err(StoreError::WorkConflict);
            }
            super::super::relational::load_ticket(tx,ticket.id)
        });
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }
}

pub(super) fn export_portable_results(
    tx: &Transaction<'_>,
    project: ProjectId,
    since: u64,
) -> Result<()> {
    let completed_commands = super::super::command_storage::select(tx, "SELECT c.id FROM scheduler_runs r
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
        let owner = super::super::work::stream(tx, completed.stream_id)?;
        if !checkpoint_runner_ready(tx, owner.runner_id, since)?
            || completed.runner_id != owner.runner_id
            || completed.ownership_epoch != owner.ownership_epoch
        {
            continue;
        }
        if let Some(origin) =
            super::super::checkpoints::portable_result_origin(tx, &owner, &completed)?
        {
            tx.execute_batch("SAVEPOINT export_project_result")?;
            match Store::enqueue_portable_result(tx, &owner, origin) {
                Ok(_) => {}
                Err(
                    StoreError::WorkConflict
                    | StoreError::Invalid(_)
                    | StoreError::RevisionConflict(_),
                ) => tx.execute_batch("ROLLBACK TO export_project_result")?,
                Err(error) => return Err(error),
            }
            tx.execute_batch("RELEASE export_project_result")?;
        }
    }
    Ok(())
}

pub(super) fn return_portable_result(
    tx: &Transaction<'_>,
    project_id: ProjectId,
    since: u64,
) -> Result<()> {
    let project = super::super::relational::load_project(tx, project_id)?;
    let Some(source) = &project.setup else {
        return Ok(());
    };
    if !checkpoint_runner_ready(tx, source.runner_id, since)? {
        return Ok(());
    }
    let Some(seed) = super::super::checkpoints::offline_project_seed(tx, &project, source)? else {
        return Ok(());
    };
    if !super::super::checkpoints::load(tx, seed.command_id)?
        .is_some_and(|spec| spec.project_result.is_some())
    {
        return Ok(());
    }
    let path = if source.repository_path.is_empty() {
        &source.repository_source
    } else {
        &source.repository_path
    };
    if !super::super::work::absolute_runner_path(path) {
        return Ok(());
    }
    let now = crate::unix_ms();
    let obsolete = super::super::command_storage::select(
        tx,
        "SELECT c.id FROM commands c
        JOIN streams s ON s.id=c.stream_id JOIN command_workspaces w ON w.command_id=c.id
        WHERE s.project_id=$1 AND c.runner_id=$2 AND c.state='pending'
          AND w.setup_source=$3 AND w.checkpoint_command<>$4",
        params![
            project.id.to_string(),
            source.runner_id.to_string(),
            CHECKPOINT_RETURN,
            seed.command_id.to_string()
        ],
    )?;
    for mut command in obsolete {
        command.state = CommandState::Failed;
        super::super::work::save_command(tx, &command, "failed")?;
        let mut stream = super::super::work::stream(tx, command.stream_id)?;
        super::super::work::save_stream(tx, &mut stream, StreamState::Blocked)?;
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
    let mut stream = Store::create_stream_in(
        tx,
        &CreateStream {
            request_id: RequestId::new(),
            project_id,
            runner_id: source.runner_id,
            goal: "Projektstand lokal übernehmen".into(),
            ticket_ids: vec![],
        },
    )?;
    super::super::checkpoints::seed_stream(tx, &mut stream, Some(&seed))?;
    let command = Store::enqueue_portable_return(tx, &stream, path)?;
    event(
        tx,
        "scheduler.project_return",
        project.id.to_string(),
        &command,
    )
}
