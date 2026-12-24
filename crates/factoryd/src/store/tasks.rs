use super::*;

mod missing_session;

pub(super) fn recover_missing_worktree(tx: &Transaction<'_>, owner: &Workstream, command: &RunnerCommand) -> Result<()> {
    const REASON: &str = "Der Runner konnte den Worktree nicht verifizieren. Der Prompt wurde nicht an OpenCode gesendet.";
    for id in &owner.ticket_ids {
        let raw: Option<(String, String)> = tx.query_row("SELECT t.id,r.prompt FROM tickets t JOIN scheduler_runs r ON r.ticket_id=t.id
            WHERE t.id=$1 AND r.agent_id=$2 AND t.execution_command=$2
            AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued')",
            params![id.to_string(), command.id.to_string()], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
        let Some((raw, prompt)) = raw else { continue; };
        let mut ticket=super::relational::load_ticket(tx,raw.parse().map_err(|_|StoreError::Internal)?)?;
        let retried: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM events
            WHERE kind='task.workspace_requeued' AND aggregate_id=$1)", [id.to_string()], |row| row.get(0))?;
        if !retried && ticket.requested_session.is_none() && ticket.session_prompt_request.is_none() {
            queue_fresh_worktree(tx, &mut ticket, command.id, &prompt)?;
        } else {
            ticket.status = TicketState::RecoveryQueued;
            ticket.routing_note = format!("{REASON} Prüfe die Runner-Zuordnung und das Projekt-Repository, bevor du erneut startest.");
            super::scheduler::save_ticket(tx, &mut ticket)?;
            super::desktop::report_intent_problem(tx, &ticket, &ticket.routing_note, Some(IntentSolution::RetryWorkspace))?;
        }
    }
    Ok(())
}

pub(super) fn queue_fresh_worktree(tx: &Transaction<'_>, ticket: &mut Ticket, failed: CommandId, prompt: &str) -> Result<()> {
    queue_fresh_worktree_with_reason(tx, ticket, failed, prompt,
        "Der Prompt wurde nicht an OpenCode gesendet. Factory startet den Intent in einer neuen Session.")
}

pub(super) fn queue_fresh_worktree_with_reason(
    tx: &Transaction<'_>, ticket: &mut Ticket, failed: CommandId, prompt: &str, reason: &str,
) -> Result<()> {
    tx.execute("DELETE FROM scheduler_runs WHERE ticket_id=$1", [ticket.id.to_string()])?;
    tx.execute("DELETE FROM stream_tickets WHERE ticket_id=$1", [ticket.id.to_string()])?;
    ticket.execution_command = None;
    ticket.requested_session = None;
    ticket.session_prompt_request = None;
    ticket.status = TicketState::Backlog;
    ticket.routing_note = reason.into();
    super::scheduler::save_ticket(tx, ticket)?;
    event(tx, "task.workspace_requeued", ticket.id.to_string(), &serde_json::json!({
        "previous_command":failed, "prompt":prompt, "reason":reason
    }))
}
use factory_protocol::models::{ModelSelection, SubmitTaskWithModel};

fn delete_intent_in(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    require_no_publication_recovery(tx, ticket.project_id)?;
    tombstone_intent(tx, ticket)
}

fn tombstone_intent(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    super::draft_resets::require_not_resetting(tx, ticket.id)?;
    super::input_purges::request(tx, ticket)?;
    super::routing::close_clarification(tx, ticket.id)?;
    super::questions::close_intent_clarifications(tx, ticket.id)?;
    let id = ticket.id.to_string();
    ticket.draft = false;
    ticket.status = TicketState::Cancelled;
    ticket.routing_note = "Intent gelöscht".into();
    super::scheduler::save_ticket(tx, ticket)?;
    tx.execute("INSERT INTO deleted_intents(ticket_id) VALUES($1)", [&id])?;
    event(tx, "task.deleted", id, ticket)
}

pub(super) fn deletion_stop_requested(tx: &Connection, command: CommandId) -> Result<bool> {
    Ok(tx.query_row("SELECT
        EXISTS(SELECT 1 FROM events WHERE aggregate_id=$1 AND kind='task.delete_stop_requested')
        OR EXISTS(SELECT 1 FROM agent_policy_stops WHERE command_id=$1)
        OR EXISTS(SELECT 1 FROM commands c JOIN directs d ON d.stream_id=c.stream_id
            WHERE c.id=$1 AND (d.deleted OR d.state='archived'))",
        [command.to_string()], |row| row.get(0))?)
}

pub(super) fn stop_deleted_intent(tx: &Transaction<'_>, ticket: &Ticket) -> Result<()> {
    let commands = super::command_storage::select(
        tx,
        "SELECT c.id FROM commands c JOIN stream_tickets st ON st.stream_id=c.stream_id
            WHERE st.ticket_id=$1 AND c.state IN ('pending','accepted')
              AND (c.id=$2 OR $2 IS NULL)
              AND NOT EXISTS(SELECT 1 FROM stream_tickets linked JOIN tickets t ON t.id=linked.ticket_id
                   WHERE linked.stream_id=c.stream_id AND t.id<>$1
                     AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
                     AND (t.execution_command=c.id OR t.execution_command IS NULL))",
        params![ticket.id.to_string(), ticket.execution_command.map(|id| id.to_string())],
    )?;
    for command in commands {
        let owner = super::work::stream(tx, command.stream_id)?;
        if owner.runner_id != command.runner_id || owner.ownership_epoch != command.ownership_epoch {
            continue;
        }
        event(tx, "task.delete_stop_requested", command.id.to_string(), ticket)?;
        stop_closed_command(tx, command)?;
    }
    Ok(())
}

/// Stop work for a closed owner without releasing an executing command early.
pub(super) fn stop_closed_command(tx: &Transaction<'_>, mut command: RunnerCommand) -> Result<()> {
    let mut owner = super::work::stream(tx, command.stream_id)?;
    if owner.runner_id != command.runner_id || owner.ownership_epoch != command.ownership_epoch {
        return Ok(()); // Do not stop an execution whose identity no longer matches.
    }
    super::questions::close(tx, command.id)?;
    match closed_command_action(command.state, command.kind) {
        ClosedCommandAction::CancelPending => {
            command.state = CommandState::Failed;
            super::work::save_command(tx, &command, "failed")?;
            super::work::save_stream(tx, &mut owner, StreamState::Blocked)?;
        }
        ClosedCommandAction::StopAgent => {
            if !Store::terminate_deleted_runtime(tx, &command)? {
                super::controls::hold_deleted_intent(tx, &mut owner, command.id)?;
            }
        }
        ClosedCommandAction::Wait => {}
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum ClosedCommandAction { CancelPending, StopAgent, Wait }

fn closed_command_action(state: CommandState, kind: CommandKind) -> ClosedCommandAction {
    match (state, kind) {
        (CommandState::Pending, _) => ClosedCommandAction::CancelPending,
        (CommandState::Accepted, CommandKind::RunAgent) => ClosedCommandAction::StopAgent,
        _ => ClosedCommandAction::Wait,
    }
}

#[test]
fn stateless_closed_chat_cancels_pending_work_and_stops_waiting_or_running_agents() {
    use ClosedCommandAction::*;
    use CommandKind::*;
    use CommandState::*;
    for kind in [PrepareWorkspace, RunAgent] {
        assert_eq!(closed_command_action(Pending, kind), CancelPending);
        for state in [Succeeded, Failed] {
            assert_eq!(closed_command_action(state, kind), Wait);
        }
    }
    // Accepted includes agents waiting for a form/permission reply.
    assert_eq!(closed_command_action(Accepted, RunAgent), StopAgent);
    // Workspace preparation may finish, but closing clears the pending prompt.
    assert_eq!(closed_command_action(Accepted, PrepareWorkspace), Wait);
}

pub(super) fn require_no_publication_recovery(tx: &Connection, project: ProjectId) -> Result<()> {
    let busy = tx.query_row("SELECT EXISTS(SELECT 1 FROM publication_recovery_holds
        WHERE project_id=$1 AND expires_ms>$2)",
        params![project.to_string(), super::super::unix_ms()], |row| row.get::<_, bool>(0))?;
    if busy { return Err(StoreError::WorkConflict); }
    Ok(())
}

pub(super) fn block_unpublished_intents(
    tx: &Transaction<'_>, owner: &Workstream, command: CommandId, review_snapshot: bool,
) -> Result<()> {
    let note = if review_snapshot {
        SNAPSHOT_RETRY_NOTE
    } else {
        "Automatische Übernahme blockiert; Änderungen liegen im Arbeitsbereich."
    };
    set_publication_state(tx, owner, command, if review_snapshot { TicketState::SnapshotRetry } else { TicketState::RecoveryQueued }, note)
}

pub(super) fn set_publication_state(
    tx: &Transaction<'_>, owner: &Workstream, command: CommandId, state: TicketState, note: &str,
) -> Result<()> {
    if owner.ticket_ids.is_empty() {return Ok(());}
    let requested_done=state==TicketState::Done;
    let (mut state,mut note)=(state,note.to_owned());
    let mut needs_attention=false;
    if requested_done {
        let source:String=tx.query_row("SELECT COALESCE(a.merge_source,parent.merge_source,
            a.approved_publication_source,c.id) FROM commands c
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent WHERE c.id=$1",
            [command.to_string()],|r|r.get(0))?;
        let integration=super::project_integrations::intent_entry(tx,source.parse().map_err(|_|StoreError::Internal)?)?;
        if integration.as_ref().is_some_and(factory_protocol::project_sync::Integration::factory_integrated) {
            state=TicketState::TargetMainConfirmed;
            note=INTEGRATION_CONFIRMED_NOTE.into();
        } else {
            needs_attention=integration.as_ref().is_none_or(|row| row.blocker.is_some());
            state=TicketState::TargetMainPending;
            note=integration.and_then(|row|row.delivery_reason).unwrap_or_else(||
                "Der gespeicherte Arbeitsstand wird in den Factory-Stand integriert.".into());
        }
    }
    for mut ticket in super::relational::related_tickets(tx,&owner.ticket_ids,
         "t.execution_command=$1 AND t.status NOT IN ('cancelled','accepted') AND NOT t.draft",params![command.to_string()])? {
        if ticket.status==state && ticket.routing_note==note {
            if needs_attention {super::desktop::require_intent_attention(tx,&ticket,&note)?;}
            continue;
        }
        ticket.status = state;
        ticket.routing_note = note.clone();
        super::scheduler::save_ticket(tx,&mut ticket)?;
        if needs_attention {super::desktop::require_intent_attention(tx,&ticket,&note)?;}
    }
    Ok(())
}

pub(super) fn recoverable_publication(tx: &Transaction<'_>, runner: RunnerId, id: CommandId, review_snapshot: bool) -> Result<Option<(RunnerCommand, Workstream)>> {
    let row: Option<(String, String, String)> = tx.query_row(
        "SELECT c.id,s.id,p.id FROM commands c JOIN streams s ON s.id=c.stream_id
         LEFT JOIN command_agents ca ON ca.command_id=c.id
         JOIN active_projects p ON p.id=s.project_id
         WHERE c.id=$1 AND c.runner_id=$2 AND c.state='succeeded'
            AND NOT EXISTS(SELECT 1 FROM draft_resets d WHERE d.stream_id=s.id)
           AND NOT p.paused
            AND NOT EXISTS(SELECT 1 FROM commands n WHERE n.stream_id=c.stream_id AND n.rowid>c.rowid
                AND (n.state IN ('pending','accepted') OR n.kind='run_agent' OR $4=0))
           AND EXISTS(SELECT 1 FROM archive_status a WHERE a.command_id=
                 CASE WHEN ca.role=$3 THEN ca.approved_publication_source ELSE c.id END
                 AND a.final_scan_complete)
         AND EXISTS(SELECT 1 FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
                WHERE st.stream_id=c.stream_id AND t.execution_command=c.id
                  AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued') AND t.status<>$5
                  AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))
            AND NOT EXISTS(SELECT 1 FROM commands n JOIN streams w ON w.id=n.stream_id
                 WHERE n.state IN ('pending','accepted')
                   AND (n.stream_id=s.id OR ($4=0 AND w.project_id=s.project_id)))",
         params![id.to_string(), runner.to_string(), APPROVED_PUBLICATION_ROLE, review_snapshot, TicketState::MergerExhausted.code()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).optional()?;
    let Some((command, owner, project)) = row else { return Ok(None); };
    let command = super::command_storage::load(tx, command.parse().map_err(|_| StoreError::Internal)?)?;
    let owner=super::relational::load_stream(tx,owner.parse().map_err(|_|StoreError::Internal)?)?;
    let project=super::relational::load_project(tx,project.parse().map_err(|_|StoreError::Internal)?)?;
    if command.kind != CommandKind::RunAgent || command.requires_target_git()
        || owner.runner_id != runner || owner.ownership_epoch != command.ownership_epoch
        || !matches!(owner.status, StreamState::Blocked | StreamState::Review)
        || command.agent_spec.as_ref().is_none_or(|s| s.read_only || (!review_snapshot && s.defer_publication)
            || factory_protocol::directs::is_manual_role(&s.role)
             || (review_snapshot && !is_implementer(&command)))
        || command.workspace_spec.as_ref().is_none_or(|w| w.project_id != project.id
            || w.base_branch != project.base_branch
            || w.setup.as_ref().is_none_or(|setup| setup.runner_id != runner
                || !setup.repository_path.is_empty()
                || (setup.repository_source != project.repository && sync_commit(&setup.repository_source).is_none())
                || !(super::work::absolute_runner_path(&setup.repository_source)
                    || (review_snapshot && managed_repository(&setup.repository_source)))))
        || !matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.phase == AgentPhase::Succeeded
                && publication_was_blocked(&agent.summary)
                && !publication_was_confirmed(&agent.summary)
                && (review_snapshot || !agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX)))
    {
        return Ok(None);
    }
    if review_snapshot && !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM scheduler_runs r JOIN tickets t ON t.id=r.ticket_id
         WHERE r.agent_id=$1 AND t.execution_command=$1 AND factory_intent_lifecycle(t.status) IN ('recovery_queued','in_progress')
         AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
         AND NOT EXISTS(SELECT 1 FROM validations v WHERE v.source_id=$1 AND v.retired=0))",
        [id.to_string()], |row| row.get::<_, bool>(0),
    )? {
        return Ok(None);
    }
    if review_snapshot && (super::sessions::closed(tx, command.session_root())?
        || super::termination::load(tx, command.id)?.is_some())
    {
        return Ok(None);
    }
    if !review_snapshot && is_implementer(&command)
        && tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduler_runs WHERE agent_id=$1)",
            [id.to_string()], |row| row.get::<_, bool>(0))?
        && !tx.query_row("SELECT EXISTS(SELECT 1 FROM publication_recovery_holds
                WHERE command_id=$1 AND expires_ms>$2)",
            params![id.to_string(), super::super::unix_ms()], |row| row.get::<_, bool>(0))?
    {
        return Ok(None);
    }
    Ok(Some((command, owner)))
}
pub(super) fn editable(db: &Connection, t: &Ticket) -> Result<bool> {
    if t.execution_command.is_some()
        || !matches!(t.status.lifecycle(), TicketState::Backlog | TicketState::Ready)
    {
        return Ok(false);
    }
    Ok(!db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM active_projects WHERE id=$2)
        OR EXISTS(SELECT 1 FROM stream_tickets WHERE ticket_id=$1)
        OR EXISTS(SELECT 1 FROM scheduler_runs WHERE ticket_id=$1)
         OR (NOT $3 AND EXISTS(SELECT 1 FROM task_routing WHERE ticket_id=$1
             AND input NOT LIKE 'title-only:%')
         OR NOT $3 AND EXISTS(SELECT 1 FROM events WHERE aggregate_id=$1 AND kind='task.routing'))",
        params![t.id.to_string(), t.project_id.to_string(),
            t.status.allows_runner_reassignment(t.execution_command.is_some(),t.requested_session.is_some())],
        |r| r.get::<_, bool>(0),
    )?)
}
impl Store {
    pub fn cancel_intent(&self, id: TicketId, body: factory_protocol::chat_admin::RevisionRequest) -> Result<Ticket> {
        let result=self.mutate(body.request_id,&format!("intent.cancel/{id}"),&body,
            |tx|Self::cancel_intent_in(tx,id,&body));
        if result.is_ok() {self.wake_scheduler();}
        result
    }

    pub(super) fn cancel_intent_in(tx: &Transaction<'_>, id: TicketId,
        body: &factory_protocol::chat_admin::RevisionRequest) -> Result<Ticket> {
        let mut ticket=super::relational::load_ticket(tx,id)?;
        if ticket.revision!=body.expected_revision {return Err(StoreError::RevisionConflict(ticket.revision));}
        super::draft_resets::require_not_resetting(tx,id)?;
        require_no_publication_recovery(tx,ticket.project_id)?;
        if ticket.status.lifecycle()==TicketState::Done {
            return Err(StoreError::Invalid("Completed Intents cannot be cancelled"));
        }
        // Stop every exclusive current owner, including a queued review or
        // preparation command, not only the last execution_command pointer.
        let commands=super::command_storage::select(tx,"SELECT c.id FROM commands c
            JOIN stream_tickets st ON st.stream_id=c.stream_id
            WHERE st.ticket_id=$1 AND c.state IN ('pending','accepted')
            AND NOT EXISTS(SELECT 1 FROM stream_tickets other JOIN tickets t ON t.id=other.ticket_id
                WHERE other.stream_id=c.stream_id AND t.id<>$1
                AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))",
            [id.to_string()])?;
        ticket.status=TicketState::Cancelled;
        ticket.draft=false;
        ticket.routing_note="Intent abgebrochen; laufende Arbeit wird am Runner beendet".into();
        super::scheduler::save_ticket(tx,&mut ticket)?;
        for command in commands {
            event(tx,"task.delete_stop_requested",command.id.to_string(),&ticket)?;
            stop_closed_command(tx,command)?;
        }
        event(tx,"intent.cancelled",id.to_string(),&ticket)?;
        Ok(ticket)
    }

    pub fn delete_task(&self, id: TicketId, body: DeleteTask) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("task.delete/{id}"), &body, |tx| {
            let mut ticket=super::relational::load_ticket(tx,id)?;
            let already_deleted = tx.query_row("SELECT EXISTS(SELECT 1 FROM deleted_intents WHERE ticket_id=$1)",
                [id.to_string()], |row| row.get::<_, bool>(0))?;
            if !already_deleted {
                tombstone_intent(tx, &mut ticket)?;
                stop_deleted_intent(tx, &ticket)?;
            }
            // Do not put originals back into the deletion receipt. Historical copies
            // are removed by the durable, runner-confirmed purge.
            ticket.files.clear();
            ticket.images.clear();
            Ok(ticket)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }

    pub fn claim_publication_recovery(&self, runner: RunnerId, id: CommandId, grant: RequestId) -> Result<bool> {
        self.claim_result_recovery(runner, id, grant, false)
    }

    pub fn claim_review_snapshot_recovery(&self, runner: RunnerId, id: CommandId, grant: RequestId) -> Result<bool> {
        self.claim_result_recovery(runner, id, grant, true)
    }

    pub fn pending_review_snapshot_recoveries(&self, runner: RunnerId) -> Result<Vec<CommandId>> {
        self.pending_result_recoveries(runner, true)
    }

    pub fn pending_publication_recoveries(&self, runner: RunnerId) -> Result<Vec<CommandId>> {
        self.pending_result_recoveries(runner, false)
    }

    fn pending_result_recoveries(&self, runner: RunnerId, review_snapshot: bool) -> Result<Vec<CommandId>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let ids = {
            let mut query = tx.prepare(
                "SELECT c.id FROM tickets t
                 JOIN commands c ON c.id=t.execution_command
                 WHERE c.runner_id=$1 AND c.state='succeeded'
                   AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued') AND NOT t.draft
                   AND ($2=0 OR EXISTS(SELECT 1 FROM scheduler_runs r WHERE r.ticket_id=t.id AND r.agent_id=c.id))
                 GROUP BY c.id ORDER BY MIN(c.rowid) NULLS FIRST",
            )?;
            let rows = query.query_map(params![runner.to_string(), review_snapshot], |row| row.get::<_, String>(0))?;
            rows.collect::<pg::Result<Vec<_>>>()?
        };
        let mut pending = Vec::new();
        for id in ids {
            let id = id.parse().map_err(|_| StoreError::Internal)?;
            if recoverable_publication(&tx, runner, id, review_snapshot)?.is_some() {
                pending.push(id);
            }
        }
        Ok(pending)
    }

    fn claim_result_recovery(&self, runner: RunnerId, id: CommandId, grant: RequestId, review_snapshot: bool) -> Result<bool> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some((_, owner)) = recoverable_publication(&tx, runner, id, review_snapshot)? else { return Ok(false); };
        let now = super::super::unix_ms();
        tx.execute("DELETE FROM publication_recovery_holds WHERE expires_ms<=$1", [now])?;
        let acquired = tx.execute("INSERT INTO publication_recovery_holds
            (project_id,command_id,runner_id,grant_id,expires_ms) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING",
            params![owner.project_id.to_string(), id.to_string(), runner.to_string(), grant.to_string(),
                now.saturating_add(if review_snapshot { SNAPSHOT_RECOVERY_CLAIM_MS } else { 120_000 })])? == 1;
        tx.commit()?;
        Ok(acquired)
    }

    pub fn release_publication_recovery(&self, runner: RunnerId, id: CommandId, grant: RequestId) -> Result<()> {
        self.release_failed_publication_recovery(runner, id, grant, None)
    }

    pub fn release_failed_publication_recovery(
        &self, runner: RunnerId, id: CommandId, grant: RequestId, error: Option<&str>,
    ) -> Result<()> {
        if error.is_some_and(|reason| reason.is_empty() || reason.chars().count() > 2048) {
            return Err(StoreError::Invalid("Invalid recovery error"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Retain a durable cooldown after failure, including across Runner
        // restarts. Repeated releases cannot extend the original cooldown.
        let released = if error.is_some() {
            tx.execute("UPDATE publication_recovery_holds SET expires_ms=LEAST(expires_ms,$4)
                WHERE command_id=$1 AND runner_id=$2 AND grant_id=$3",
                params![id.to_string(), runner.to_string(), grant.to_string(),
                    super::super::unix_ms().saturating_add(SNAPSHOT_RETRY_INTERVAL_MS)])?
        } else {
            tx.execute("DELETE FROM publication_recovery_holds WHERE command_id=$1 AND runner_id=$2 AND grant_id=$3",
                params![id.to_string(), runner.to_string(), grant.to_string()])?
        };
        if let Some(reason) = error.filter(|_| released == 1) {
            let command = super::command_storage::load(&tx, id)?;
            if review_snapshot_retry_pending(&command) {
                let owner = super::work::stream(&tx, command.stream_id)?;
                set_publication_state(&tx, &owner, id, TicketState::SnapshotRetry,
                    &format!("{SNAPSHOT_RETRY_NOTE} Nächster Versuch frühestens in 30 Sekunden. {reason}"))?;
            }
            // Persist each distinct failure, but do not flood both clients'
            // intent history with the same error every thirty seconds.
            let previous: Option<Vec<u8>> = tx.query_row(
                "SELECT reason FROM events WHERE aggregate_id=$1 AND kind='publication.recovery_failed'
                 ORDER BY sequence DESC LIMIT 1", [id.to_string()], |row| row.get(0),
            ).optional()?.flatten();
            if previous.as_deref() != Some(reason.as_bytes()) {
                event(&tx, "publication.recovery_failed", id.to_string(), &reason)?;
            }
        }
        tx.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub fn report_recovered_publication(&self, runner: RunnerId, id: CommandId, body: ReportRecoveredPublication) -> Result<()> {
        let oid = |value: &str| matches!(value.len(), 40 | 64)
            && value.bytes().all(|b| b.is_ascii_hexdigit());
        if !oid(&body.snapshot_commit) || !oid(&body.target_commit)
            || body.snapshot_commit.len() != body.target_commit.len()
        {
            return Err(StoreError::Invalid("Invalid Git commit IDs"));
        }
        self.mutate(body.request_id, &format!("publication.recover/{runner}/{id}"), &body, |tx| {
            let (mut command, mut owner) = recoverable_publication(tx, runner, id, false)?
                .ok_or(StoreError::WorkConflict)?;
            if command.ownership_epoch != body.ownership_epoch
                || command.workspace_spec.as_ref().is_none_or(|s| s.base_branch != body.base_branch)
                || tx.execute("DELETE FROM publication_recovery_holds
                      WHERE command_id=$1 AND runner_id=$2 AND grant_id=$3 AND expires_ms>$4",
                    params![id.to_string(), runner.to_string(), body.grant_id.to_string(), super::super::unix_ms()])? != 1
            {
                return Err(StoreError::WorkConflict);
            }
            let Some(CommandOutput::Agent { agent }) = &mut command.result else {
                return Err(StoreError::WorkConflict);
            };
            let previous = agent.summary.lines().filter(|line|
                !line.starts_with("Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:")
            ).collect::<Vec<_>>().join("\n");
            agent.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}\nGit: {} @ {} (Snapshot {})\n\nVorheriger Bericht:\n{}",
                body.base_branch, body.target_commit, body.snapshot_commit, previous);
            let mut end = agent.summary.len().min(32768);
            while !agent.summary.is_char_boundary(end) { end -= 1; }
            agent.summary.truncate(end);
            command.agent_progress = Some(agent.clone());
            super::work::save_command(tx, &command, "succeeded")?;
            set_publication_state(tx, &owner, id, TicketState::Done,
                "Factory hat das gesicherte Ergebnis auf dem Zielbranch bestätigt.")?;
            super::work::save_stream(tx, &mut owner, StreamState::Review)?;
            event(tx, "publication.recovered", id.to_string(), &body)?;
            Ok(())
        })
    }

    pub fn report_recovered_review_snapshot(&self, runner: RunnerId, id: CommandId, body: ReportRecoveredReviewSnapshot) -> Result<()> {
        if !matches!(body.snapshot_commit.len(), 40 | 64)
            || !body.snapshot_commit.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(StoreError::Invalid("Invalid Git snapshot ID"));
        }
        self.mutate(body.request_id, &format!("review-snapshot.recover/{runner}/{id}"), &body, |tx| {
            let (mut command, mut owner) = recoverable_publication(tx, runner, id, true)?
                .ok_or(StoreError::WorkConflict)?;
            if command.ownership_epoch != body.ownership_epoch
                || tx.execute("DELETE FROM publication_recovery_holds
                      WHERE command_id=$1 AND runner_id=$2 AND grant_id=$3 AND expires_ms>$4",
                    params![id.to_string(), runner.to_string(), body.grant_id.to_string(), super::super::unix_ms()])? != 1
            {
                return Err(StoreError::WorkConflict);
            }
            let Some(CommandOutput::Agent { agent }) = &mut command.result else {
                return Err(StoreError::WorkConflict);
            };
            let report = agent.summary.split_once("\n\nAgentenergebnis:\n")
                .map_or(agent.summary.as_str(), |(_, report)| report);
            let evidence = if body.unchanged_tree { format!("\n{NO_GIT_CHANGES_MARKER}") } else { String::new() };
            agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}{evidence}\nReview-Snapshot {} nachträglich gesichert.\n\nAgentenergebnis:\n{report}", body.snapshot_commit);
            let mut end = agent.summary.len().min(32768);
            while !agent.summary.is_char_boundary(end) { end -= 1; }
            agent.summary.truncate(end);
            command.agent_progress = Some(agent.clone());
            command.agent_spec.as_mut().ok_or(StoreError::Internal)?.defer_publication = true;
            super::work::save_command(tx, &command, "succeeded")?;
            set_publication_state(tx, &owner, id, TicketState::Validating, "")?;
            super::work::save_stream(tx, &mut owner, StreamState::Review)?;
            event(tx, "validation.snapshot_recovered", id.to_string(), &body)?;
            Ok(())
        })?;
        self.wake_scheduler();
        Ok(())
    }

    pub fn reconcile_publication(&self, id: TicketId, body: ReconcilePublication) -> Result<Ticket> {
        let oid = |value: &str| matches!(value.len(), 40 | 64)
            && value.bytes().all(|b| b.is_ascii_hexdigit());
        if !oid(&body.target_commit) || !oid(&body.integrated_snapshot)
            || body.target_commit.len() != body.integrated_snapshot.len()
        {
            return Err(StoreError::Invalid("Invalid Git commit IDs"));
        }
        self.mutate(body.request_id, &format!("task.reconcile_publication/{id}"), &body, |tx| {
            let mut ticket=super::relational::select_tickets(tx,
                "SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
                 WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
            super::draft_resets::require_not_resetting(tx, ticket.id)?;
            require_no_publication_recovery(tx, ticket.project_id)?;
            if ticket.revision != body.expected_revision {
                return Err(StoreError::RevisionConflict(ticket.revision));
            }
            if ticket.draft || ticket.status == TicketState::Cancelled
                || ticket.execution_command != Some(body.command_id)
            {
                return Err(StoreError::WorkConflict);
            }
            let mut command=super::command_storage::load(tx,body.command_id)?;
            let mut owner = super::work::stream(tx, command.stream_id)?;
            let project=super::relational::load_project(tx,ticket.project_id)?;
            let confirmed: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM project_sync
                WHERE project_id=$1 AND head IS NOT NULL)", [ticket.project_id.to_string()], |r| r.get(0))?;
            if project.repository == "factory:managed" || confirmed {
                return Err(StoreError::Invalid("Factory-Projekte nur über die Projektintegration in Sync bestätigen"));
            }
            if owner.project_id != ticket.project_id || !owner.ticket_ids.contains(&id)
                || project.base_branch != body.base_branch
                || command.workspace_spec.as_ref().is_none_or(|w| w.base_branch != body.base_branch)
                || command.kind != CommandKind::RunAgent || command.state != CommandState::Succeeded
                || !command_publication_blocked(&command)
                || command.agent_spec.as_ref().is_none_or(|s| s.read_only)
            {
                return Err(StoreError::WorkConflict);
            }
            // Legacy successful runs already hold their original archive. Keep
            // the historical result in the record and prepend the later proof.
            let Some(CommandOutput::Agent { agent }) = &mut command.result else {
                return Err(StoreError::WorkConflict);
            };
            let old = std::mem::take(&mut agent.summary);
            let historical = old.lines().filter(|line|
                !line.starts_with("Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:")
            ).collect::<Vec<_>>().join("\n");
            agent.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}\nGit: {} @ {} (Snapshot {})\n\nAgentenergebnis:\n{}",
                body.base_branch, body.target_commit, body.integrated_snapshot, historical.trim());
            let mut end = agent.summary.len().min(32768);
            while !agent.summary.is_char_boundary(end) { end -= 1; }
            agent.summary.truncate(end);
            command.agent_progress = Some(agent.clone());
            super::work::save_command(tx, &command, "succeeded")?;
            ticket.status = TicketState::TargetMainPending;
            ticket.routing_note = "Nachträgliche Übernahme auf dem Zielbranch bestätigt.".into();
            super::scheduler::save_ticket(tx, &mut ticket)?;
            let latest: bool = tx.query_row("SELECT id=$1 FROM commands WHERE stream_id=$2 ORDER BY rowid DESC NULLS LAST LIMIT 1",
                params![command.id.to_string(), owner.id.to_string()], |row| row.get(0))?;
            if latest && owner.status == StreamState::Blocked {
                super::work::save_stream(tx, &mut owner, StreamState::Review)?;
            }
            event(tx, "publication.reconciled", id.to_string(), &body)?;
            Ok(ticket)
        })
    }

    pub fn delete_failed_task(&self, id: TicketId, body: DeleteFailedTask) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("task.delete_failed/{id}"), &body, |tx| {
            let mut ticket=super::relational::select_tickets(tx,
                "SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id WHERE t.id=$1",
                [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
            if ticket.revision != body.expected_revision {
                return Err(StoreError::RevisionConflict(ticket.revision));
            }
            if ticket.draft || !matches!(ticket.status.lifecycle(), TicketState::InProgress | TicketState::RecoveryQueued)
                || ticket.execution_command != Some(body.failed_command)
            {
                return Err(StoreError::WorkConflict);
            }
            let (state,kind):(String,String)=tx.query_row(
                "SELECT c.state,c.kind FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=$1 AND s.project_id=$2",
                params![body.failed_command.to_string(),ticket.project_id.to_string()],
                |row|Ok((row.get(0)?,row.get(1)?))).optional()?.ok_or(StoreError::WorkConflict)?;
            if state != "failed" || !matches!(kind.as_str(),"prepare_workspace"|"run_agent"|"target_git")
            {
                return Err(StoreError::WorkConflict);
            }
            delete_intent_in(tx, &mut ticket)?;
            Ok(ticket)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }

    pub fn delete_inactive_task(&self, id: TicketId, body: DeleteInactiveTask) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("task.delete_inactive/{id}"), &body, |tx| {
            let mut ticket=super::relational::select_tickets(tx,
                "SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
                 WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
            if ticket.revision != body.expected_revision {
                return Err(StoreError::RevisionConflict(ticket.revision));
            }
            if ticket.execution_command != body.execution_command {
                return Err(StoreError::WorkConflict);
            }
            if let Some(command) = ticket.execution_command {
                let state: Option<String> = tx.query_row(
                    "SELECT c.state FROM commands c JOIN streams s ON s.id=c.stream_id
                     WHERE c.id=$1 AND s.project_id=$2",
                    params![command.to_string(), ticket.project_id.to_string()], |row| row.get(0),
                ).optional()?;
                if !matches!(state.as_deref(), Some("succeeded" | "failed")) {
                    return Err(StoreError::WorkConflict);
                }
            } else if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM commands c JOIN stream_tickets st ON st.stream_id=c.stream_id
                 WHERE st.ticket_id=$1 AND c.state IN ('pending','accepted'))",
                [id.to_string()], |row| row.get::<_, bool>(0),
            )? {
                return Err(StoreError::WorkConflict);
            }
            delete_intent_in(tx, &mut ticket)?;
            Ok(ticket)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }

    pub fn retry_task(&self, id: TicketId, body: RetryTask) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("task.retry/{id}"), &body,
            |tx| {
                let ticket=retry_failed(tx,id,&body)?;
                super::agent_policy::authorize(tx,super::agent_policy::Repair::Intent(id))?;
                Ok(ticket)
            });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }
    pub fn skip_blocked_mcp(&self, id: TicketId, body: SkipBlockedMcp) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("task.skip_mcp/{id}"), &body, |tx| {
            super::draft_resets::require_not_resetting(tx, id)?;
            let mut ticket=super::relational::load_ticket(tx,id)?;
            if ticket.revision != body.expected_revision { return Err(StoreError::RevisionConflict(ticket.revision)); }
            let failed=super::command_storage::load(tx,body.previous_command)?;
            if ticket.status.lifecycle() != TicketState::RecoveryQueued || !can_skip_mcp(tx, &ticket, &failed, &body.mcp_id)? {
                return Err(StoreError::Invalid("Dieser Start kann nicht mehr geändert werden"));
            }
            let mut selected = super::mcp::task_optional(tx, id)?;
            selected.retain(|mcp| mcp != &body.mcp_id);
            let mut profile = super::mcp::resolve(tx, ticket.project_id, &selected)?;
            super::mcp::omit(&mut profile, &body.mcp_id);
            tx.execute("DELETE FROM intent_inferred_mcps WHERE ticket_id=$1 AND mcp_id=$2",
                params![id.to_string(),body.mcp_id])?;
            super::mcp::pin(tx, id, profile, selected)?;
            let prompt: String = tx.query_row("SELECT prompt FROM scheduler_runs WHERE ticket_id=$1 AND agent_id=$2",
                params![id.to_string(), failed.id.to_string()], |r| r.get(0))?;
            tx.execute("DELETE FROM task_routing WHERE ticket_id=$1", [id.to_string()])?;
            queue_fresh_worktree(tx, &mut ticket, failed.id, &prompt)?;
            Ok(ticket)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }
    pub fn intent_settings(&self, id: TicketId) -> Result<IntentSettings> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let revision = tx.query_row("SELECT revision FROM tickets t WHERE id=$1
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
            [id.to_string()], |row| row.get::<_, u64>(0)).optional()?.ok_or(StoreError::NotFound)?;
        Ok(IntentSettings {
            revision: Revision(revision),
            include_project_knowledge: super::intent_knowledge::enabled(&tx, id)?,
            grill_me: interview_enabled(&tx, id)?,
            local_mcps: super::mcp::task_optional(&tx, id)?,
            models: super::catalog_storage::load_task_models(&tx, id)?,
        })
    }

    pub fn begin_task_edit(&self, id: TicketId, body: BeginTaskEdit) -> Result<TaskEdit> {
        self.mutate(body.request_id,&format!("task.edit/{id}"),&body,|tx| {
            let mut ticket=super::relational::load_ticket(tx,id)?;
            if ticket.revision!=body.expected_revision {return Err(StoreError::RevisionConflict(ticket.revision));}
            if !editable(tx,&ticket)? {return Err(StoreError::Invalid("Die Factory hat diese Aufgabe bereits übernommen. Bearbeiten ist nicht mehr möglich"));}
            if body.keep_queued {
                let local_mcps = super::mcp::task_optional(tx, ticket.id)?;
                let include_project_knowledge = super::intent_knowledge::enabled(tx, ticket.id)?;
                let grill_me = interview_enabled(tx, ticket.id)?;
                return Ok(TaskEdit { ticket, edit_token: body.request_id, local_mcps, include_project_knowledge, grill_me });
            }
            let now = super::super::unix_ms();
            tx.execute("DELETE FROM task_edits WHERE ticket_id=$1 AND expires_ms<=$2", params![id.to_string(), now])?;
            let held:Option<String>=tx.query_row("SELECT token FROM task_edits WHERE ticket_id=$1",[id.to_string()],|r|r.get(0)).optional()?;
            let token=if let Some(held)=held {
                if body.edit_token.map(|id|id.to_string()).as_deref()!=Some(&held) {return Err(StoreError::Invalid("Diese Aufgabe wird bereits in einem anderen Entwurf bearbeitet"));}
                body.edit_token.ok_or(StoreError::Internal)?
            } else {
                let token=body.edit_token.unwrap_or(body.request_id);
                tx.execute("INSERT INTO task_edits(ticket_id,token,expires_ms) VALUES($1,$2,$3)",params![id.to_string(),token.to_string(),now.saturating_add(60_000)])?;
                ticket.draft=true;
                ticket.status=TicketState::Draft;
                ticket.revision.0=ticket.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
                ticket.updated_unix_ms=super::super::unix_ms();
                ticket.routing_note="In Bearbeitung als Entwurf — nicht zur Ausführung freigegeben".into();
                super::relational::save_ticket_header(tx,&mut ticket)?;
                event(tx,"task.edit_started",id.to_string(),&ticket)?;
                token
            };
            let local_mcps = super::mcp::task_optional(tx, ticket.id)?;
            let include_project_knowledge = super::intent_knowledge::enabled(tx, ticket.id)?;
            let grill_me = interview_enabled(tx, ticket.id)?;
            Ok(TaskEdit {ticket,edit_token:token, local_mcps, include_project_knowledge, grill_me})
        })
    }
    pub fn delete_project(&self, id: ProjectId, body: DeleteProject) -> Result<Project> {
        self.mutate(body.request_id,&format!("project.delete/{id}"),&body,|tx| {
            let mut project=super::relational::load_project(tx,id)?;
            require_no_publication_recovery(tx, id)?;
            if project.revision!=body.expected_revision {return Err(StoreError::RevisionConflict(project.revision));}
            if body.confirm_name!=project.name {return Err(StoreError::Invalid("Zum Löschen den vollständigen Projektnamen bestätigen"));}
            let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id WHERE s.project_id=$1 AND c.state IN ('pending','accepted'))",[id.to_string()],|row|row.get(0))?;
            let resetting:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM draft_resets d JOIN streams s ON s.id=d.stream_id WHERE s.project_id=$1 AND d.completed=0)",[id.to_string()],|row|row.get(0))?;
            if busy || resetting || super::releases::locked(tx, id)? {return Err(StoreError::Invalid("Projekt hat noch laufende oder eingereihte Aufträge und kann nicht gelöscht werden"));}
            project.deleted=true;
            project.paused=true;
            project.revision.0=project.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
            super::relational::save_project(tx,&project)?;
            tx.execute("UPDATE scheduler_policies SET enabled=false,revision=revision+1 WHERE project_id=$1",
                [id.to_string()])?;
            tx.execute("UPDATE supervisor_policies SET enabled=false,revision=revision+1 WHERE project_id=$1",
                [id.to_string()])?;
            event(tx,"project.deleted",id.to_string(),&project)?;
            Ok(project)
        })
    }
    pub fn set_session_limit(&self, id: ProjectId, b: SetSessionLimit) -> Result<Project> {
        self.mutate(
            b.request_id,
            &format!("project.session_limit/{id}"),
            &b,
            |tx| Self::set_session_limit_in(tx,id,&b),
        )
    }
    pub(super) fn set_session_limit_in(tx: &Transaction<'_>, id: ProjectId, b: &SetSessionLimit) -> Result<Project> {
                if !(1..=16).contains(&b.max_sessions) {
                    return Err(StoreError::Invalid(
                        "Sessionlimit muss zwischen 1 und 16 liegen",
                    ));
                }
                let mut p=super::relational::load_project(tx,id)?;
                if p.revision != b.expected_revision {
                    return Err(StoreError::RevisionConflict(p.revision));
                }
                p.max_sessions = b.max_sessions;
                p.revision.0 += 1;
                super::relational::save_project(tx,&p)?;
                super::scheduler::set_limit(tx, id, b.max_sessions)?;
                event(tx, "project.session_limit", id.to_string(), &p)?;
                Ok(p)
    }
    pub fn pause_project(&self, id: ProjectId, b: PauseProject) -> Result<Project> {
        self.mutate(b.request_id, &format!("project.pause/{id}"), &b,
            |tx| Self::pause_project_in(tx,id,&b))
    }
    pub(super) fn pause_project_in(tx: &Transaction<'_>, id: ProjectId, b: &PauseProject) -> Result<Project> {
            require_no_publication_recovery(tx, id)?;
            let mut p=super::relational::load_project(tx,id)?;
            if p.revision != b.expected_revision {
                return Err(StoreError::RevisionConflict(p.revision));
            }
            p.paused = b.paused;
            p.revision.0 += 1;
            super::relational::save_project(tx,&p)?;
            event(tx, "project.paused", id.to_string(), &p)?;
            Ok(p)
    }
    pub fn save_task(&self, b: SaveTask) -> Result<Ticket> {
        self.submit_task_in(
            SubmitTask {
                runner_selection: None,
                include_project_knowledge: None,
                grill_me: None,
                edit_token: None,
                task: b,
                draft: false,
                files: vec![],
            },
            true,
            None,
            None,
            None,
        )
    }
    pub fn submit_task(&self, submission: SubmitTask) -> Result<Ticket> {
        self.submit_task_in(submission, false, None, None, None)
    }
    pub fn submit_task_with_model(&self, body: SubmitTaskWithModel) -> Result<Ticket> {
        self.submit_task_in(body.submission, false, Some(&body.implementer), body.local_mcps.as_deref(), None)
    }
    pub fn submit_direct_conversion(&self, direct: CommandId, source: Option<CommandId>, with_changes: bool, body: SubmitTaskWithModel) -> Result<Ticket> {
        if body.submission.task.id.is_some() || body.submission.task.requested_session.is_some() {
            return Err(StoreError::Invalid("Ein Chat muss einen neuen Intent erzeugen"));
        }
        self.submit_task_in(body.submission, false, Some(&body.implementer), body.local_mcps.as_deref(), Some((direct,source,with_changes)))
    }
    pub fn prompt_session(&self, root: CommandId, body: PromptSession) -> Result<Ticket> {
        // Preserve the request identity and Ticket-shaped receipt of the legacy
        // endpoint, but deliver the turn to the session's current Intent.
        let submission = self.legacy_session_submission(root, &body)?;
        let result = self.mutate(body.request_id, "session.prompt", &submission, |tx| {
            Self::prompt_manual_session_in(tx, root, &body, true).map(|(_, ticket)| ticket)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }

    fn legacy_session_submission(&self, root: CommandId, body: &PromptSession) -> Result<SubmitTask> {
        let project = {
            let db = self.0.read().map_err(|_| StoreError::Internal)?;
            db.query_row("SELECT s.project_id FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=$1",
                [root.to_string()], |r| r.get::<_, String>(0)).optional()?.ok_or(StoreError::NotFound)?
                .parse().map_err(|_| StoreError::Internal)?
        };
        Ok(SubmitTask {
            runner_selection: None,
            include_project_knowledge: None,
            grill_me: None,
            task: SaveTask {
                request_id: body.request_id, id: None, expected_revision: Revision(0),
                project_id: project, requested_session: Some(root), prompt: body.prompt.clone(), images: body.images.clone(),
            },
            files: body.files.clone(), draft: false, edit_token: None,
        })
    }
    fn submit_task_in(&self, submission: SubmitTask, legacy: bool, implementer: Option<&Option<ModelSelection>>, requested_mcps: Option<&[String]>, direct: Option<(CommandId,Option<CommandId>,bool)>) -> Result<Ticket> {
        let b = &submission.task;
        // Preserve the legacy fingerprint so a previously accepted SaveTask is replayable.
        #[derive(serde::Serialize)]
        #[serde(untagged)]
        enum Fingerprint<'a> {
            Legacy(&'a SaveTask),
            Extended(&'a SubmitTask),
            WithModel { submission: &'a SubmitTask, implementer: &'a Option<ModelSelection>,
                #[serde(skip_serializing_if = "Option::is_none")] local_mcps: Option<&'a [String]> },
        }
        let fingerprint = if legacy {
            Fingerprint::Legacy(b)
        } else if let Some(implementer) = implementer {
            Fingerprint::WithModel { submission: &submission, implementer, local_mcps: requested_mcps }
        } else {
            Fingerprint::Extended(&submission)
        };
        let legacy_submission = (!legacy && submission.include_project_knowledge == Some(false)).then(|| {
            let mut previous = submission.clone();
            previous.include_project_knowledge = None;
            previous
        });
        let legacy_fingerprint = legacy_submission.as_ref().map(|submission| match implementer {
            Some(implementer) => Fingerprint::WithModel { submission, implementer, local_mcps: requested_mcps },
            None => Fingerprint::Extended(submission),
        });
         let operation = direct.map(|(id,source,with_changes)|format!("direct.convert/{id}/{}/{with_changes}",source.map_or_else(||"none".into(), |id|id.to_string())));
          let result = self.mutate_with_legacy(b.request_id,operation.as_deref().unwrap_or(if legacy { "task.save" } else if implementer.is_some() { "task.submit_with_model" } else { "task.submit" }),&fingerprint,legacy_fingerprint.as_ref(),|tx|
              {
                  let ticket=submit_in_transaction(tx, &submission, legacy, implementer, requested_mcps, direct)?;
                  if !ticket.draft {
                      super::statistics::user_prompt(tx,b.request_id,"intent",&ticket.id.to_string())?;
                  }
                  Ok(ticket)
              });
         if result.is_ok() {
             self.wake_scheduler();
         }
         result
     }
 }

// Chat approvals use the same submission path, atomically with the answer.
pub(super) fn submit_in_transaction(
    tx: &Transaction<'_>, submission: &SubmitTask, legacy: bool,
    implementer: Option<&Option<ModelSelection>>, requested_mcps: Option<&[String]>,
    direct: Option<(CommandId, Option<CommandId>, bool)>,
) -> Result<Ticket> {
    let b = &submission.task;
              let chat = direct.map(|(id,source,with_changes)| {
                  super::directs::validate_conversion(tx,id,b.project_id,source,with_changes)
              }).transpose()?;
              let (status, routing_note) = submission_state(submission.draft);
             let draft = status == TicketState::Draft;
            if b.prompt.trim().is_empty() && b.images.is_empty() && submission.files.is_empty() {
                return Err(StoreError::Invalid("Intent braucht Text oder Anhänge"));
            }
            if b.prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
                return Err(StoreError::Invalid("Prompt enthält ungültige Steuerzeichen"));
            }
            validate_images(&b.images).map_err(StoreError::Invalid)?;
            validate_files(&submission.files).map_err(StoreError::Invalid)?;
            let exists:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",[b.project_id.to_string()],|r|r.get(0))?;if !exists{return Err(StoreError::NotFound);}
            let now=super::super::unix_ms();
            let mut t=if let Some(id)=b.id {
                let t=super::relational::load_ticket(tx,id)?;
                if t.project_id!=b.project_id{return Err(StoreError::WorkConflict);}
                if legacy && !t.files.is_empty() { return Err(StoreError::Invalid("Dieser Client kann Datei-Anhänge nicht bearbeiten; Desktop-Aufgabendialog verwenden")); }
                if t.revision!=b.expected_revision{return Err(StoreError::RevisionConflict(t.revision));}
                if !editable(tx,&t)? {return Err(StoreError::Invalid("Aufgabe bereits verarbeitet; neuen Prompt als Folgeaufgabe speichern"));}
                let held:Option<String>=tx.query_row("SELECT token FROM task_edits WHERE ticket_id=$1 AND expires_ms>$2",params![id.to_string(),now],|r|r.get(0)).optional()?;
                if held.is_some() && held!=submission.edit_token.map(|id|id.to_string()) {return Err(StoreError::Invalid("Bearbeitung gehört zu einem anderen Entwurf"));}
                t
             }else{if b.expected_revision!=Revision(0){return Err(StoreError::RevisionConflict(Revision(0)));}Ticket{state_changed_unix_ms:now,key:super::numbering::next_reference(tx,b.project_id)?,draft:false,files:vec![],execution_command:None,requested_session:None,requested_runner:None,session_prompt_request:None,routing_note:String::new(),intent_title:None,intent_title_requested_unix_ms:None,id:TicketId::new(),project_id:b.project_id,revision:Revision(0),title:String::new(),description:String::new(),acceptance_criteria:String::new(),priority:1,status:TicketState::Backlog,created_unix_ms:now,updated_unix_ms:now,depends_on:vec![],prompt:None,images:vec![]}};
              if let Some(selection) = submission.runner_selection {
                  if let Some(runner) = selection.runner_id {
                      if t.requested_runner != Some(runner) || t.execution_command.is_none() {
                          super::runner_identities::require_intents(tx,runner)?;
                      }
                     let registered: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM runner_identities WHERE id=$1 AND NOT removed)",
                         [runner.to_string()], |r| r.get(0))?;
                     if !registered && t.requested_runner != Some(runner) {
                         return Err(StoreError::Invalid("Gewählter Runner ist nicht mehr registriert. Einen anderen Runner oder Auto Runner wählen."));
                     }
                 }
                  if t.requested_runner != selection.runner_id {
                      // Re-evaluate only unassigned work; never migrate a native
                      // session or reuse a decision made for the old Runner.
                      tx.execute("DELETE FROM task_routing WHERE ticket_id=$1",[t.id.to_string()])?;
                  }
                  t.requested_runner = selection.runner_id;
             }
             let title_input = if b.id.is_some() { super::routing::title_input_event(tx, t.id)? } else { None };
              let saved_input = if !draft {
                 title_input.map(|seq| super::routing::saved_title_input(tx, seq)).transpose()?
             } else { None };
             let source = saved_input.as_ref().unwrap_or(&t);
              let replace_title = !draft && !same_title_input(
                 (source.prompt.as_deref(), &source.images, &source.files),
                 (Some(&b.prompt), &b.images, &submission.files),
             );
             if replace_title {
                 // A still-streaming title for the previous input must not release the edited intent.
                 if b.id.is_some() {
                     tx.execute("DELETE FROM task_title_runs WHERE ticket_id=$1", [t.id.to_string()])?;
                     super::mcp::clear_inferred(tx, t.id)?;
                 }
                 t.intent_title = None;
                 t.intent_title_requested_unix_ms = None;
             }
              let request_title = status != TicketState::Done && t.intent_title.is_none()
                  && (replace_title || (title_input.is_none() && (draft || t.intent_title_requested_unix_ms.is_none())))
                  && (!draft || !b.prompt.trim().is_empty());
             if request_title {
                 t.intent_title_requested_unix_ms = Some(now);
             }
             t.draft = draft;
             t.status = status;
            t.session_prompt_request = None;
            t.files = submission.files.clone();
            t.title=b.prompt.lines().next().unwrap_or("").chars().take(80).collect();if t.title.trim().is_empty(){t.title=if !submission.files.is_empty() { "Dateiaufgabe" } else { "Bildaufgabe" }.into();}
            t.description=b.prompt.clone();t.prompt=Some(b.prompt.clone());t.images=b.images.clone();t.revision.0+=1;t.updated_unix_ms=now;
              t.requested_session=None;t.routing_note=routing_note.into();
               let models = super::models::for_task(tx, t.id, t.project_id, implementer, t.draft)?;
               let repo_skills = super::skills::selected(tx, t.project_id)?;
                 let optional_mcps = super::mcp::submission_optional(
                     tx, t.project_id, t.id, requested_mcps, b.id.is_none(),
                 )?;
                let local_mcps = super::mcp::resolve(tx, t.project_id, &optional_mcps)?;
               super::relational::save_ticket(tx,&mut t)?;
               match submission.grill_me {
                   Some(true) => { tx.execute("INSERT INTO intent_interviews(ticket_id) VALUES($1) ON CONFLICT DO NOTHING", [t.id.to_string()])?; }
                   Some(false) => { tx.execute("DELETE FROM intent_interviews WHERE ticket_id=$1", [t.id.to_string()])?; }
                   None => {}
               }
              if let Some(enabled) = super::intent_knowledge::submission_setting(b.id.is_none(), submission.include_project_knowledge) {
                  super::intent_knowledge::configure(tx, t.id, enabled)?;
              }
              if !t.draft {
                  super::skills::pin(tx, t.id, &repo_skills)?;
               }
               super::mcp::pin(tx, t.id, local_mcps, optional_mcps)?;
             if let Some(models) = models {
                 super::models::save_ticket(tx, t.id, &models)?;
             }
            tx.execute("DELETE FROM task_edits WHERE ticket_id=$1",[t.id.to_string()])?;
            if !t.draft && legacy { super::scheduler::activate_prompts(tx,t.project_id)?; }
             let saved_event = append_event(tx, "task.saved", &t.id.to_string(), &t)?;
             if request_title {
                 tx.execute("UPDATE tickets SET title_input_event=$2 WHERE id=$1",
                     params![t.id.to_string(), saved_event])?;
             }
              if let Some((chat, snapshot)) = chat { super::directs::finish_conversion(tx,chat,&t,snapshot)?; }
            Ok(t)
}

fn submission_state(draft: bool) -> (TicketState, &'static str) {
    match draft {
        true => (TicketState::Draft, "Entwurf — noch nicht freigegeben"),
        false => (TicketState::Backlog, "Für eine neue Session eingereiht"),
    }
}

pub(super) fn interview_enabled(db: &Connection, ticket: TicketId) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM intent_interviews WHERE ticket_id=$1)",
        [ticket.to_string()], |row| row.get(0))?)
}

type TitleInput<'a> = (Option<&'a str>, &'a [PromptImage], &'a [PromptFile]);

fn same_title_input(left: TitleInput<'_>, right: TitleInput<'_>) -> bool {
    left.0.map(str::trim) == right.0.map(str::trim) && left.1 == right.1 && left.2 == right.2
}

#[cfg(test)]
mod title_input_tests {
    use super::*;

    #[test]
    fn stateless_new_intent_submission_starts_in_draft_or_backlog() {
        assert_eq!(submission_state(true).0, TicketState::Draft);
        assert_eq!(submission_state(false).0, TicketState::Backlog);
    }

    #[test]
    fn title_input_ignores_outer_whitespace_but_detects_attachment_and_text_changes() {
        let files = [PromptFile::from_bytes("notes.txt".into(), b"original").unwrap()];
        let changed = [PromptFile::from_bytes("notes.txt".into(), b"replacement").unwrap()];
        let original = (Some("Fix search\nMore details"), &[][..], &files[..]);
        assert!(same_title_input(original, (Some("\n Fix search\nMore details \t"), &[], &files)));
        assert!(!same_title_input(original, (Some("Fix sync"), &[], &files)));
        assert!(!same_title_input(original, (original.0, &[], &changed)));
        assert!(!same_title_input(original, (original.0, &[], &[])));
    }
}

const LEGACY_EXECUTION_FAILED: &str = "OpenCode execution failed; inspect session history";
const ROLLOUT_GATEWAY_ERROR: &str = "Provider request failed with HTTP 404: 404 page not found";

fn legacy_rollout_interruption(db: &Connection, command: CommandId) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM
            (SELECT n.error_message_utf8 FROM archive_messages m JOIN archive_native n USING(sequence)
             WHERE m.command_id=$1 AND m.child_session_id IS NULL ORDER BY m.sequence DESC LIMIT 1) last
            WHERE last.error_message_utf8=convert_to($2,'UTF8'))",
        params![command.to_string(), ROLLOUT_GATEWAY_ERROR], |r| r.get(0))?)
}

// Execution recovery uses terminal command facts. Archive delivery is a
// separate background job and cannot authorize or delay the next native turn.
const STOPPED_RECOVERY_CANDIDATES: &str =
            "SELECT t.id FROM tickets t JOIN commands c ON c.id=t.execution_command
             LEFT JOIN command_agents ca ON ca.command_id=c.id
             JOIN command_results cr ON cr.command_id=c.id
              WHERE t.project_id=$1 AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued')
               AND t.status<>'state_unresolved'
               AND c.state='failed' AND c.kind='run_agent'
               AND COALESCE(ca.role,'') IN ('','implementer') AND NOT COALESCE(ca.read_only,false)
                AND (cr.session_stopped OR (
                    cr.agent_summary_utf8=convert_to($3,'UTF8')
                    AND EXISTS(SELECT 1 FROM
                        (SELECT n.error_message_utf8 FROM archive_messages m
                         JOIN archive_native n USING(sequence)
                         WHERE m.command_id=c.id AND m.child_session_id IS NULL ORDER BY m.sequence DESC LIMIT 1) last
                         WHERE last.error_message_utf8=convert_to($4,'UTF8')))
                    OR substring(cr.agent_summary_utf8 FROM 1 FOR octet_length(convert_to($5,'UTF8')))=convert_to($5,'UTF8')
                    OR substring(cr.agent_summary_utf8 FROM 1 FOR octet_length(convert_to($6,'UTF8')))=convert_to($6,'UTF8'))
                    AND (t.status IS DISTINCT FROM $2 OR cr.unsent_continuation)
               AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
               AND NOT EXISTS(SELECT 1 FROM draft_resets d WHERE d.stream_id=c.stream_id)
               AND NOT EXISTS(SELECT 1 FROM session_interrupts WHERE command_id=c.id)
               AND NOT EXISTS(SELECT 1 FROM runtime_terminations WHERE command_id=c.id)
               AND NOT EXISTS(SELECT 1 FROM session_closures WHERE root_command_id=COALESCE(ca.continuation_root,c.id))
               AND NOT EXISTS(SELECT 1 FROM controls WHERE stream_id=c.stream_id AND state!='released')
               AND NOT EXISTS(SELECT 1 FROM cancelled_prompts_without_session WHERE command_id=c.id)
              ORDER BY c.rowid NULLS FIRST,c.id LIMIT 25";

fn automatic_retry_allowed(failed: &RunnerCommand, legacy_outage: bool, explicitly_stopped: bool) -> bool {
    // Legacy terminal-result fallback, not managed-server crash recovery.
    // Native execution claims now keep interrupted turns ACCEPTED for every
    // role (including chats/read-only controllers). The Runner reattaches the
    // same turn; do not extend this prompt-producing fallback to those roles.
    // Otherwise native recovery and a new Factory continuation could both run.
    !explicitly_stopped && failed.state==CommandState::Failed && failed.kind==CommandKind::RunAgent
        && (resumable_interrupted_implementation(failed)
        || legacy_outage && !failed.requires_target_git() && is_implementer(failed)
            && failed.agent_spec.as_ref().is_some_and(|spec| !spec.read_only))
}

// Manual ownership prevents automatic review/publication, not recovery of a
// technical interruption. Stop authority comes from the user's durable actions.
const STOPPED_RECOVERY_BLOCKED: &str =
    "SELECT EXISTS(SELECT 1 FROM session_interrupts WHERE command_id=$1)
        OR EXISTS(SELECT 1 FROM runtime_terminations WHERE command_id=$1)
        OR EXISTS(SELECT 1 FROM session_closures WHERE root_command_id=$2)
        OR EXISTS(SELECT 1 FROM controls WHERE stream_id=$3 AND state!='released')
        OR EXISTS(SELECT 1 FROM cancelled_prompts_without_session WHERE command_id=$1)";

pub(super) fn stopped_recovery_blocked(tx: &Transaction<'_>, failed: &RunnerCommand) -> Result<bool> {
    Ok(tx.query_row(STOPPED_RECOVERY_BLOCKED,
        params![failed.id.to_string(),failed.session_root().to_string(),failed.stream_id.to_string()],
        |r|r.get(0))?)
}

#[cfg(test)]
mod stopped_recovery_tests {
    use super::*;

    fn interrupted() -> RunnerCommand {
        let id=CommandId::new();
        let mut command: RunnerCommand=serde_json::from_value(serde_json::json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
            "agent_spec":{"role":"","manual_turn":true,"defer_publication":true,
                "prompt":"Continue the implementation","profile":ExecutionProfile::default(),
                "continuation":{"root_command_id":CommandId::new(),"previous_command_id":CommandId::new()}}
        })).unwrap();
        command.result=Some(CommandOutput::Agent {agent:AgentProgress {
            session_id:command.session_id(),message_id:agent_message_id(id),phase:AgentPhase::Failed,
            summary:format!("{SESSION_STOPPED_PREFIX}\nOpenCode execution stopped; session, history and worktree retained. Queued prompts continue automatically."),
        }});
        command
    }

    #[test]
    fn stateless_continuation_assignment_fences_repeated_recovery_and_reassigned_runners() {
        let failed = interrupted();
        let owner = Workstream {
            id: failed.stream_id, project_id: ProjectId::new(), revision: Revision(1),
            goal: "Retain the implementation".into(), runner_id: failed.runner_id,
            ownership_epoch: failed.ownership_epoch, branch: "retained".into(),
            ticket_ids: vec![], status: StreamState::Failed, created_unix_ms: 1, checkpoint: None,
        };
        assert!(continuation_assignment_matches(Some(failed.id), &owner, &failed));
        let replacement = CommandId::new();
        for _ in 0..3 {
            assert!(!continuation_assignment_matches(Some(replacement), &owner, &failed),
                "The transaction's execution pointer prevents another replacement on later scheduler ticks");
        }
        assert!(!continuation_assignment_matches(None, &owner, &failed));
        for field in 0..3 {
            let mut changed = owner.clone();
            match field {
                0 => changed.id = StreamId::new(),
                1 => changed.runner_id = RunnerId::new(),
                _ => changed.ownership_epoch += 1,
            }
            assert!(!continuation_assignment_matches(Some(failed.id), &changed, &failed));
        }
    }

    #[test]
    fn stateless_stopped_manual_implementer_recovers_without_archive_or_provider_error() {
        let mut command=interrupted();
        for manual in [true,false] {
            for role in ["","implementer"] {
                let spec=command.agent_spec.as_mut().unwrap();
                spec.manual_turn=manual;
                spec.role=role.into();
                assert!(automatic_retry_allowed(&command,false,false),
                    "Manual ownership is not a stop request");
                assert!(!automatic_retry_allowed(&command,false,true),
                    "Even a recoverable interruption cannot override the user's stop");
            }
        }
        if let Some(CommandOutput::Agent {agent})=&mut command.result {
            agent.summary=PROVIDER_INTERRUPTED_SUMMARY.into();
        }
        assert!(automatic_retry_allowed(&command,false,false));
        assert!(!automatic_retry_allowed(&command,false,true));
    }

    #[test]
    fn stateless_stopped_recovery_does_not_repeat_completed_or_permanent_failures() {
        let original=interrupted();
        for role in ["reviewer","orchestrator",factory_protocol::directs::ROLE] {
            let mut command=original.clone();
            command.agent_spec.as_mut().unwrap().role=role.into();
            assert!(!automatic_retry_allowed(&command,false,false));
        }
        for state in [CommandState::Pending,CommandState::Accepted,CommandState::Succeeded] {
            let mut command=original.clone();
            command.state=state;
            assert!(!automatic_retry_allowed(&command,false,false));
        }
        let mut command=original.clone();
        command.agent_spec.as_mut().unwrap().read_only=true;
        assert!(!automatic_retry_allowed(&command,false,false));
        let mut command=original;
        if let Some(CommandOutput::Agent {agent})=&mut command.result {
            agent.summary="Invalid model configuration".into();
        }
        assert!(!automatic_retry_allowed(&command,false,false));
        assert!(automatic_retry_allowed(&command,true,false),"A separately verified legacy outage can resume");
        assert!(!automatic_retry_allowed(&command,true,true));
    }

    #[test]
    fn stateless_stopped_recovery_selection_is_archive_independent_and_fences_before_limit() {
        assert!(!STOPPED_RECOVERY_CANDIDATES.contains("archive_status"));
        assert!(!STOPPED_RECOVERY_CANDIDATES.contains("final_scan_complete"));
        let before_limit=STOPPED_RECOVERY_CANDIDATES.split("LIMIT 25").next().unwrap();
        for table in ["session_interrupts","runtime_terminations","session_closures","controls",
            "cancelled_prompts_without_session"] {
            assert!(before_limit.contains(table),"Stopped rows must not starve automatic recovery: {table}");
            assert!(STOPPED_RECOVERY_BLOCKED.contains(table),"Recheck user authority during admission: {table}");
        }
        let source=include_str!("tasks.rs");
        let admission=source.rsplit_once("\nfn retry_failed_inner(").unwrap().1;
        assert!(admission.contains("automatic_retry_allowed(&failed,legacy_outage,stopped_recovery_blocked(tx,&failed)?)"));
        let manual=admission.split("if automatic && continue_session").nth(1).unwrap()
            .split("if let Some(plan)").next().unwrap();
        assert!(manual.contains("Store::prompt_manual_session_in"));
        assert!(!manual.contains("PROVIDER_INTERRUPTED_SUMMARY"),
            "Manual conversations must use the same technical-interruption policy");
    }

    #[test]
    fn stateless_stopped_recovery_uses_the_same_session_model_resolution_as_rework() {
        // The resolver's decision table is tested in session_options. Bind both
        // automatic admission paths to it so recovery cannot restore old pins.
        let recovery = include_str!("tasks.rs")
            .rsplit_once("\npub(super) fn continue_failed_agent(").unwrap().1
            .split("\nfn retry_failed_inner(").next().unwrap();
        let rework = include_str!("validation.rs")
            .split("pub(super) fn dispatch(").nth(1).unwrap();
        for admission in [recovery, rework] {
            assert!(admission.contains("session_options::continuation_model(tx,"));
            assert!(!admission.contains("models::ticket(tx,"));
            assert!(admission.contains("Some(&model)"));
        }
    }
}

pub(super) fn recover_stopped(tx: &Transaction<'_>, project: ProjectId) -> Result<()> {
    let candidates = {
        super::relational::select_tickets(tx,
            STOPPED_RECOVERY_CANDIDATES,
             [project.to_string(), TicketState::RecoveryNeedsReply.code().into(), LEGACY_EXECUTION_FAILED.into(),
                 ROLLOUT_GATEWAY_ERROR.into(), MCP_EXECUTABLE_BLOCKER.into(), MCP_REMOTE_ACCESS_BLOCKER.into()])?
    };
    for ticket in candidates {
        let Some(previous) = ticket.execution_command else { continue; };
        let failed = super::command_storage::load(tx, previous)?;
        if stopped_recovery_blocked(tx,&failed)? { continue; }
        if blocked_mcp(&failed).is_none() && super::super::unix_ms().saturating_sub(failed.created_unix_ms) < 60_000 {
            continue;
        }
        tx.execute_batch("SAVEPOINT resume_stopped_intent")?;
        match retry_failed_inner(tx, ticket.id, &RetryTask {
            request_id: RequestId::new(), expected_revision: ticket.revision, previous_command: previous,
        }, true) {
            Ok(_) => {}
            Err(error @ (StoreError::Invalid(_) | StoreError::WorkConflict | StoreError::RevisionConflict(_))) => {
                tx.execute_batch("ROLLBACK TO resume_stopped_intent")?;
                let mut blocked = super::relational::load_ticket(tx, ticket.id)?;
                blocked.status = TicketState::RecoveryQueued;
                super::routing::note(tx, &mut blocked,
                    &format!("Factory konnte den Folgeauftrag noch nicht einreihen: {error:?}. Der bestehende Intent wird automatisch erneut versucht."))?;
            }
            Err(error) => return Err(error),
        }
        tx.execute_batch("RELEASE resume_stopped_intent")?;
    }
    Ok(())
}

pub(super) fn blocked_mcp(command: &RunnerCommand) -> Option<(&str, &str, &str)> {
    let Some(CommandOutput::Agent { agent }) = &command.result else { return None; };
    if command.state != CommandState::Failed || agent.phase != AgentPhase::Failed { return None; }
    let spec = command.agent_spec.as_ref()?;
    if let Some(id) = agent.summary.strip_prefix(MCP_EXECUTABLE_BLOCKER) {
        spec.local_mcps.iter().find(|mcp| mcp.id == id).map(|mcp| (mcp.id.as_str(), mcp.name.as_str(),
            "Programm fehlt oder ist nicht ausführbar. Prüfe den Programmpfad in den MCP-Einstellungen."))
    } else {
        let id = agent.summary.strip_prefix(MCP_REMOTE_ACCESS_BLOCKER)?;
        spec.remote_mcps.iter().find(|mcp| mcp.id == id).map(|mcp| (mcp.id.as_str(), mcp.name.as_str(),
            "Die Factory lehnt den Zugriff ab. Prüfe die Freigabe und Verbindung in den MCP-Einstellungen."))
    }
}

fn can_restart_mcp(tx: &Transaction<'_>, ticket: &Ticket, failed: &RunnerCommand) -> Result<bool> {
    if ticket.draft || ticket.execution_command != Some(failed.id) || failed.requires_target_git()
        || !is_implementer(failed) || failed.agent_spec.as_ref().is_none_or(|spec| spec.read_only || spec.continuation.is_some())
        || blocked_mcp(failed).is_none()
        || super::manual_sessions::held(tx, failed.stream_id)? { return Ok(false); }
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduler_runs WHERE ticket_id=$1 AND agent_id=$2)
        AND (SELECT id FROM commands WHERE stream_id=$3 ORDER BY rowid DESC NULLS LAST LIMIT 1)=$2
        AND NOT EXISTS(SELECT 1 FROM commands WHERE stream_id=$3 AND state IN ('pending','accepted'))
        AND NOT EXISTS(SELECT 1 FROM deleted_intents WHERE ticket_id=$1)",
        params![ticket.id.to_string(), failed.id.to_string(), failed.stream_id.to_string()], |r| r.get(0))?)
}

pub(super) fn can_skip_mcp(tx: &Transaction<'_>, ticket: &Ticket, failed: &RunnerCommand, mcp: &str) -> Result<bool> {
    if blocked_mcp(failed).is_none_or(|(id, _, _)| id != mcp) || !can_restart_mcp(tx, ticket, failed)? { return Ok(false); }
    Ok(true)
}

pub(super) fn retry_failed(tx: &Transaction<'_>, id: TicketId, body: &RetryTask) -> Result<Ticket> {
    retry_failed_inner(tx, id, body, false)
}

fn continuation_assignment_matches(current: Option<CommandId>, owner: &Workstream, failed: &RunnerCommand) -> bool {
    current == Some(failed.id) && owner.id == failed.stream_id
        && owner.runner_id == failed.runner_id && owner.ownership_epoch == failed.ownership_epoch
}

pub(super) fn continue_failed_agent(tx: &Transaction<'_>, ticket: &mut Ticket, failed: &RunnerCommand) -> Result<()> {
    let owner = super::work::stream(tx, failed.stream_id)?;
    if !continuation_assignment_matches(ticket.execution_command, &owner, failed)
        || failed.kind != CommandKind::RunAgent || failed.state != CommandState::Failed
        || owner.project_id != ticket.project_id || owner.ticket_ids.as_slice() != [ticket.id]
        || failed.requires_target_git()
        || failed.agent_spec.as_ref().is_none_or(|s| s.read_only || !matches!(s.role.as_str(), "" | "implementer"))
        || !matches!(&failed.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed)
        || !tx.query_row("SELECT id=$1 FROM commands WHERE stream_id=$2 ORDER BY rowid DESC NULLS LAST LIMIT 1",
            params![failed.id.to_string(), owner.id.to_string()], |r| r.get::<_, bool>(0))?
    {
        return Err(StoreError::WorkConflict);
    }
    let restart = missing_session::recovery_prompt(tx, failed)?;
    if !missing_session::lost_worker(failed) && tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM questions WHERE command_id=$1 AND state<>'answered')",
        [failed.id.to_string()], |r| r.get::<_, bool>(0))? {
        return Err(StoreError::WorkConflict);
    }
    let model = super::session_options::continuation_model(tx, failed)?;
    let skills = super::skills::for_ticket(tx, ticket.id, ticket.project_id)?;
    let mcps = super::mcp::for_ticket(tx, ticket.id, ticket.project_id)?;
    let mut next = Store::enqueue_intent_recovery(tx, owner.id, &EnqueueCommand {
        request_id: RequestId::new(), expected_revision: owner.revision, kind: CommandKind::RunAgent,
        prompt: Some(restart.clone().unwrap_or_else(|| INTENT_RECOVERY_PROMPT.into())),
    }, restart.is_none().then_some(failed.id), Some(&model), (&skills, &mcps), &ticket.key)?;
    if next.workspace_spec != failed.workspace_spec {
        return Err(StoreError::WorkConflict);
    }
    super::validation::defer_publication(tx, &mut next)?;
    tx.execute("UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2 AND agent_id=$3",
        params![next.id.to_string(), ticket.id.to_string(), failed.id.to_string()])?;
    ticket.execution_command = Some(next.id);
    // The continuation is already executable, not awaiting a new assignment.
    // A queued lifecycle lets source routing demote this running assignment.
    ticket.status = super::intent_state::implementation_state(next.kind, next.state, false, false);
    super::routing::note(tx, ticket, if restart.is_some() {
        "Die ursprüngliche OpenCode-Session fehlt. Neuer Kontext übernimmt im erhaltenen Arbeitsbereich die aktuellen Anweisungen und gleicht vorhandene Änderungen ab; frühere Aktionen werden nicht erneut zugestellt."
    } else { INTENT_CONTINUED_AFTER_FAILURE_NOTE })?;
    event(tx, "task.session_recovered", ticket.id.to_string(), &serde_json::json!({
        "ticket":ticket,"previous_command":failed.id,"command":next.id
    }))
}

pub(super) fn recover_lost_worker(tx: &Transaction<'_>, ticket: &mut Ticket, failed: &RunnerCommand) -> Result<bool> {
    if !missing_session::lost_worker(failed) { return Ok(false); }
    if stopped_recovery_blocked(tx, failed)? { return Ok(true); }
    continue_failed_agent(tx, ticket, failed)?;
    Ok(true)
}

fn retry_failed_inner(tx: &Transaction<'_>, id: TicketId, body: &RetryTask, automatic: bool) -> Result<Ticket> {
    super::draft_resets::require_not_resetting(tx, id)?;
    let mut ticket=super::relational::load_ticket(tx,id)?;
    if ticket.status==TicketState::StateUnresolved {
        return Err(StoreError::Invalid("Altzustand zuerst im Originalverlauf prüfen und über die ausdrückliche Zustand-Klären-Aktion neu einreihen; nicht automatisch wiederholen."));
    }
    if ticket.revision != body.expected_revision {
        return Err(StoreError::RevisionConflict(ticket.revision));
    }
    if ticket.draft || !matches!(ticket.status.lifecycle(), TicketState::InProgress | TicketState::RecoveryQueued)
        || ticket.execution_command != Some(body.previous_command) {
        return Err(StoreError::Invalid("Intent hat keinen erneut einreihbaren fehlgeschlagenen Auftrag"));
    }
    let failed=super::command_storage::load(tx,body.previous_command)?;
    if !automatic && super::validation::retry(tx, &mut ticket, &failed)? {
        return Ok(ticket);
    }
    let owner = super::work::stream(tx, failed.stream_id)?;
    let latest: String = tx.query_row("SELECT id FROM commands WHERE stream_id=$1 ORDER BY rowid DESC NULLS LAST LIMIT 1",
        [owner.id.to_string()], |r| r.get(0))?;
    if failed.state != CommandState::Failed || latest != failed.id.to_string()
        || failed.agent_spec.as_ref().is_some_and(|s| s.role == MERGER_ROLE)
        || failed.runner_id != owner.runner_id || failed.ownership_epoch != owner.ownership_epoch
        || owner.project_id != ticket.project_id
        || !matches!(failed.kind, CommandKind::PrepareWorkspace | CommandKind::TargetGit | CommandKind::RunAgent)
    {
        return Err(StoreError::WorkConflict);
    }
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM questions WHERE command_id=$1 AND state<>'answered')",
        [failed.id.to_string()], |r| r.get::<_,bool>(0))?
    {
        return Err(StoreError::Invalid("Offene Fragen zuerst beantworten"));
    }
    if let Some((mcp_id, _, _)) = blocked_mcp(&failed) {
        if can_restart_mcp(tx, &ticket, &failed)? {
            let mut selected = super::mcp::task_optional(tx, id)?;
            selected.retain(|id| id != mcp_id);
            let mut profile = super::mcp::resolve(tx, ticket.project_id, &selected)?;
            super::mcp::omit(&mut profile, mcp_id);
            tx.execute("DELETE FROM intent_inferred_mcps WHERE ticket_id=$1 AND mcp_id=$2",
                params![id.to_string(),mcp_id])?;
            super::mcp::pin(tx, id, profile, selected)?;
            let prompt: String = tx.query_row("SELECT prompt FROM scheduler_runs WHERE ticket_id=$1 AND agent_id=$2",
                params![id.to_string(), failed.id.to_string()], |r| r.get(0))?;
            tx.execute("DELETE FROM task_routing WHERE ticket_id=$1", [id.to_string()])?;
            queue_fresh_worktree(tx, &mut ticket, failed.id, &prompt)?;
            return Ok(ticket);
        }
    }
    if !automatic && is_implementer(&failed) && !failed.requires_target_git()
        && !super::manual_sessions::held(tx, owner.id)?
        && matches!(&failed.result, Some(CommandOutput::Agent { agent }) if workspace_identity_failure(&agent.summary))
    {
        let prompt: String = tx.query_row("SELECT prompt FROM scheduler_runs WHERE ticket_id=$1 AND agent_id=$2",
            params![id.to_string(), failed.id.to_string()], |row| row.get(0))?;
        queue_fresh_worktree(tx, &mut ticket, failed.id, &prompt)?;
        return Ok(ticket);
    }
    let pins = super::models::ticket(tx, id)?;
    let skills = super::skills::for_ticket(tx, id, ticket.project_id)?;
    let mcps = super::mcp::for_ticket(tx, id, ticket.project_id)?;
    let mut git = failed.workspace_spec.as_ref().and_then(|s| s.target_git.clone());
    let legacy_outage = automatic
        && matches!(&failed.result, Some(CommandOutput::Agent { agent }) if agent.summary == LEGACY_EXECUTION_FAILED)
        && legacy_rollout_interruption(tx, failed.id)?;
    let continue_session = (session_stopped_without_result(&failed.result) || legacy_outage) && git.is_none();
    if !automatic && continue_session && is_implementer(&failed)
        && failed.agent_spec.as_ref().is_some_and(|spec| !spec.read_only)
        && !super::manual_sessions::held(tx, owner.id)?
    {
        tx.execute("DELETE FROM scheduler_runs WHERE ticket_id=$1", [id.to_string()])?;
        tx.execute("DELETE FROM stream_tickets WHERE ticket_id=$1", [id.to_string()])?;
        tx.execute("DELETE FROM task_routing WHERE ticket_id=$1", [id.to_string()])?;
        ticket.execution_command = None;
        ticket.requested_session = None;
        ticket.session_prompt_request = None;
        ticket.status = TicketState::Backlog;
        ticket.routing_note = "Wartet auf Orchestrator".into();
        super::scheduler::save_ticket(tx, &mut ticket)?;
        event(tx, "task.retried", id.to_string(), &serde_json::json!({"previous_command":failed.id, "fresh_session":true}))?;
        return Ok(ticket);
    }
    if automatic && !automatic_retry_allowed(&failed,legacy_outage,stopped_recovery_blocked(tx,&failed)?)
    {
        return Err(StoreError::WorkConflict);
    }
    if automatic && continue_session {
        if super::manual_sessions::held(tx, owner.id)? {
            // Preserve manual ownership, session identity and workspace. The
            // durable stop/pause guard above, not ownership, controls admission.
            let (_, updated) = Store::prompt_manual_session_in(tx, failed.session_root(), &PromptSession {
                request_id: body.request_id, prompt: INTENT_RECOVERY_PROMPT.into(),
                images: Vec::new(), files: Vec::new(),
            }, false)?;
            return Ok(updated);
        }
        continue_failed_agent(tx, &mut ticket, &failed)?;
        return Ok(ticket);
    }
    if let Some(plan) = &mut git { plan.resume = true; }
    let mut next = if failed.kind == CommandKind::PrepareWorkspace {
        Store::enqueue_workspace_retry(tx, &owner, &failed, body.request_id)?
    } else { Store::enqueue_with_pins(tx, owner.id, &EnqueueCommand {
        request_id: body.request_id, expected_revision: owner.revision, kind: failed.kind,
        prompt: (failed.kind == CommandKind::RunAgent).then(|| {
            if automatic {
                embedded_prompt!("implementer/retry-intent.md",
                    intent = ticket.prompt.as_deref().unwrap_or(&ticket.description),
                    previous_outcome = serde_json::to_string(&failed.result).unwrap_or_default())
            } else if continue_session {
                embedded_prompt!("implementer/continue-failed-intent.md").into()
            } else {
                embedded_prompt!("implementer/retry-intent.md",
                    intent = ticket.prompt.as_deref().unwrap_or(&ticket.description),
                    previous_outcome = serde_json::to_string(&failed.result).unwrap_or_default())
            }
        }),
    }, (continue_session && !automatic).then_some(failed.id), "", pins.as_ref().and_then(|m| m.implementer.as_ref()), Some((&skills, &mcps)), git, false,
        (failed.kind != CommandKind::PrepareWorkspace).then_some(failed.intent_key.as_deref().unwrap_or(&ticket.key)))? };
    let normalized = |spec: &Option<WorkspaceSpec>| {
        let mut spec = spec.clone();
        if let Some(plan) = spec.as_mut().and_then(|s| s.target_git.as_mut()) { plan.resume = false; }
        spec
    };
    if normalized(&next.workspace_spec) != normalized(&failed.workspace_spec) {
        return Err(StoreError::Invalid("Projektkonfiguration geändert; Wiederholung mit alter Zuordnung nicht sicher"));
    }
    if let (Some(old), Some(new)) = (&failed.agent_spec, &next.agent_spec) {
        if old.read_only || old.profile != new.profile || !skills.matches(old) {
            return Err(StoreError::Invalid("Ausführungsprofil geändert; Wiederholung nicht sicher"));
        }
    }
    if let Some(spec) = &mut next.agent_spec {
        spec.user_prompt = Some(if continue_session && !automatic {
            String::new()
        } else {
            ticket.prompt.clone().unwrap_or_else(|| ticket.description.clone())
        });
        super::work::save_command(tx, &next, "pending")?;
    }
    super::validation::defer_publication(tx, &mut next)?;
    if failed.kind == CommandKind::PrepareWorkspace {
        tx.execute("UPDATE scheduler_runs SET prepare_id=$1 WHERE ticket_id=$2 AND prepare_id=$3 AND agent_id IS NULL",
            params![next.id.to_string(),id.to_string(),failed.id.to_string()])?;
    } else {
        tx.execute("UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2 AND agent_id=$3",
            params![next.id.to_string(),id.to_string(),failed.id.to_string()])?;
    }
    ticket.execution_command = Some(next.id);
    ticket.status = if next.kind==CommandKind::PrepareWorkspace {TicketState::ImplementationPreparing}
        else {TicketState::ImplementationStarting};
    ticket.revision.0 += 1;
    ticket.updated_unix_ms = super::super::unix_ms();
    ticket.routing_note = if automatic {
        "Factory setzt den Intent in einer neuen Session auf demselben Worktree fort."
    } else {
        "Intent erneut eingereiht; vorhandene Ergebnisse werden vor Wiederholung geprüft"
    }.into();
    super::relational::save_ticket_header(tx,&mut ticket)?;
    event(tx, if automatic { "task.session_recovered" } else { "task.retried" }, id.to_string(), &serde_json::json!({
        "ticket":ticket,"previous_command":failed.id,"command":next.id
    }))?;
    Ok(ticket)
}
