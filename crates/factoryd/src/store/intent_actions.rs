use super::*;

impl Store {
    pub fn restart_implementation_with_prompt(
        &self,
        id: TicketId,
        body: PromptSession,
    ) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("intent.implementation_prompt/{id}"), &body, |tx| {
            manual_sessions::validate_prompt(&body)?;
            draft_resets::require_not_resetting(tx, id)?;
            let mut ticket = relational::select_tickets(tx,
                "SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
                 WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
            if !ticket.status.permits("implementation_prompt") {
                return Err(StoreError::WorkConflict);
            }
            statistics::user_prompt(tx,body.request_id,"intent",&id.to_string())?;
            require_idle(tx, &ticket)?;
            let previous = ticket.execution_command;
            clear_assignment(tx, &mut ticket)?;
            for step in ["review", "review_workspace", "rework", "integration"] {
                delivery::clear(tx, id, step)?;
            }
            ticket.status = TicketState::ImplementationQueued;
            ticket.routing_note = "Folgeprompt zur Umsetzung eingereiht.".into();
            // This is an explicit Implementer start, just like IntentAction::Implement.
            // Waking the scheduler alone cannot dispatch work from a disabled policy.
            scheduler::activate_prompts(tx, ticket.project_id)?;
            scheduler::save_ticket(tx, &mut ticket)?;
            event(tx, "implementation.restart", id.to_string(), &serde_json::json!({
                "previous_command": previous, "followup": body,
            }))?;
            Ok(ticket)
        });
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub fn run_intent_action(
        &self,
        id: TicketId,
        body: RunIntentAction,
        device: Option<DeviceId>,
    ) -> Result<Ticket> {
        let action = body.action;
        let result = self.mutate(
            body.request_id,
            &format!("intent.action/{id}"),
            &body,
            |tx| Self::run_intent_action_in(tx, id, &body, device),
        );
        if result.is_ok()
            && !matches!(
                action,
                IntentAction::Accept | IntentAction::Archive | IntentAction::Unarchive
            )
        {
            self.wake_scheduler();
        }
        result
    }

    pub(super) fn run_intent_action_in(
        tx: &Transaction<'_>,
        id: TicketId,
        body: &RunIntentAction,
        device: Option<DeviceId>,
    ) -> Result<Ticket> {
        draft_resets::require_not_resetting(tx, id)?;
        let (raw, paused): (String, bool) = tx
            .query_row(
                "SELECT t.id, p.paused
                 FROM tickets t JOIN active_projects p ON p.id=t.project_id WHERE t.id=$1
                   AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?;
        let mut ticket =
            relational::load_ticket(tx, raw.parse().map_err(|_| StoreError::Internal)?)?;
        if ticket.revision != body.expected_revision {
            return Err(StoreError::RevisionConflict(ticket.revision));
        }
        if ticket.draft {
            return Err(StoreError::Invalid("Entwurf zuerst freigeben"));
        }
        if !body.action.permitted_by(ticket.status) {
            return Err(StoreError::Invalid(
                "Aktion ist im aktuellen Intent-Zustand nicht erlaubt",
            ));
        }
        // List membership is independent of execution and state transition clocks.
        if matches!(body.action, IntentAction::Archive | IntentAction::Unarchive) {
            let keep = body.action == IntentAction::Unarchive;
            ticket.revision.0 += 1;
            ticket.updated_unix_ms = crate::unix_ms();
            if tx.execute(
                "UPDATE tickets SET keep_active=$1,revision=$2,updated_ms=$3
                    WHERE id=$4 AND revision=$5 AND keep_active<>$1",
                params![
                    keep,
                    ticket.revision.0,
                    ticket.updated_unix_ms,
                    id.to_string(),
                    body.expected_revision.0
                ],
            )? != 1
            {
                return Err(StoreError::WorkConflict);
            }
            event(tx, "ticket.updated", id.to_string(), &ticket)?;
            log_action(tx, &ticket, body, ticket.execution_command, device)?;
            return Ok(ticket);
        }
        // Acceptance records a user's decision, not a new job. It also
        // works when the project is paused and never touches Git or queues.
        if body.action == IntentAction::Accept {
            if ticket.status == TicketState::MergerExhausted {
                tasks::require_no_publication_recovery(tx, ticket.project_id)?;
                require_idle(tx, &ticket)?;
                let command = ticket.execution_command.ok_or(StoreError::WorkConflict)?;
                let command = super::command_storage::load(tx, command)?;
                require_failed_merger(
                    command.state,
                    command.agent_spec.as_ref().map(|spec| spec.role.as_str()),
                )?;
                ticket.routing_note = "Nutzer hat die bereits erfolgte Umsetzung bestätigt.".into();
            }
            if let Some(command) = ticket.execution_command {
                let source = super::command_storage::load(tx, command)?;
                if is_implementer(&source) && !implementation_complete(&source) {
                    return Err(StoreError::Invalid("Implementierung noch nicht abgeschlossen; automatische Fortsetzung abwarten."));
                }
            }
            ticket.status = TicketState::Accepted;
            scheduler::save_ticket(tx, &mut ticket)?;
            log_action(tx, &ticket, &body, ticket.execution_command, device)?;
            return Ok(ticket);
        }
        if body.action != IntentAction::Requeue && paused {
            return Err(StoreError::Invalid("Projekt zuerst fortsetzen"));
        }
        tasks::require_no_publication_recovery(tx, ticket.project_id)?;
        let current = if let Some(id) = ticket.execution_command {
            Some(super::command_storage::load(tx, id)?)
        } else {
            None
        };
        require_idle(tx, &ticket)?;
        if ticket.status == TicketState::StateUnresolved {
            if body.action != IntentAction::Requeue {
                return Err(StoreError::WorkConflict);
            }
            let evidence = if let Some(current) = &current {
                Some(current.clone())
            } else {
                ticket
                    .requested_session
                    .map(|id| super::command_storage::load(tx, id))
                    .transpose()?
            };
            if let Some(command) = &evidence {
                let owner = work::stream(tx, command.stream_id)?;
                if owner.runner_id != command.runner_id
                    || owner.ownership_epoch != command.ownership_epoch
                    || owner.project_id != ticket.project_id
                {
                    return Err(StoreError::Invalid("Runner-Zuordnung ist nicht geklärt. Original-Runner und aktuellen Session-Eigentümer prüfen; nicht erneut ausführen."));
                }
                if !matches!(
                    command.state,
                    CommandState::Succeeded | CommandState::Failed
                ) || termination::active(tx, owner.id)?
                    || !tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$1
                            AND final_scan_complete)",
                        [command.id.to_string()],
                        |r| r.get::<_, bool>(0),
                    )?
                {
                    return Err(StoreError::Invalid("Original-Runner verbinden, native Ausführung beenden und vollständigen Archivscan abwarten; anschließend Verlauf prüfen und ausdrücklich neu einreihen."));
                }
                if tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM questions WHERE command_id=$1
                        AND state IN ('pending','answer_queued','rejected','unknown'))",
                    [command.id.to_string()],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Err(StoreError::Invalid("Offene oder unklare native Fragen zuerst im Originalverlauf klären; danach ausdrücklich neu einreihen oder den Intent abbrechen."));
                }
            }
        }

        match body.action {
            IntentAction::Accept | IntentAction::Archive | IntentAction::Unarchive => {
                unreachable!("handled before work actions")
            }
            IntentAction::Requeue | IntentAction::Implement => {
                agent_policy::authorize(tx, agent_policy::Repair::Intent(id))?;
                clear_assignment(tx, &mut ticket)?;
                ticket.status = if body.action == IntentAction::Implement {
                    TicketState::ImplementationQueued
                } else {
                    TicketState::Backlog
                };
                ticket.routing_note = if body.action == IntentAction::Implement {
                    "Implementierung ohne Orchestrator eingereiht."
                } else {
                    "Neu eingereiht; wartet auf Orchestrator."
                }
                .into();
            }
            IntentAction::Validate | IntentAction::Merge => {
                agent_policy::authorize(tx, agent_policy::Repair::Intent(id))?;
                let current = current.as_ref().ok_or(StoreError::Invalid(
                    "Kein Arbeitsstand vorhanden. Jetzt implementieren oder neu einreihen.",
                ))?;
                let source = if is_implementer(current) {
                    current.clone()
                } else {
                    merger::reviewed_source(tx, current)?
                        .map(|(_, source)| source)
                        .ok_or(StoreError::Invalid(
                            "Kein Arbeitsstand vorhanden. Jetzt implementieren oder neu einreihen.",
                        ))?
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
                            LEFT JOIN command_agents na ON na.command_id=n.id
                            WHERE n.stream_id=c.stream_id AND n.rowid>c.rowid AND n.id<>$1
                            AND n.kind='run_agent'
                            AND COALESCE(na.role,'')<>$3)",
                            params![current.id.to_string(), source.id.to_string(), MERGER_ROLE], |r| r.get::<_, bool>(0))?
                    {
                        return Err(StoreError::Invalid("Arbeitsstand nicht mehr verfügbar. Intent neu einreihen."));
                    }
                let report = validation::response(&source).filter(|report| !report.trim().is_empty())
                        .ok_or(StoreError::Invalid("Kein abgeschlossener Implementierungsbericht vorhanden. Jetzt implementieren."))?;
                if tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM questions WHERE command_id=$1
                        AND state IN ('pending','answer_queued','rejected'))",
                    [source.id.to_string()],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Err(StoreError::Invalid(
                        "Offene Fragen zuerst klären oder Intent neu einreihen.",
                    ));
                }
                tx.execute("UPDATE manual_sessions SET held=0,review_source=$1 WHERE ticket_id=$2 AND root_id=$3 AND held=1",
                        params![source.id.to_string(), id.to_string(), source.session_root().to_string()])?;
                if body.action == IntentAction::Validate {
                    tx.execute(
                        "UPDATE validations SET retired=1 WHERE ticket_id=$1",
                        [id.to_string()],
                    )?;
                    ticket.execution_command = Some(source.id);
                    ticket.status = TicketState::ValidationManualQueued;
                    ticket.routing_note = "Validierung manuell eingereiht.".into();
                } else {
                    if report.lines().next() != Some(PUBLICATION_PREPARED_PREFIX)
                        || report.lines().nth(1) == Some(NO_GIT_CHANGES_MARKER)
                        || !implementer_needs_review_snapshot(&source)
                    {
                        return Err(StoreError::Invalid("Kein unveröffentlichter Git-Snapshot vorhanden. Jetzt implementieren oder validieren."));
                    }
                    let next = Store::enqueue_reviewed_delivery(
                        tx,
                        &owner,
                        &EnqueueCommand {
                            request_id: RequestId::new(),
                            expected_revision: owner.revision,
                            kind: CommandKind::RunAgent,
                            prompt: Some(format!("{DIRECT_MERGE_PREFIX}{}", source.id)),
                        },
                        None,
                        &source,
                        &ticket.key,
                    )?;
                    event(
                        tx,
                        "publication.manually_approved",
                        id.to_string(),
                        &serde_json::json!({
                            "command_id": next.id, "source_command_id": source.id,
                            "device_id": device, "request_id": body.request_id,
                        }),
                    )?;
                    super::delivery::clear(tx, id, "integration")?;
                    ticket.execution_command = Some(next.id);
                    ticket.status = TicketState::IntegrationQueued;
                    ticket.routing_note =
                        "Manuell freigegebener Stand ist beim Merger eingereiht.".into();
                }
                tx.execute(
                    "UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2 AND agent_id=$3",
                    params![
                        ticket.execution_command.map(|id| id.to_string()),
                        id.to_string(),
                        current.id.to_string()
                    ],
                )?;
            }
        }
        for step in ["review", "review_workspace", "rework", "integration"] {
            delivery::clear(tx, id, step)?;
        }
        scheduler::activate_prompts(tx, ticket.project_id)?;
        scheduler::save_ticket(tx, &mut ticket)?;
        log_action(tx, &ticket, &body, current.map(|c| c.id), device)?;
        Ok(ticket)
    }
}

pub(super) fn clear_assignment(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    routing::close_clarification(tx, ticket.id)?;
    if let Some(command) = ticket.execution_command {
        questions::close(tx, command)?;
    }
    let id = ticket.id.to_string();
    tx.execute(
        "UPDATE manual_sessions SET held=0 WHERE ticket_id=$1",
        [&id],
    )?;
    tx.execute("UPDATE validations SET retired=1 WHERE ticket_id=$1", [&id])?;
    tx.execute("DELETE FROM scheduler_runs WHERE ticket_id=$1", [&id])?;
    tx.execute("DELETE FROM stream_tickets WHERE ticket_id=$1", [&id])?;
    tx.execute("DELETE FROM task_routing WHERE ticket_id=$1", [&id])?;
    ticket.execution_command = None;
    ticket.requested_session = None;
    ticket.session_prompt_request = None;
    Ok(())
}

pub(super) fn implementation_followup(
    tx: &Connection,
    id: TicketId,
) -> Result<Option<PromptSession>> {
    let seq: Option<u64> = tx.query_row("SELECT sequence FROM events e
        WHERE aggregate_id=$1 AND kind='implementation.restart'
        AND NOT EXISTS (SELECT 1 FROM events n WHERE n.aggregate_id=e.aggregate_id AND n.sequence>e.sequence
            AND (n.kind IN ('discussion.restart','discussion.implement')
                OR (n.kind='intent.action' AND n.action IN ('requeue','implement'))))
        ORDER BY sequence DESC NULLS LAST LIMIT 1", [id.to_string()], |row| row.get(0)).optional()?;
    let Some(seq) = seq else {
        return Ok(None);
    };
    let payload = structured_storage::event_payloads_by_sequences(tx, &[seq])?
        .remove(&seq)
        .ok_or(StoreError::Internal)?;
    Ok(Some(serde_json::from_value(payload["followup"].clone())?))
}

fn log_action(
    tx: &Transaction<'_>,
    ticket: &Ticket,
    body: &RunIntentAction,
    previous: Option<CommandId>,
    device: Option<DeviceId>,
) -> Result<()> {
    event(
        tx,
        "intent.action",
        ticket.id.to_string(),
        &serde_json::json!({
            "action":body.action, "previous_command":previous,
            "command_id":ticket.execution_command, "request_id":body.request_id, "device_id":device,
        }),
    )?;
    Ok(())
}

fn require_failed_merger(state: CommandState, role: Option<&str>) -> Result<()> {
    if state == CommandState::Failed && role == Some(MERGER_ROLE) {
        return Ok(());
    }
    Err(StoreError::WorkState(
        "Die manuelle Bestätigung erfordert den fehlgeschlagenen Integrator-Lauf dieses Intents.",
    ))
}

#[cfg(test)]
#[path = "../../tests/unit/store/manual_intent_acceptance.rs"]
mod manual_intent_acceptance;

fn require_idle(tx: &Transaction<'_>, ticket: &Ticket) -> Result<()> {
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM deferred_manual_turns q JOIN manual_sessions m ON m.root_id=q.root_id
        WHERE m.ticket_id=$1 AND m.held=1 AND q.state='pending')",
        [ticket.id.to_string()], |r| r.get::<_, bool>(0))? {
        return Err(StoreError::Invalid("Ein Chat-Prompt wartet bereits auf den laufenden Turn."));
    }
    let busy: bool = tx.query_row(
        "SELECT EXISTS(
        SELECT 1 FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
        WHERE c.state IN ('pending','accepted') AND (
            c.id=$2 OR a.review_of=$1
            OR c.id=(SELECT command_id FROM task_routing WHERE ticket_id=$1)
            OR c.stream_id IN (SELECT stream_id FROM stream_tickets WHERE ticket_id=$1
                UNION SELECT stream_id FROM commands WHERE id=$2 OR id=$3)))",
        params![
            ticket.id.to_string(),
            ticket.execution_command.map(|id| id.to_string()),
            ticket.requested_session.map(|id| id.to_string())
        ],
        |r| r.get(0),
    )?;
    if busy {
        return Err(StoreError::Invalid(
            "Der Intent hat noch einen laufenden oder eingereihten Auftrag.",
        ));
    }
    Ok(())
}

/// Pending explicit implementation requests survive scheduler ticks and retain
/// priority even when routing notes change to explain runner or model blockers.
pub(super) fn priority_implementations(
    tx: &Transaction<'_>,
    project: ProjectId,
) -> Result<std::collections::BTreeSet<TicketId>> {
    let mut stmt = tx.prepare("SELECT DISTINCT t.id FROM tickets t JOIN events e ON e.aggregate_id=t.id
        WHERE t.project_id=$1 AND NOT t.draft AND factory_intent_lifecycle(t.status) IN ('backlog','ready')
        AND (e.kind='implementation.restart' OR (e.kind='intent.action' AND e.action='implement'))
        AND NOT EXISTS(SELECT 1 FROM events n WHERE n.aggregate_id=e.aggregate_id AND n.sequence>e.sequence
            AND (n.kind IN ('intent.action','discussion.restart','discussion.implement','implementation.restart')
                OR (n.kind='scheduler.assigned' AND e.kind='intent.action')))")?;
    let rows = stmt.query_map([project.to_string()], |r| r.get::<_, String>(0))?;
    rows.map(|row| row?.parse().map_err(|_| StoreError::Internal))
        .collect()
}
