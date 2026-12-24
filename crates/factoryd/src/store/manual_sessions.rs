use super::*;

fn defer_turn(previous_busy: bool, capacity_available: bool) -> bool {
    previous_busy || !capacity_available
}

#[cfg(test)]
mod admission_tests {
    use super::*;

    #[test]
    fn stateless_manual_messages_wait_for_both_the_predecessor_and_capacity() {
        assert!(defer_turn(true,true));
        assert!(defer_turn(true,false));
        assert!(defer_turn(false,false));
        assert!(!defer_turn(false,true));
        // A stored turn keeps its identity and continuation across repeated
        // scheduler ticks. Only the tick with both gates open can take it.
        let root=CommandId::new();
        let previous=CommandId::new();
        let turn=CommandId::new();
        let mut queued=Some((root,previous,turn));
        let mut delivered=Vec::new();
        for (busy,available) in [(true,true),(false,false),(false,false),(false,true),(false,true)] {
            if !defer_turn(busy,available) {
                if let Some(message)=queued.take() {delivered.push(message);}
            }
        }
        assert_eq!(delivered,vec![(root,previous,turn)]);
    }

    #[test]
    fn stateless_deferred_dispatch_keeps_assignment_and_consumes_only_after_queueing() {
        let source=include_str!("manual_sessions.rs");
        let dispatch=source.rsplit("pub(super) fn advance_deferred").next().unwrap()
            .split("impl Store").next().unwrap();
        assert!(dispatch.contains("ORDER BY rowid NULLS FIRST,root_id"));
        let capacity=dispatch.find("scheduler::capacity_available").unwrap();
        let queue=dispatch.find("Store::queue_command").unwrap();
        let assign=dispatch.find("assign_turn(tx").unwrap();
        let consume=dispatch.rfind("remove(tx)?").unwrap();
        assert!(capacity<queue && queue<assign && assign<consume);
        assert!(!dispatch.contains("StreamId::new()"));
        assert!(!dispatch.contains("CommandId::new()"));
    }

    #[test]
    fn stateless_followups_resume_automatically_independently_of_prompt_text() {
        let source = include_str!("manual_sessions.rs");
        let automatic = source.rsplit("pub(super) fn advance_recovered_implementations(").next().unwrap()
            .split("pub(super) fn hold_for_followup(").next().unwrap();
        assert!(automatic.contains("NOT a.discussion AND ar.final_scan_complete"));
        assert!(automatic.contains("has_deferred(tx,root)?"));
        assert!(automatic.contains("stopped_recovery_blocked(tx,&command)?"));
        assert!(!automatic.contains("a.manual_turn"));
        assert!(!automatic.contains("prompt_utf8"),
            "Neither recovery keywords nor arbitrary prompt text decide automatic ownership");
        assert!(automatic.contains("review_handoff_ready(&command)"));
        for prompt in ["continue", "Bitte zusätzlich Barrierefreiheit berücksichtigen.", "Interview fortsetzen?"] {
            let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
                "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
                "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
                "agent_spec":{"role":"implementer","manual_turn":true,"prompt":prompt,"profile":ExecutionProfile::default()}
            })).unwrap();
            for (phase, summary, ready) in [
                (AgentPhase::Succeeded, format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved"), true),
                (AgentPhase::Running, format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved"), false),
                (AgentPhase::Failed, format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved"), false),
                (AgentPhase::Succeeded, "Implementation finished without snapshot".into(), false),
                (AgentPhase::Succeeded, format!("{PUBLICATION_PREPARED_PREFIX}\n{SESSION_STOPPED_PREFIX}"), false),
            ] {
                command.result = Some(CommandOutput::Agent { agent: AgentProgress {
                    session_id:command.session_id(),message_id:agent_message_id(command.id),phase,summary,
                }});
                assert_eq!(review_handoff_ready(&command), ready, "{prompt}");
            }
        }
    }
}

pub(super) fn migrate_held_statuses(tx: &Transaction<'_>) -> Result<()> {
    let mut tickets = super::relational::select_tickets(tx,
        "SELECT t.id FROM tickets t WHERE t.status='manual_held'", [])?;
    for ticket in &mut tickets {
        if ticket.routing_note == "OpenCode-Session wird manuell geführt" {
            ticket.routing_note.clear();
        }
        super::scheduler::save_ticket(tx, ticket)?;
    }
    Ok(())
}

fn discussion_spec(command: &mut RunnerCommand) -> Result<()> {
    let spec = command.agent_spec.as_mut().ok_or(StoreError::Internal)?;
    spec.discussion = true;
    spec.read_only = true;
    spec.defer_publication = false;
    spec.factory_skills.clear();
    spec.repo_skills = None;
    spec.local_mcps.clear();
    spec.remote_mcps.clear();
    let input = embedded_prompt!("discussion/input.md");
    spec.user_prompt.get_or_insert_with(|| spec.prompt.clone());
    let prompt = &spec.prompt;
    spec.prompt = if spec.continuation.is_none() {
        format!("{DISCUSSION_INSTRUCTIONS}\n{DISCUSSION_REPOSITORY_INSTRUCTIONS}\n{input}\n\n{prompt}")
    } else {
        format!("{input}\n\n{prompt}")
    };
    Ok(())
}

pub(super) fn start_discussion(
    tx: &Transaction<'_>,
    cmd: &mut RunnerCommand,
    ticket: TicketId,
) -> Result<()> {
    discussion_spec(cmd)?;
    super::work::save_command(tx, cmd, "pending")?;
    tx.execute(
        "INSERT INTO manual_sessions(root_id,stream_id,ticket_id,held) VALUES($1,$2,$3,1)",
        params![
            cmd.id.to_string(),
            cmd.stream_id.to_string(),
            ticket.to_string()
        ],
    )?;
    Ok(())
}

pub(super) fn list(db: &Connection) -> Result<Vec<CommandId>> {
    let mut query = db.prepare(
        "SELECT m.root_id FROM manual_sessions m
        JOIN streams s ON s.id=m.stream_id JOIN active_projects p ON p.id=s.project_id
         JOIN tickets t ON t.id=m.ticket_id WHERE m.held=1
         AND EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
             WHERE c.id=t.execution_command AND a.discussion)
        AND factory_intent_lifecycle(t.status) NOT IN ('cancelled','done')
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
    )?;
    let rows = query.query_map([], |r| r.get::<_, String>(0))?;
    rows.map(|row| row?.parse().map_err(|_| StoreError::Internal))
        .collect()
}

pub(super) fn held(tx: &Connection, stream: StreamId) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM manual_sessions WHERE stream_id=$1 AND held=1)",
        [stream.to_string()],
        |r| r.get(0),
    )?)
}

pub(super) fn context(tx: &Transaction<'_>, root: CommandId) -> Result<(RunnerCommand, Workstream, Ticket)> {
    context_for_prompt(tx, root, false)
}

fn context_for_prompt(tx: &Transaction<'_>, root: CommandId, reopen: bool) -> Result<(RunnerCommand, Workstream, Ticket)> {
    let first=super::command_storage::load(tx,root)?;
    let owner = super::work::stream(tx, first.stream_id)?;
    let latest=super::command_storage::select(tx,"SELECT id FROM commands WHERE stream_id=$1
        ORDER BY rowid DESC NULLS LAST,id DESC LIMIT 1",[owner.id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
    if first.session_root() != root
        || latest.session_root() != root
        || !is_implementer(&latest)
        || latest.runner_id != owner.runner_id
        || latest.ownership_epoch != owner.ownership_epoch
        || !(implementer_needs_review_snapshot(&latest)
            || latest.agent_spec.as_ref().is_some_and(|s| s.discussion))
        || if reopen {
            super::input_purges::requested(tx, root)? || tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM session_closures WHERE root_command_id=$1 AND reason=$2)",
                params![root.to_string(), DISCARDED_SESSION_REASON], |r| r.get::<_, bool>(0),
            )?
        } else { super::sessions::closed(tx, root)? }
        || super::draft_resets::retired(tx, owner.id)?
        || super::termination::load(tx, latest.id)?.is_some()
        || super::tasks::deletion_stop_requested(tx, latest.id)?
    {
        return Err(StoreError::WorkConflict);
    }
    let ticket = super::relational::select_tickets(tx,
            "SELECT t.id FROM scheduler_runs r JOIN tickets t ON t.id=r.ticket_id
        JOIN active_projects p ON p.id=t.project_id
         WHERE r.stream_id=$1 AND r.agent_id=$2 AND t.execution_command=$2
         AND factory_intent_lifecycle(t.status) NOT IN ('cancelled','done')
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
             params![owner.id.to_string(), latest.id.to_string()])?
        .pop()
        .ok_or(StoreError::WorkConflict)?;
    if owner.ticket_ids.as_slice() != [ticket.id] {
        return Err(StoreError::Invalid("Diese historische Session gehört mehreren Intents. Der Verlauf bleibt lesbar; zur Umsetzung einen eigenen Intent starten."));
    }
    Ok((latest, owner, ticket))
}

pub(super) fn idle(tx: &Connection, cmd: &RunnerCommand) -> Result<bool> {
    // A terminal conversational receipt follows a durable local capture.
    // Remote archive delivery must not hold the next native turn hostage.
    Ok(
        !matches!(cmd.state, CommandState::Pending | CommandState::Accepted)
            && tx.query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM questions WHERE command_id=$1
            AND state IN ('pending','answer_queued','rejected'))",
                [cmd.id.to_string()],
                |r| r.get::<_, bool>(0),
            )?,
    )
}

/// A follow-up is part of automatic implementation. Once its turn and snapshot
/// have settled, release the scheduling fence without a user handoff.
pub(super) fn advance_recovered_implementations(tx: &Transaction<'_>,project:Option<ProjectId>) -> Result<()> {
    let scope=crate::background::project_scope(project,"t.project_id");
    let roots=tx.prepare(&format!("SELECT m.root_id FROM manual_sessions m
        JOIN tickets t ON t.id=m.ticket_id
        JOIN active_projects p ON p.id=t.project_id
        JOIN commands c ON c.id=t.execution_command AND c.stream_id=m.stream_id
        JOIN command_agents a ON a.command_id=c.id
        JOIN archive_status ar ON ar.command_id=c.id
        WHERE {scope} AND m.held=1 AND m.review_source IS NULL
          AND (factory_intent_lifecycle(t.status)='in_progress'
               OR (factory_intent_lifecycle(t.status)='validating'
                   AND EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=c.id AND e.kind='validation.snapshot_recovered')))
          AND NOT p.paused AND c.state IN ('succeeded','failed')
           AND NOT a.discussion AND ar.final_scan_complete
          AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
          AND NOT EXISTS(SELECT 1 FROM deferred_manual_turns d WHERE d.root_id=m.root_id AND d.state='pending')
          AND NOT EXISTS(SELECT 1 FROM controls k WHERE k.stream_id=m.stream_id AND k.state!='released')
          AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','answer_queued','rejected'))
          AND NOT EXISTS(SELECT 1 FROM session_closures sc WHERE sc.root_command_id=m.root_id)
         ORDER BY c.rowid,c.id LIMIT 25"))?
         .query_map([],|r|r.get::<_,String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    for root in roots {
        let root=root.parse().map_err(|_|StoreError::Internal)?;
        let (command,owner,mut ticket)=match context(tx,root) {
            Ok(context)=>context,
            Err(StoreError::WorkConflict|StoreError::NotFound)=>continue,
            Err(error)=>return Err(error),
        };
        if has_deferred(tx,root)? || !idle(tx,&command)?
            || !super::intent_inputs::review_ready(tx,command.id)?
            || super::tasks::stopped_recovery_blocked(tx,&command)?
            || super::controls::load(tx,owner.id)?.is_some_and(|c|c.state!=PauseState::Released) {
            continue;
        }
        if review_handoff_ready(&command) {
            tx.execute("UPDATE manual_sessions SET held=0,review_source=$1 WHERE root_id=$2 AND held=1",
                params![command.id.to_string(),root.to_string()])?;
            ticket.status=TicketState::Validating;
            ticket.routing_note.clear();
            super::scheduler::save_ticket(tx,&mut ticket)?;
            event(tx,"session.manual",root.to_string(),&false)?;
        } else if review_snapshot_retry_pending(&command) {
            if ticket.status!=TicketState::SnapshotRetry {
                ticket.status=TicketState::SnapshotRetry;
                ticket.routing_note=SNAPSHOT_RETRY_NOTE.into();
                super::scheduler::save_ticket(tx,&mut ticket)?;
            }
        } else {
            ticket.status=TicketState::RecoveryQueued;
            ticket.routing_note="Automatische Fortsetzung beendet, aber kein erfolgreicher Review-Snapshot vorhanden. Fehler im Session-Verlauf prüfen und die Session fortsetzen oder „Jetzt implementieren“ wählen.".into();
            super::scheduler::save_ticket(tx,&mut ticket)?;
            super::desktop::require_intent_attention(tx,&ticket,&ticket.routing_note)?;
        }
    }
    Ok(())
}

/// Serialize a continuation behind its predecessor. `held` is an internal
/// scheduling fence, released automatically after the follow-up's snapshot.
pub(super) fn hold_for_followup(tx: &Transaction<'_>, latest: &RunnerCommand, owner: &Workstream, ticket: &mut Ticket) -> Result<()> {
    if !ticket.status.permits("manual") {
        return Err(StoreError::WorkConflict);
    }
    let root = latest.session_root().to_string();
    tx.execute("INSERT INTO manual_sessions(root_id,stream_id,ticket_id,held)
        VALUES($1,$2,$3,1) ON CONFLICT(root_id) DO UPDATE SET ticket_id=excluded.ticket_id,held=1,review_source=NULL",
        params![root, owner.id.to_string(), ticket.id.to_string()])?;
    let reviewer: Option<String> = tx.query_row("SELECT reviewer_id FROM validations
        WHERE source_id=$1 AND retired=0", [latest.id.to_string()], |r| r.get(0)).optional()?;
    tx.execute("UPDATE validations SET retired=1 WHERE source_id=$1 AND retired=0", [latest.id.to_string()])?;
    if let Some(reviewer) = reviewer {
        super::questions::close(tx, reviewer.parse().map_err(|_| StoreError::Internal)?)?;
    }
    ticket.status = TicketState::InProgress;
    ticket.routing_note.clear();
    // Admission below consults this same canonical row, including Review fences.
    super::scheduler::save_ticket(tx,ticket)?;
    event(tx, "session.followup_pending", root, &true)
}

pub(super) fn has_deferred(tx: &Connection, root: CommandId) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM deferred_manual_turns WHERE root_id=$1
        AND state='pending')", [root.to_string()], |r| r.get(0))?)
}

pub(super) fn deferred_turns(tx: &Connection) -> Result<Vec<RunnerCommand>> {
    super::workflow_storage::query_deferred_turns(
        tx,
        "SELECT q.root_id FROM deferred_manual_turns q JOIN manual_sessions m ON m.root_id=q.root_id
         JOIN tickets t ON t.id=m.ticket_id JOIN active_projects p ON p.id=t.project_id
         WHERE m.held=1 AND factory_intent_lifecycle(t.status) NOT IN ('cancelled','done') ORDER BY q.rowid NULLS FIRST",
        [],
        false,
    )
}

fn assign_turn(tx: &Transaction<'_>, command: &RunnerCommand, ticket: &mut Ticket) -> Result<()> {
    let root = command.session_root();
    tx.execute("INSERT INTO manual_session_turns(command_id,root_id) VALUES($1,$2)",
        params![command.id.to_string(), root.to_string()])?;
    tx.execute("UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2",
        params![command.id.to_string(), ticket.id.to_string()])?;
    ticket.execution_command = Some(command.id);
    ticket.status = if command.agent_spec.as_ref().is_some_and(|s|s.discussion) {
        TicketState::DiscussionPreparing
    } else { TicketState::ImplementationStarting };
    super::scheduler::save_ticket(tx, ticket)?;
    event(tx, "session.manual_prompt", root.to_string(), &command.id)
}

pub(super) fn advance_deferred(tx: &Transaction<'_>,project:Option<ProjectId>) -> Result<()> {
    // Until the predecessor is settled, keep it as the Intent's execution.
    // Its questions, pause and cancellation must still target that execution.
    let rows = super::workflow_storage::query_deferred_turns(
        tx,
        &format!("SELECT root_id FROM deferred_manual_turns WHERE {} AND state='pending' ORDER BY rowid NULLS FIRST,root_id",
            project.map_or_else(||"TRUE".into(),|id|format!("EXISTS(SELECT 1 FROM commands scoped JOIN streams s ON s.id=scoped.stream_id
                WHERE scoped.id=deferred_manual_turns.root_id AND s.project_id='{id}')"))),
        [],
        true,
    )?;
    for mut command in rows {
        let root = command.session_root();
        let remove = |tx: &Transaction<'_>| super::workflow_storage::delete_deferred_turn(tx, root);
        let (previous, mut owner, mut ticket) = match context(tx, root) {
            Ok(value) => value,
            Err(StoreError::NotFound | StoreError::WorkConflict) => { remove(tx)?; continue; }
            Err(error) => return Err(error),
        };
        if !held(tx, owner.id)? || command.agent_spec.as_ref().and_then(|s| s.continuation.as_ref())
            .is_none_or(|c| c.previous_command_id != previous.id)
        {
            remove(tx)?;
            continue;
        }
        if matches!(previous.state, CommandState::Pending | CommandState::Accepted) { continue; }
        if !super::work::can_continue_after(&previous, false) {
            command.state = CommandState::Failed;
            super::workflow_storage::save_deferred_turn(tx, root, &command)?;
            ticket.status = TicketState::RecoveryQueued;
            ticket.routing_note = "Der Chat-Prompt wurde nicht gesendet: Die bisherige Session kann nicht fortgesetzt werden. Kopiere den Prompt aus dem Verlauf und starte den Intent in der Desktop-App über „Jetzt implementieren“ neu.".into();
            super::scheduler::save_ticket(tx, &mut ticket)?;
            super::desktop::require_intent_attention(tx, &ticket, &ticket.routing_note)?;
            continue;
        }
        if !idle(tx, &previous)? || super::termination::active(tx, owner.id)?
            || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
            || tx.query_row("SELECT paused FROM active_projects WHERE id=$1",
                [owner.project_id.to_string()], |r| r.get::<_, bool>(0))?
        { continue; }
        if !super::scheduler::capacity_available(tx, owner.project_id, Some(owner.id))? {
            if ticket.status != TicketState::ExecutionWaitingCapacity {
                super::scheduler::save_ticket(tx, &mut ticket)?;
            }
            continue;
        }
        Store::queue_command(tx, &mut owner, &mut command)?;
        assign_turn(tx, &command, &mut ticket)?;
        remove(tx)?;
    }
    Ok(())
}

impl Store {
    pub fn reopen_discussion_with_prompt(&self, id: TicketId, body: PromptSession) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("intent.discussion_prompt/{id}"), &body, |tx| {
            validate_prompt(&body)?;
            let mut ticket=super::relational::select_tickets(tx,"SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
                WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
            if !ticket.status.completed() || !ticket.status.permits("reopen") {return Err(StoreError::WorkConflict);}
            super::statistics::user_prompt(tx,body.request_id,"intent",&id.to_string())?;
            let current: Option<String> = tx.query_row("SELECT c.id FROM scheduler_runs r JOIN commands c ON c.id=r.agent_id
                WHERE r.ticket_id=$1", [id.to_string()], |r| r.get(0)).optional()?;
            let current = current.map(|id|super::command_storage::load(tx,
                id.parse().map_err(|_|StoreError::Internal)?)).transpose()?;
            if let Some(current) = &current {
                let root = current.session_root();
                if current.agent_spec.as_ref().is_some_and(|s| s.discussion)
                    && !super::sessions::closed(tx, root)?
                {
                    tx.execute_batch("SAVEPOINT reopen_discussion")?;
                    tx.execute("UPDATE manual_sessions SET held=1 WHERE root_id=$1 AND ticket_id=$2",
                        params![root.to_string(), id.to_string()])?;
                    ticket.status = TicketState::DiscussionNeedsDecision;
                    ticket.routing_note = DISCUSSION_OPEN_NOTE.into();
                    super::scheduler::save_ticket(tx, &mut ticket)?;
                    match Self::prompt_manual_session_in(tx, root, &body, false) {
                        Ok((_, updated)) => {
                            tx.execute_batch("RELEASE reopen_discussion")?;
                            return Ok(updated);
                        }
                        Err(StoreError::WorkConflict | StoreError::RevisionConflict(_)) => {
                            tx.execute_batch("ROLLBACK TO reopen_discussion; RELEASE reopen_discussion")?;
                            ticket=super::relational::load_ticket(tx,id)?;
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
            let mut history = if let Some(current) = &current {
                discussion_history(tx, &current.stream_id.to_string(), current)?
            } else { serde_json::json!({"turns": []}) };
            history["followup"] = serde_json::to_value(&body)?;
            tx.execute("DELETE FROM scheduler_runs WHERE ticket_id=$1", [id.to_string()])?;
            tx.execute("DELETE FROM stream_tickets WHERE ticket_id=$1", [id.to_string()])?;
            ticket.status = TicketState::DiscussionQueued;
            ticket.execution_command = None;
            ticket.requested_session = None;
            ticket.routing_note = DISCUSSION_OPEN_NOTE.into();
            super::scheduler::save_ticket(tx, &mut ticket)?;
            event(tx, "discussion.restart", id.to_string(), &history)?;
            Ok(ticket)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }

    pub fn set_discussion(&self, id: TicketId, body: SetDiscussion) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("intent.discussion/{id}"), &body, |tx| {
            let mut ticket=super::relational::select_tickets(tx,"SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
                WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
            if !body.action.clone().permitted_by(ticket.status) {return Err(StoreError::WorkConflict);}
            let assignment: Option<(String, String)> = tx.query_row("SELECT c.id,r.stream_id FROM scheduler_runs r
                JOIN commands c ON c.id=r.agent_id WHERE r.ticket_id=$1", [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            let (command, stream) = assignment.ok_or(StoreError::WorkConflict)?;
            let current=super::command_storage::load(tx,command.parse().map_err(|_|StoreError::Internal)?)?;
            let discussion = current.agent_spec.as_ref().is_some_and(|s| s.discussion);
            let mut kind = "discussion.state";
            let mut evidence = serde_json::Value::Null;
            match body.action {
                DiscussionAction::Resume if ticket.status == TicketState::DiscussionClosed => {
                    if discussion && !super::sessions::closed(tx, current.session_root())? {
                        tx.execute("UPDATE manual_sessions SET held=1 WHERE root_id=$1 AND ticket_id=$2",
                            params![current.session_root().to_string(), id.to_string()])?;
                        ticket.status = TicketState::DiscussionNeedsDecision;
                    } else {
                        kind = "discussion.restart";
                        evidence = discussion_history(tx, &stream, &current)?;
                        tx.execute("DELETE FROM scheduler_runs WHERE ticket_id=$1", [id.to_string()])?;
                        tx.execute("DELETE FROM stream_tickets WHERE ticket_id=$1", [id.to_string()])?;
                        ticket.status = TicketState::DiscussionQueued;
                        ticket.execution_command = None;
                        ticket.requested_session = None;
                    }
                    ticket.routing_note = DISCUSSION_OPEN_NOTE.into();
                }
                DiscussionAction::Close | DiscussionAction::Implement if discussion
                    && ticket.status == TicketState::DiscussionNeedsDecision
                    && current.state == CommandState::Succeeded && idle(tx, &current)? =>
                {
                    if matches!(body.action, DiscussionAction::Implement) {
                        queue_discussion_implementation(tx, &mut ticket, &current)?;
                        return Ok(ticket);
                    }
                    release_discussion(tx, &ticket, &current)?;
                    ticket.status = TicketState::DiscussionClosed;
                    ticket.routing_note = DISCUSSION_CLOSED_NOTE.into();
                }
                _ => return Err(StoreError::WorkConflict),
            }
            super::scheduler::save_ticket(tx, &mut ticket)?;
            event(tx, kind, id.to_string(), &evidence)?;
            Ok(ticket)
        });
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub fn set_session_manual(&self, root: CommandId, body: SetSessionManual) -> Result<bool> {
        if body.manual {
            return Err(StoreError::Invalid("Intents continue automatically; manual takeover is not supported"));
        }
        let result = self.mutate(body.request_id, &format!("session.manual/{root}"), &body, |tx| {
            let (latest, owner, mut ticket) = context(tx, root)?;
            if !ticket.status.permits("handoff") || ticket.status.is_discussion() {
                return Err(StoreError::WorkConflict);
            }
            if has_deferred(tx, root)? || !idle(tx, &latest)? || !review_handoff_ready(&latest) {
                return Err(StoreError::Invalid("Wait for a completed OpenCode turn with a review snapshot"));
            }
            // Retain the old release endpoint for existing clients. New
            // follow-ups release this fence automatically in the scheduler.
            tx.execute("INSERT INTO manual_sessions(root_id,stream_id,ticket_id,held,review_source)
                VALUES($1,$2,$3,0,$4) ON CONFLICT(root_id) DO UPDATE SET held=0,review_source=excluded.review_source",
                params![root.to_string(), owner.id.to_string(), ticket.id.to_string(), latest.id.to_string()])?;
            tx.execute("UPDATE validations SET retired=1 WHERE source_id=$1 AND retired=0
                AND EXISTS(SELECT 1 FROM commands c WHERE c.id=validations.reviewer_id AND c.state IN ('succeeded','failed'))",
                [latest.id.to_string()])?;
            super::delivery::clear(tx, ticket.id, "review")?;
            super::delivery::clear(tx, ticket.id, "rework")?;
            ticket.status = TicketState::Validating;
            ticket.routing_note.clear();
            event(tx, "session.manual", root.to_string(), &false)?;
            super::scheduler::save_ticket(tx, &mut ticket)?;
            Ok(body.manual)
        });
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub fn prompt_manual_session(
        &self,
        root: CommandId,
        body: PromptSession,
    ) -> Result<RunnerCommand> {
        self.prompt_manual_session_receipt(root, body).map(|receipt| receipt.command)
    }

    pub(crate) fn prompt_manual_session_receipt(&self, root: CommandId, body: PromptSession) -> Result<ManualPromptReceipt> {
        self.prompt_manual_session_receipt_when_idle(root,body,false)
    }

    pub(crate) fn prompt_manual_session_receipt_when_idle(&self, root: CommandId, body: PromptSession, require_idle: bool) -> Result<ManualPromptReceipt> {
        let result = self.mutate::<ManualPromptReceipt>(
            body.request_id,
            &format!("session.{}{root}",if require_idle {"idle_manual_prompt/"}else{"manual_prompt/"}),
            &body,
            |tx| {
                if require_idle && !idle(tx,&context_for_prompt(tx,root,true)?.0)? {return Err(StoreError::WorkConflict);}
                Self::prompt_manual_session_in(tx, root, &body, true).map(|(receipt, _)| receipt)
            },
        );
        if result.is_ok() { self.wake_scheduler(); }
        result
    }

    pub(super) fn prompt_manual_session_in(tx: &Transaction<'_>, root: CommandId, body: &PromptSession, _allow_handoff: bool) -> Result<(ManualPromptReceipt, Ticket)> {
        let (previous, mut owner, mut ticket) = context_for_prompt(tx, root, true)?;
        if ticket.status.blocks_implementation_prompt()
            || !ticket.status.permits("prompt") && !ticket.status.permits("manual") {
            return Err(StoreError::WorkConflict);
        }
        let discussion = ticket.status.is_discussion();
        let discussion_reply = discussion
            && previous.agent_spec.as_ref().is_some_and(|spec| spec.discussion)
            && (previous.state == CommandState::Succeeded
                || super::work::unsent_discussion_reply(&previous));
        let question_open = tx.query_row("SELECT EXISTS(SELECT 1 FROM questions q WHERE command_id=$1
                     AND NOT EXISTS(SELECT 1 FROM question_native n WHERE n.question_id=q.id
                         AND n.permission_action=convert_to($3,'UTF8'))
                     AND (state IN ('pending','answer_queued','rejected')
                         OR ($2 AND state='unknown')))",
            params![previous.id.to_string(), previous.state == CommandState::Accepted,FACTORY_HANDOFF_ACTION], |row| row.get::<_, bool>(0))?;
        let previous_busy = !discussion_reply && !idle(tx, &previous)?;
        if question_open || has_deferred(tx, root)? || discussion && previous_busy {
            return Err(StoreError::WorkConflict);
        }
        let deferred = defer_turn(previous_busy,
            super::scheduler::capacity_available(tx, owner.project_id, Some(owner.id))?);
        validate_prompt(body)?;
        super::statistics::user_prompt(tx,body.request_id,"intent",&ticket.id.to_string())?;
        super::sessions::reopen_for_prompt(tx, root, ticket.id)?;
        // Reopening increments the stream revision in this same transaction.
        // Enqueue must use that revision, not the pre-reopen context.
        owner = super::work::stream(tx, owner.id)?;
        super::agent_handoff::supersede(tx, root)?;
        if !held(tx, owner.id)? {
            hold_for_followup(tx, &previous, &owner, &mut ticket)?;
        }
        let spec = previous.agent_spec.as_ref().ok_or(StoreError::Internal)?;
        let model = super::session_options::continuation_model(tx, &previous)?;
        let skills = super::skills::selected(tx, owner.project_id)?
            .for_session_prompt(spec)
            .ok_or(StoreError::Invalid("Previous session skills are no longer available"))?;
        let mcps = super::session_options::mcps(tx, root, owner.project_id)?
            .unwrap_or_else(|| McpProfile::from_agent(spec));
        let mut command = Store::enqueue_manual_turn(
            tx,
            owner.id,
            &EnqueueCommand {
                request_id: body.request_id,
                expected_revision: owner.revision,
                kind: CommandKind::RunAgent,
                prompt: Some(body.prompt.clone()),
            },
            previous.id,
            &model,
            (&skills, &mcps),
            deferred,
            &ticket.key,
        )?;
        let spec = command.agent_spec.as_mut().ok_or(StoreError::Internal)?;
        spec.images = body.images.clone();
        spec.files = body.files.clone();
        if !discussion && previous.state == CommandState::Failed
            && body.prompt.trim().eq_ignore_ascii_case("continue")
            && !previous.requires_target_git()
            && previous.agent_spec.as_ref().is_some_and(|spec| !spec.read_only && spec.role.is_empty()) {
            // Older runners recognize only this established recovery prompt.
            // Preserve the actual user text for the transcript.
            spec.user_prompt = Some(body.prompt.clone());
            spec.prompt = INTENT_RECOVERY_PROMPT.into();
        }
        if discussion {
            discussion_spec(&mut command)?;
        } else {
            ticket.status = TicketState::InProgress;
            ticket.routing_note.clear();
        }
        if deferred {
            super::workflow_storage::save_deferred_turn(tx, root, &command)?;
            super::scheduler::save_ticket(tx, &mut ticket)?;
            event(tx, "session.manual_prompt_queued", root.to_string(), &command.id)?;
        } else {
            super::work::save_command(tx, &command, "pending")?;
            super::workflow_storage::delete_deferred_turn(tx, root)?;
            assign_turn(tx, &command, &mut ticket)?;
        }
        Ok((ManualPromptReceipt { command, waiting_for_previous: deferred }, ticket))
    }
}

pub(super) fn validate_prompt(body: &PromptSession) -> Result<()> {
    if body.prompt.trim().is_empty() && body.images.is_empty() && body.files.is_empty() {
        return Err(StoreError::Invalid("Prompt braucht Text oder Anhänge"));
    }
    validate_images(&body.images).map_err(StoreError::Invalid)?;
    validate_files(&body.files).map_err(StoreError::Invalid)
}

fn release_discussion(tx: &Connection, ticket: &Ticket, current: &RunnerCommand) -> Result<()> {
    tx.execute("UPDATE manual_sessions SET held=0 WHERE root_id=$1 AND ticket_id=$2",
        params![current.session_root().to_string(), ticket.id.to_string()])?;
    Ok(())
}

fn queue_discussion_implementation(
    tx: &Transaction<'_>, ticket: &mut Ticket, current: &RunnerCommand,
) -> Result<()> {
    let id = ticket.id.to_string();
    let evidence = discussion_history(tx, &current.stream_id.to_string(), current)?;
    release_discussion(tx, ticket, current)?;
    tx.execute("DELETE FROM scheduler_runs WHERE ticket_id=$1", [&id])?;
    tx.execute("DELETE FROM stream_tickets WHERE ticket_id=$1", [&id])?;
    ticket.status = TicketState::ImplementationQueued;
    ticket.execution_command = None;
    ticket.requested_session = None;
    ticket.routing_note = IMPLEMENT_DISCUSSION.into();
    super::scheduler::save_ticket(tx, ticket)?;
    event(tx, "discussion.implement", id, &evidence)?;
    Ok(())
}

fn discussion_history(
    tx: &Connection,
    stream: &str,
    current: &RunnerCommand,
) -> Result<serde_json::Value> {
    // A fresh session cannot recover decisions omitted from this handoff.
    let mut query = tx.prepare("SELECT COALESCE(a.user_prompt_utf8,a.prompt_utf8),
        r.agent_summary_utf8,c.id FROM commands c
        LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN command_results r ON r.command_id=c.id AND r.kind='agent'
        WHERE c.stream_id=$1 AND c.kind='run_agent'
          AND COALESCE(a.role,'') IN ('','implementer')
        ORDER BY c.rowid NULLS FIRST")?;
    let mut rows = query.query([stream])?;
    let mut turns = Vec::new();
    while let Some(row) = rows.next()? {
        let command: String = row.get(2)?;
        let answered = super::structured_storage::query_questions(
            tx,
            &format!(
                "SELECT {} FROM questions q WHERE q.command_id=$1 AND q.state='answered' ORDER BY q.rowid NULLS FIRST",
                super::structured_storage::QUESTION_HEADER_COLS,
            ),
            [&command],
        )?;
        let answers: Vec<String> = answered
            .into_iter()
            .map(|q| Ok(serde_json::json!({"form": q.external.payload, "answer": q.answer}).to_string()))
            .collect::<Result<_>>()?;
        let user = row.get::<_, Option<Vec<u8>>>(0)?
            .map(|bytes| String::from_utf8(bytes).map_err(|_| StoreError::Internal))
            .transpose()?;
        let assistant = row.get::<_, Option<Vec<u8>>>(1)?
            .map(|bytes| String::from_utf8(bytes).map_err(|_| StoreError::Internal))
            .transpose()?;
        turns.push(serde_json::json!({"user":user,
            "followup_prompts": super::session_prompt_queue::directions(tx, &command)?,
            "assistant":assistant, "answers":answers}));
    }
    Ok(
        serde_json::json!({"previous_root":current.session_root(), "previous_command":current.id, "turns":turns}),
    )
}

pub(super) fn queued_discussion_context(
    tx: &Connection,
    id: TicketId,
    kind: &str,
) -> Result<Option<String>> {
    let seq: Option<u64> = tx.query_row("SELECT e.sequence FROM events e WHERE e.aggregate_id=$1 AND e.kind=$2
        AND NOT EXISTS(SELECT 1 FROM events n WHERE n.aggregate_id=e.aggregate_id AND n.sequence>e.sequence
           AND (n.kind='implementation.restart' OR (n.kind='intent.action' AND n.action IN ('requeue','implement'))))
        ORDER BY e.sequence DESC NULLS LAST LIMIT 1",
        params![id.to_string(), kind], |r| r.get(0)).optional()?;
    let Some(seq) = seq else { return Ok(None); };
    let mut payload = super::structured_storage::event_payloads_by_sequences(tx, &[seq])?
        .remove(&seq)
        .ok_or(StoreError::Internal)?;
    if let Some(obj) = payload.as_object_mut() {
        obj.remove("followup");
    }
    Ok(Some(serde_json::to_string(&payload)?))
}

pub(super) fn queued_discussion_prompt(tx: &Connection, id: TicketId) -> Result<Option<PromptSession>> {
    let seq: Option<u64> = tx.query_row("SELECT sequence FROM events
        WHERE aggregate_id=$1 AND kind IN ('discussion.restart','discussion.implement','scheduler.started','intent.action')
        ORDER BY sequence DESC NULLS LAST LIMIT 1", [id.to_string()], |row| row.get(0)).optional()?;
    let Some(seq) = seq else { return Ok(None); };
    let payload = super::structured_storage::event_payloads_by_sequences(tx, &[seq])?
        .remove(&seq)
        .ok_or(StoreError::Internal)?;
    match payload.get("followup") {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(v) => Ok(Some(serde_json::from_value(v.clone())?)),
    }
}

pub(super) fn pending_discussion_action(tx: &Connection, id: TicketId) -> Result<Option<String>> {
    Ok(tx
        .query_row(
            "SELECT kind FROM events WHERE aggregate_id=$1
        AND kind IN ('discussion.restart','discussion.implement','implementation.restart','scheduler.started','intent.action')
        ORDER BY sequence DESC NULLS LAST LIMIT 1",
            [id.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()?)
}

/// Keep the original intent immutable. Review the latest direction expressed in
/// the manual turns rather than blindly applying old acceptance criteria.
pub(super) fn review_context(
    tx: &Connection,
    source: &RunnerCommand,
    ticket: TicketId,
) -> Result<Option<serde_json::Value>> {
    let root = source.session_root().to_string();
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM manual_sessions
        WHERE root_id=$1 AND ticket_id=$2 AND held=0 AND review_source IS NOT NULL)",
        params![root, ticket.to_string()],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(None);
    }
    let mut statement = tx.prepare(
        "SELECT a.prompt_utf8, r.agent_summary_utf8, c.id FROM commands c
        LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN command_results r ON r.command_id=c.id AND r.kind='agent'
        WHERE c.id IN (SELECT command_id FROM manual_session_turns WHERE root_id=$1)
        OR (c.id=$1 AND EXISTS(SELECT 1 FROM session_prompt_queue WHERE command_id=c.id))
        ORDER BY c.rowid DESC NULLS LAST LIMIT 6",
    )?;
    let mut rows = statement.query([root])?;
    let mut turns = Vec::new();
    while let Some(row) = rows.next()? {
        let command: String = row.get(2)?;
        let answered = super::structured_storage::query_questions(
            tx,
            &format!(
                "SELECT {} FROM questions q WHERE q.command_id=$1 AND q.state='answered' ORDER BY q.rowid DESC NULLS LAST LIMIT 4",
                super::structured_storage::QUESTION_HEADER_COLS,
            ),
            [&command],
        )?;
        let answers: Vec<String> = answered
            .into_iter()
            .map(|q| {
                let qtext = q.external.payload.get("description")
                    .or_else(|| q.external.payload.get("title"))
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                let formatted = serde_json::json!({"question": qtext, "answer": q.answer}).to_string();
                Ok(formatted.chars().take(1500).collect::<String>())
            })
            .collect::<Result<_>>()?;
        let user = row.get::<_, Option<Vec<u8>>>(0)?
            .map(|bytes| String::from_utf8(bytes).map(|s| s.chars().take(3000).collect::<String>()).map_err(|_| StoreError::Internal))
            .transpose()?;
        let report = row.get::<_, Option<Vec<u8>>>(1)?
            .map(|bytes| String::from_utf8(bytes).map_err(|_| StoreError::Internal))
            .transpose()?;
        let assistant = report.as_deref().map(|text| {
            let text = text
                .split_once("\n\nAgentenergebnis:\n")
                .map_or(text, |(_, reply)| reply);
            text.chars().take(1800).collect::<String>()
        });
        turns.push(serde_json::json!({"user": user,
            "followup_prompts": super::session_prompt_queue::directions(tx, &command)?,
            "assistant_report":assistant, "answered_questions":answers}));
    }
    turns.reverse();
    Ok(Some(serde_json::json!({"recent_turns": turns})))
}
