use super::*;

impl Store {
    pub fn run_intent_action(&self, id: TicketId, body: RunIntentAction, device: Option<DeviceId>) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("intent.action/{id}"), &body, |tx| {
            draft_resets::require_not_resetting(tx, id)?;
            let (raw, paused): (String, bool) = tx.query_row(
                "SELECT t.data, COALESCE((((p.data)::jsonb #>> ARRAY['paused'])::boolean::integer),0)
                 FROM tickets t JOIN active_projects p ON p.id=t.project_id WHERE t.id=$1
                   AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()], |r| Ok((r.get(0)?, r.get(1)?)),
            ).optional()?.ok_or(StoreError::NotFound)?;
            let mut ticket: Ticket = serde_json::from_str(&raw)?;
            if ticket.revision != body.expected_revision {
                return Err(StoreError::RevisionConflict(ticket.revision));
            }
            if ticket.draft {
                return Err(StoreError::Invalid("Entwurf zuerst freigeben"));
            }
            if body.action != IntentAction::Requeue && paused {
                return Err(StoreError::Invalid("Projekt zuerst fortsetzen"));
            }
            tasks::require_no_publication_recovery(tx, ticket.project_id)?;
            let current = if let Some(id) = ticket.execution_command {
                let raw: String = tx.query_row("SELECT data FROM commands WHERE id=$1", [id.to_string()], |r| r.get(0))?;
                Some(serde_json::from_str::<RunnerCommand>(&raw)?)
            } else { None };
            require_idle(tx, &ticket)?;

            match body.action {
                IntentAction::Requeue | IntentAction::Implement => {
                    routing::close_clarification(tx, id)?;
                    if let Some(command) = &current {
                        questions::close(tx, command.id)?;
                    }
                    tx.execute("UPDATE manual_sessions SET held=0 WHERE ticket_id=$1", [id.to_string()])?;
                    tx.execute("UPDATE validations SET retired=1 WHERE ticket_id=$1", [id.to_string()])?;
                    tx.execute("DELETE FROM scheduler_runs WHERE ticket_id=$1", [id.to_string()])?;
                    tx.execute("DELETE FROM stream_tickets WHERE ticket_id=$1", [id.to_string()])?;
                    tx.execute("DELETE FROM task_routing WHERE ticket_id=$1", [id.to_string()])?;
                    ticket.execution_command = None;
                    ticket.requested_session = None;
                    ticket.session_prompt_request = None;
                    ticket.status = TicketState::Backlog;
                    ticket.routing_note = if body.action == IntentAction::Implement {
                        "Implementierung ohne Orchestrator eingereiht."
                    } else {
                        "Neu eingereiht; wartet auf Orchestrator."
                    }.into();
                }
                IntentAction::Validate | IntentAction::Merge => {
                    let current = current.as_ref().ok_or(StoreError::Invalid(
                        "Kein Arbeitsstand vorhanden. Jetzt implementieren oder neu einreihen."))?;
                    let source = if is_implementer(current) { current.clone() } else {
                        merger::reviewed_source(tx, current)?.map(|(_, source)| source).ok_or(StoreError::Invalid(
                            "Kein Arbeitsstand vorhanden. Jetzt implementieren oder neu einreihen."))?
                    };
                    let owner = work::stream(tx, source.stream_id)?;
                    if source.state != CommandState::Succeeded || source.requires_target_git()
                        || source.agent_spec.as_ref().is_none_or(|spec| spec.read_only)
                        || source.runner_id != owner.runner_id || source.ownership_epoch != owner.ownership_epoch
                        || owner.project_id != ticket.project_id || draft_resets::retired(tx, owner.id)?
                        || sessions::closed(tx, source.session_root())?
                        || work::published_worktree(tx, owner.id)?
                        || (current.id != source.id && current.result.as_ref().is_some_and(|output| matches!(output,
                            CommandOutput::Agent { agent } if publication_was_confirmed(&agent.summary))))
                        || tx.query_row("SELECT EXISTS(SELECT 1 FROM commands n JOIN commands c ON c.id=$2
                            WHERE n.stream_id=c.stream_id AND n.rowid>c.rowid AND n.id<>$1
                            AND ((n.data)::jsonb #>> ARRAY['kind'])='run_agent'
                            AND COALESCE(((n.data)::jsonb #>> ARRAY['agent_spec','role']),'')<>$3)",
                            params![current.id.to_string(), source.id.to_string(), MERGER_ROLE], |r| r.get::<_, bool>(0))?
                    {
                        return Err(StoreError::Invalid("Arbeitsstand nicht mehr verfügbar. Intent neu einreihen."));
                    }
                    let report = validation::response(&source).filter(|report| !report.trim().is_empty())
                        .ok_or(StoreError::Invalid("Kein abgeschlossener Implementierungsbericht vorhanden. Jetzt implementieren."))?;
                    if tx.query_row("SELECT EXISTS(SELECT 1 FROM questions WHERE command_id=$1
                        AND ((data)::jsonb #>> ARRAY['state']) IN ('pending','answer_queued','rejected'))",
                        [source.id.to_string()], |r| r.get::<_, bool>(0))? {
                        return Err(StoreError::Invalid("Offene Fragen zuerst klären oder Intent neu einreihen."));
                    }
                    tx.execute("UPDATE manual_sessions SET held=0,review_source=$1 WHERE ticket_id=$2 AND root_id=$3 AND held=1",
                        params![source.id.to_string(), id.to_string(), source.session_root().to_string()])?;
                    if body.action == IntentAction::Validate {
                        tx.execute("UPDATE validations SET retired=1 WHERE ticket_id=$1", [id.to_string()])?;
                        ticket.execution_command = Some(source.id);
                        ticket.status = TicketState::Validating;
                        ticket.routing_note = "Validierung manuell eingereiht.".into();
                    } else {
                        if report.lines().next() != Some(PUBLICATION_PREPARED_PREFIX)
                            || report.lines().nth(1) == Some(NO_GIT_CHANGES_MARKER)
                            || !implementer_needs_review_snapshot(&source)
                        {
                            return Err(StoreError::Invalid("Kein unveröffentlichter Git-Snapshot vorhanden. Jetzt implementieren oder validieren."));
                        }
                        let next = Store::enqueue_reviewed_delivery(tx, &owner, &EnqueueCommand {
                            request_id: RequestId::new(), expected_revision: owner.revision,
                            kind: CommandKind::RunAgent, prompt: Some(format!("{DIRECT_MERGE_PREFIX}{}", source.id)),
                        }, None, &source, &ticket.key)?;
                        event(tx, "publication.manually_approved", id.to_string(), &serde_json::json!({
                            "command_id": next.id, "source_command_id": source.id,
                            "device_id": device, "request_id": body.request_id,
                        }))?;
                        super::delivery::clear(tx, id, "integration")?;
                        ticket.execution_command = Some(next.id);
                        ticket.status = TicketState::InProgress;
                        ticket.routing_note = "Manuell freigegebener Stand ist beim Merger eingereiht.".into();
                    }
                    tx.execute("UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2 AND agent_id=$3",
                        params![ticket.execution_command.map(|id| id.to_string()), id.to_string(), current.id.to_string()])?;
                }
            }
            for step in ["review", "review_workspace", "rework", "integration"] {
                delivery::clear(tx, id, step)?;
            }
            scheduler::activate_prompts(tx, ticket.project_id)?;
            scheduler::save_ticket(tx, &mut ticket)?;
            event(tx, "intent.action", id.to_string(), &serde_json::json!({
                "action":body.action, "previous_command":current.map(|c| c.id),
                "command_id":ticket.execution_command, "request_id":body.request_id, "device_id":device,
            }))?;
            Ok(ticket)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }
}

fn require_idle(tx: &Transaction<'_>, ticket: &Ticket) -> Result<()> {
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM deferred_manual_turns q JOIN manual_sessions m ON m.root_id=q.root_id
        WHERE m.ticket_id=$1 AND m.held=1 AND ((q.data)::jsonb #>> ARRAY['state'])='pending')",
        [ticket.id.to_string()], |r| r.get::<_, bool>(0))? {
        return Err(StoreError::Invalid("Ein Chat-Prompt wartet bereits auf den laufenden Turn."));
    }
    let busy: bool = tx.query_row("SELECT EXISTS(
        SELECT 1 FROM commands c WHERE c.state IN ('pending','accepted') AND (
            c.id=$2 OR ((c.data)::jsonb #>> ARRAY['agent_spec','review_of'])=$1
            OR c.id=(SELECT ((data)::jsonb #>> ARRAY['command']) FROM task_routing WHERE ticket_id=$1)
            OR c.stream_id IN (SELECT stream_id FROM stream_tickets WHERE ticket_id=$1
                UNION SELECT stream_id FROM commands WHERE id=$2 OR id=$3)))",
        params![ticket.id.to_string(), ticket.execution_command.map(|id| id.to_string()),
            ticket.requested_session.map(|id| id.to_string())], |r| r.get(0))?;
    if busy {
        return Err(StoreError::Invalid("Der Intent hat noch einen laufenden oder eingereihten Auftrag."));
    }
    Ok(())
}

/// Pending explicit implementation requests survive scheduler ticks and retain
/// priority even when routing notes change to explain runner or model blockers.
pub(super) fn priority_implementations(tx: &Transaction<'_>, project: ProjectId) -> Result<std::collections::BTreeSet<TicketId>> {
    let mut stmt = tx.prepare("SELECT t.id FROM tickets t JOIN events e ON e.aggregate_id=t.id
        WHERE t.project_id=$1 AND e.kind='intent.action' AND ((e.payload)::jsonb #>> ARRAY['action'])='implement'
        AND NOT EXISTS(SELECT 1 FROM events n WHERE n.aggregate_id=e.aggregate_id AND n.sequence>e.sequence
            AND n.kind IN ('intent.action','scheduler.assigned'))")?;
    let rows = stmt.query_map([project.to_string()], |r| r.get::<_, String>(0))?;
    rows.map(|row| row?.parse().map_err(|_| StoreError::Internal)).collect()
}
