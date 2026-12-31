//! An operator-authorized discard is fenced before the Runner touches its files.
use super::*;

pub(super) fn retired(tx: &Connection, stream: StreamId) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM draft_resets WHERE stream_id=$1)",
        [stream.to_string()],
        |row| row.get(0),
    )?)
}

pub(super) fn require_not_resetting(tx: &Connection, ticket: TicketId) -> Result<()> {
    let pending = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM draft_resets WHERE ticket_id=$1 AND completed=0)",
        [ticket.to_string()],
        |row| row.get::<_, bool>(0),
    )?;
    if pending {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}

fn load_ticket(tx: &Transaction<'_>, id: TicketId) -> Result<Ticket> {
    super::relational::select_tickets(
        tx,
        "SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
         WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        [id.to_string()],
    )?
    .pop()
    .ok_or(StoreError::NotFound)
}

impl Store {
    pub fn return_intent_to_draft(
        &self,
        id: TicketId,
        body: ReturnIntentToDraft,
    ) -> Result<DraftReset> {
        self.return_intent_to_draft_with_mergers(id, body, &[])
    }

    pub(crate) fn return_intent_to_draft_with_mergers(
        &self,
        id: TicketId,
        body: ReturnIntentToDraft,
        supported: &[RunnerId],
    ) -> Result<DraftReset> {
        let result = self.mutate(body.request_id, &format!("task.return_to_draft/{id}"), &body, |tx| {
            let mut ticket = load_ticket(tx, id)?;
            if body.expected_revision != ticket.revision {
                return Err(StoreError::RevisionConflict(ticket.revision));
            }
            if ticket.draft || !matches!(ticket.status.lifecycle(), TicketState::InProgress | TicketState::RecoveryQueued)
                || ticket.execution_command != Some(body.previous_command) {
                return Err(StoreError::WorkConflict);
            }
            require_not_resetting(tx, id)?;
            super::tasks::require_no_publication_recovery(tx, ticket.project_id)?;
            let command=super::command_storage::load(tx,body.previous_command)?;
            let mut owner = super::work::stream(tx, command.stream_id)?;
            let root = command.session_root();
            if command.kind != CommandKind::RunAgent
                || command.requires_target_git()
                || command.agent_spec.as_ref().is_none_or(|spec| spec.read_only || !spec.role.is_empty())
                || !matches!(&command.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed
                    || (agent.phase == AgentPhase::Succeeded && command_publication_blocked(&command)))
                || !matches!(command.state, CommandState::Failed | CommandState::Succeeded)
                || owner.project_id != ticket.project_id || !owner.ticket_ids.contains(&ticket.id)
                || owner.runner_id != command.runner_id || owner.ownership_epoch != command.ownership_epoch
                || retired(tx, owner.id)?
                || owner.checkpoint.is_some()
                || super::validation::awaiting(tx, owner.id)?
                || super::termination::active(tx, owner.id)?
                || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
            {
                return Err(StoreError::WorkConflict);
            }
            let merger_commands = later_mergers(tx, &command, supported)?;
            if !tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$1
                    AND final_scan_complete)",
                    [command.id.to_string()], |row| row.get::<_, bool>(0))?
                || tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",
                    [owner.id.to_string()], |row| row.get::<_, bool>(0))?
                 || tx.query_row("SELECT EXISTS(SELECT 1 FROM questions q JOIN commands c ON c.id=q.command_id WHERE c.stream_id=$1
                     AND q.state IN ('pending','rejected','answer_queued'))",
                     [owner.id.to_string()], |row| row.get::<_, bool>(0))?
            {
                return Err(StoreError::WorkConflict);
            }
            let related = {
                super::relational::select_tickets(tx,"SELECT t.id FROM tickets t WHERE t.project_id=$1 AND t.id<>$2
                    AND (t.requested_session=$3
                        OR EXISTS(SELECT 1 FROM stream_tickets st WHERE st.ticket_id=t.id AND st.stream_id=$4))
                    AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
                    AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                    params![ticket.project_id.to_string(),id.to_string(),root.to_string(),owner.id.to_string()])?
            };
            for mut other in related {
                if other.execution_command.is_some() || !matches!(other.status.lifecycle(), TicketState::Backlog | TicketState::Ready) {
                    return Err(StoreError::Invalid("Eine andere Ausführung nutzt den Worktree noch"));
                }
                other.requested_session = None;
                other.session_prompt_request = None;
                other.routing_note = if other.draft { "Entwurf — noch nicht freigegeben" }
                    else { "Die bisherige Session wird verworfen; Orchestrator ordnet den Intent neu zu." }.into();
                detach(tx, &mut owner, other.id)?;
                super::scheduler::save_ticket(tx, &mut other)?;
            }
            let reset = DraftReset {
                request_id: body.request_id, ticket_id: id, command_id: command.id, root_id: root,
                stream_id: owner.id, ownership_epoch: owner.ownership_epoch, merger_commands,
            };
            super::workflow_storage::save_draft_reset(tx, owner.runner_id, &reset)?;
            let closure = SessionClosure {
                request_id: body.request_id, root_command_id: root, last_command_id: command.id,
                session_id: command.session_id(), reason: DISCARDED_SESSION_REASON.into(),
                closed_unix_ms: super::super::unix_ms(),
            };
            save_closure(tx, &closure)?;
            for id in &reset.merger_commands {
                save_closure(tx, &SessionClosure {
                    root_command_id: *id, last_command_id: *id, session_id: agent_session_id(*id),
                    ..closure.clone()
                })?;
            }
            ticket.status = TicketState::RecoveryQueued;
            ticket.routing_note = "Zurück zum Entwurf: Runner muss Session und Worktree noch verwerfen.".into();
            super::scheduler::save_ticket(tx, &mut ticket)?;
            super::work::save_stream(tx, &mut owner, StreamState::Blocked)?;
            event(tx, "intent.draft_reset_requested", id.to_string(), &reset)?;
            Ok(reset)
        });
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub fn pending_draft_reset(&self, runner: RunnerId) -> Result<Option<DraftReset>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(super::workflow_storage::query_draft_resets(
            &db,
            "SELECT d.request_id,d.ticket_id,d.command_id,d.root_id,d.stream_id,
                d.ownership_epoch::text AS ownership_epoch,d.completed<>0 AS is_completed
             FROM draft_resets d JOIN streams s ON s.id=d.stream_id
             WHERE d.runner_id=$1 AND d.completed=0 AND s.runner_id=$1
               AND s.ownership_epoch=d.ownership_epoch
             ORDER BY d.rowid NULLS FIRST LIMIT 1",
            [runner.to_string()],
        )?
        .pop()
        .map(|(d, _)| d))
    }

    pub fn confirm_draft_reset(&self, runner: RunnerId, request: RequestId) -> Result<Ticket> {
        self.confirm_draft_reset_with_mergers(runner, request, false)
    }

    pub(crate) fn confirm_draft_reset_with_mergers(
        &self,
        runner: RunnerId,
        request: RequestId,
        mergers: bool,
    ) -> Result<Ticket> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (reset, completed) = super::workflow_storage::query_draft_resets(
            &tx,
            "SELECT request_id,ticket_id,command_id,root_id,stream_id,
                ownership_epoch::text AS ownership_epoch,completed<>0 AS is_completed
             FROM draft_resets WHERE request_id=$1 AND runner_id=$2",
            params![request.to_string(), runner.to_string()],
        )?
        .pop()
        .ok_or(StoreError::NotFound)?;
        if !mergers && !reset.merger_commands.is_empty() {
            return Err(StoreError::WorkConflict);
        }
        let mut ticket = load_ticket(&tx, reset.ticket_id)?;
        if !completed {
            let mut owner = super::work::stream(&tx, reset.stream_id)?;
            if owner.runner_id != runner
                || owner.ownership_epoch != reset.ownership_epoch
                || ticket.execution_command != Some(reset.command_id)
                || ticket.status != TicketState::RecoveryQueued
            {
                return Err(StoreError::WorkConflict);
            }
            detach(&tx, &mut owner, ticket.id)?;
            super::work::save_stream(&tx, &mut owner, StreamState::Blocked)?;
            ticket.status = TicketState::Draft;
            ticket.draft = true;
            ticket.execution_command = None;
            ticket.requested_session = None;
            ticket.session_prompt_request = None;
            ticket.routing_note = "Entwurf — noch nicht freigegeben".into();
            super::scheduler::save_ticket(&tx, &mut ticket)?;
            tx.execute(
                "UPDATE draft_resets SET completed=1 WHERE request_id=$1",
                [request.to_string()],
            )?;
            event(
                &tx,
                "intent.returned_to_draft",
                ticket.id.to_string(),
                &ticket,
            )?;
        }
        tx.commit()?;
        self.wake_scheduler();
        Ok(ticket)
    }
}

fn save_closure(tx: &Transaction<'_>, closure: &SessionClosure) -> Result<()> {
    super::sessions::write_closure(tx, closure, super::sessions::ClosureConflict::Replace)?;
    Ok(())
}

fn later_mergers(
    tx: &Transaction<'_>,
    original: &RunnerCommand,
    supported: &[RunnerId],
) -> Result<Vec<CommandId>> {
    let later = super::command_storage::select(
        tx,
        "SELECT id FROM commands WHERE stream_id=$1
        AND rowid>(SELECT rowid FROM commands WHERE id=$2) ORDER BY rowid NULLS FIRST,id",
        params![original.stream_id.to_string(), original.id.to_string()],
    )?;
    let mut sources = std::collections::BTreeSet::from([original.id]);
    let mut mergers = Vec::new();
    for command in later {
        if !supported.contains(&original.runner_id) {
            return Err(StoreError::WorkConflict);
        }
        if command.kind != CommandKind::RunAgent
            || !matches!(
                command.state,
                CommandState::Failed | CommandState::Succeeded
            )
            || command.runner_id != original.runner_id
            || command.ownership_epoch != original.ownership_epoch
        {
            return Err(StoreError::WorkConflict);
        }
        let spec = command
            .agent_spec
            .as_ref()
            .ok_or(StoreError::WorkConflict)?;
        if spec.role == MERGER_ROLE && !spec.read_only && command.session_root() == command.id {
            let source = spec
                .prompt
                .lines()
                .next()
                .and_then(|line| line.strip_prefix(MERGE_PARENT_PREFIX))
                .and_then(|id| id.parse::<CommandId>().ok())
                .ok_or(StoreError::WorkConflict)?;
            if !sources.contains(&source) {
                return Err(StoreError::WorkConflict);
            }
            mergers.push(command.id);
        } else if mergers.is_empty()
            && spec.role.is_empty()
            && !spec.read_only
            && !command.requires_target_git()
            && command.session_root() == original.session_root()
            && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$1
                AND final_scan_complete)",
                [command.id.to_string()],
                |r| r.get::<_, bool>(0),
            )?
        {
            sources.insert(command.id);
        } else {
            return Err(StoreError::WorkConflict);
        }
    }
    if mergers.is_empty() && sources.len() > 1 {
        return Err(StoreError::WorkConflict);
    }
    Ok(mergers)
}

fn detach(tx: &Transaction<'_>, owner: &mut Workstream, ticket: TicketId) -> Result<()> {
    owner.ticket_ids.retain(|id| *id != ticket);
    tx.execute(
        "DELETE FROM stream_tickets WHERE stream_id=$1 AND ticket_id=$2",
        params![owner.id.to_string(), ticket.to_string()],
    )?;
    for table in ["scheduler_runs", "task_routing", "task_edits"] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE ticket_id=$1"),
            [ticket.to_string()],
        )?;
    }
    Ok(())
}
