use super::*;

impl Store {
    pub fn cancel_intent(
        &self,
        id: TicketId,
        body: factory_protocol::chat_admin::RevisionRequest,
    ) -> Result<Ticket> {
        let result = self.mutate(
            body.request_id,
            &format!("intent.cancel/{id}"),
            &body,
            |tx| Self::cancel_intent_in(tx, id, &body),
        );
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub(in crate::store) fn cancel_intent_in(
        tx: &Transaction<'_>,
        id: TicketId,
        body: &factory_protocol::chat_admin::RevisionRequest,
    ) -> Result<Ticket> {
        let mut ticket = super::super::relational::load_ticket(tx, id)?;
        if ticket.revision != body.expected_revision {
            return Err(StoreError::RevisionConflict(ticket.revision));
        }
        super::super::draft_resets::require_not_resetting(tx, id)?;
        require_no_publication_recovery(tx, ticket.project_id)?;
        if ticket.status.lifecycle() == TicketState::Done {
            return Err(StoreError::Invalid("Completed Intents cannot be cancelled"));
        }
        // Stop every exclusive current owner, including a queued review or
        // preparation command, not only the last execution_command pointer.
        let commands = super::super::command_storage::select(
            tx,
            "SELECT c.id FROM commands c
            JOIN stream_tickets st ON st.stream_id=c.stream_id
            WHERE st.ticket_id=$1 AND c.state IN ('pending','accepted')
            AND NOT EXISTS(SELECT 1 FROM stream_tickets other JOIN tickets t ON t.id=other.ticket_id
                WHERE other.stream_id=c.stream_id AND t.id<>$1
                AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))",
            [id.to_string()],
        )?;
        ticket.status = TicketState::Cancelled;
        ticket.draft = false;
        ticket.routing_note = "Intent abgebrochen; laufende Arbeit wird am Runner beendet".into();
        super::super::scheduler::save_ticket(tx, &mut ticket)?;
        for command in commands {
            event(
                tx,
                "task.delete_stop_requested",
                command.id.to_string(),
                &ticket,
            )?;
            stop_closed_command(tx, command)?;
        }
        event(tx, "intent.cancelled", id.to_string(), &ticket)?;
        Ok(ticket)
    }

    pub fn delete_task(&self, id: TicketId, body: DeleteTask) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("task.delete/{id}"), &body, |tx| {
            let mut ticket = super::super::relational::load_ticket(tx, id)?;
            let already_deleted = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM deleted_intents WHERE ticket_id=$1)",
                [id.to_string()],
                |row| row.get::<_, bool>(0),
            )?;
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
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub fn delete_failed_task(&self, id: TicketId, body: DeleteFailedTask) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("task.delete_failed/{id}"), &body, |tx| {
            let mut ticket=super::super::relational::select_tickets(tx,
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
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub fn delete_inactive_task(&self, id: TicketId, body: DeleteInactiveTask) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("task.delete_inactive/{id}"), &body, |tx| {
            let mut ticket=super::super::relational::select_tickets(tx,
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
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub fn retry_task(&self, id: TicketId, body: RetryTask) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("task.retry/{id}"), &body, |tx| {
            let ticket = retry_failed(tx, id, &body)?;
            super::super::agent_policy::authorize(
                tx,
                super::super::agent_policy::Repair::Intent(id),
            )?;
            Ok(ticket)
        });
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }
    pub fn skip_blocked_mcp(&self, id: TicketId, body: SkipBlockedMcp) -> Result<Ticket> {
        let result = self.mutate(
            body.request_id,
            &format!("task.skip_mcp/{id}"),
            &body,
            |tx| {
                super::super::draft_resets::require_not_resetting(tx, id)?;
                let mut ticket = super::super::relational::load_ticket(tx, id)?;
                if ticket.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(ticket.revision));
                }
                let failed = super::super::command_storage::load(tx, body.previous_command)?;
                if ticket.status.lifecycle() != TicketState::RecoveryQueued
                    || !can_skip_mcp(tx, &ticket, &failed, &body.mcp_id)?
                {
                    return Err(StoreError::Invalid(
                        "Dieser Start kann nicht mehr geändert werden",
                    ));
                }
                let mut selected = super::super::mcp::task_optional(tx, id)?;
                selected.retain(|mcp| mcp != &body.mcp_id);
                let mut profile = super::super::mcp::resolve(tx, ticket.project_id, &selected)?;
                super::super::mcp::omit(&mut profile, &body.mcp_id);
                tx.execute(
                    "DELETE FROM intent_inferred_mcps WHERE ticket_id=$1 AND mcp_id=$2",
                    params![id.to_string(), body.mcp_id],
                )?;
                super::super::mcp::pin(tx, id, profile, selected)?;
                let prompt: String = tx.query_row(
                    "SELECT prompt FROM scheduler_runs WHERE ticket_id=$1 AND agent_id=$2",
                    params![id.to_string(), failed.id.to_string()],
                    |r| r.get(0),
                )?;
                tx.execute(
                    "DELETE FROM task_routing WHERE ticket_id=$1",
                    [id.to_string()],
                )?;
                queue_fresh_worktree_with_reason(
                    tx,
                    &mut ticket,
                    failed.id,
                    &prompt,
                    MCP_RESTART_NOTE,
                )?;
                Ok(ticket)
            },
        );
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }
    pub fn intent_settings(&self, id: TicketId) -> Result<IntentSettings> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        Self::intent_settings_in(&tx, id)
    }

    pub(in crate::store) fn intent_settings_in(
        tx: &Transaction<'_>,
        id: TicketId,
    ) -> Result<IntentSettings> {
        let (revision, include_project_knowledge, grill_me, local_mcps) = tx
            .query_row(
                &format!(
                    "SELECT t.revision,t.project_knowledge_enabled,
                EXISTS(SELECT 1 FROM intent_interviews i WHERE i.ticket_id=t.id),{}
                FROM tickets t WHERE t.id=$1
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                    super::super::mcp::TASK_OPTIONAL_IDS
                ),
                [id.to_string()],
                |r| Ok((Revision(r.get(0)?), r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?;
        Ok(IntentSettings {
            revision,
            include_project_knowledge,
            grill_me,
            local_mcps,
            models: super::super::catalog_storage::load_task_models(tx, id)?,
        })
    }

    pub fn begin_task_edit(&self, id: TicketId, body: BeginTaskEdit) -> Result<TaskEdit> {
        self.mutate(body.request_id,&format!("task.edit/{id}"),&body,|tx| {
            let mut ticket=super::super::relational::load_ticket(tx,id)?;
            if ticket.revision!=body.expected_revision {return Err(StoreError::RevisionConflict(ticket.revision));}
            if !editable(tx,&ticket)? {return Err(StoreError::Invalid("Die Factory hat diese Aufgabe bereits übernommen. Bearbeiten ist nicht mehr möglich"));}
            if body.keep_queued {
                let local_mcps = super::super::mcp::task_optional(tx, ticket.id)?;
                let include_project_knowledge = super::super::intent_knowledge::enabled(tx, ticket.id)?;
                let grill_me = interview_enabled(tx, ticket.id)?;
                return Ok(TaskEdit { ticket, edit_token: body.request_id, local_mcps, include_project_knowledge, grill_me });
            }
            let now = crate::unix_ms();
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
                ticket.updated_unix_ms=crate::unix_ms();
                ticket.routing_note="In Bearbeitung als Entwurf — nicht zur Ausführung freigegeben".into();
                super::super::relational::save_ticket_header(tx,&mut ticket)?;
                event(tx,"task.edit_started",id.to_string(),&ticket)?;
                token
            };
            let local_mcps = super::super::mcp::task_optional(tx, ticket.id)?;
            let include_project_knowledge = super::super::intent_knowledge::enabled(tx, ticket.id)?;
            let grill_me = interview_enabled(tx, ticket.id)?;
            Ok(TaskEdit {ticket,edit_token:token, local_mcps, include_project_knowledge, grill_me})
        })
    }
}
