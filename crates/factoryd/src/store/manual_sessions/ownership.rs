use super::*;

impl Store {
    pub fn reopen_discussion_with_prompt(
        &self,
        id: TicketId,
        body: PromptSession,
    ) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("intent.discussion_prompt/{id}"), &body, |tx| {
            validate_prompt(&body)?;
            let mut ticket=super::super::relational::select_tickets(tx,"SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
                WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
            if !ticket.status.completed() || !ticket.status.permits("reopen") {return Err(StoreError::WorkConflict);}
            super::super::statistics::user_prompt(tx,body.request_id,"intent",&id.to_string())?;
            let current: Option<String> = tx.query_row("SELECT c.id FROM scheduler_runs r JOIN commands c ON c.id=r.agent_id
                WHERE r.ticket_id=$1", [id.to_string()], |r| r.get(0)).optional()?;
            let current = current.map(|id|super::super::command_storage::load(tx,
                id.parse().map_err(|_|StoreError::Internal)?)).transpose()?;
            if let Some(current) = &current {
                let root = current.session_root();
                if current.agent_spec.as_ref().is_some_and(|s| s.discussion)
                    && !super::super::sessions::closed(tx, root)?
                {
                    tx.execute_batch("SAVEPOINT reopen_discussion")?;
                    tx.execute("UPDATE manual_sessions SET held=1 WHERE root_id=$1 AND ticket_id=$2",
                        params![root.to_string(), id.to_string()])?;
                    ticket.status = TicketState::DiscussionNeedsDecision;
                    ticket.routing_note = DISCUSSION_OPEN_NOTE.into();
                    super::super::scheduler::save_ticket(tx, &mut ticket)?;
                    match Self::prompt_manual_session_in(tx, root, &body, false) {
                        Ok((_, updated)) => {
                            tx.execute_batch("RELEASE reopen_discussion")?;
                            return Ok(updated);
                        }
                        Err(StoreError::WorkConflict | StoreError::RevisionConflict(_)) => {
                            tx.execute_batch("ROLLBACK TO reopen_discussion; RELEASE reopen_discussion")?;
                            ticket=super::super::relational::load_ticket(tx,id)?;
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
            super::super::scheduler::save_ticket(tx, &mut ticket)?;
            event(tx, "discussion.restart", id.to_string(), &history)?;
            Ok(ticket)
        });
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub fn set_discussion(&self, id: TicketId, body: SetDiscussion) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("intent.discussion/{id}"), &body, |tx| {
            let mut ticket=super::super::relational::select_tickets(tx,"SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
                WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
            if !body.action.clone().permitted_by(ticket.status) {return Err(StoreError::WorkConflict);}
            let assignment: Option<(String, String)> = tx.query_row("SELECT c.id,r.stream_id FROM scheduler_runs r
                JOIN commands c ON c.id=r.agent_id WHERE r.ticket_id=$1", [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            let (command, stream) = assignment.ok_or(StoreError::WorkConflict)?;
            let current=super::super::command_storage::load(tx,command.parse().map_err(|_|StoreError::Internal)?)?;
            let discussion = current.agent_spec.as_ref().is_some_and(|s| s.discussion);
            let mut kind = "discussion.state";
            let mut evidence = serde_json::Value::Null;
            match body.action {
                DiscussionAction::Resume if ticket.status == TicketState::DiscussionClosed => {
                    if discussion && !super::super::sessions::closed(tx, current.session_root())? {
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
            super::super::scheduler::save_ticket(tx, &mut ticket)?;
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
            return Err(StoreError::Invalid(
                "Intents continue automatically; manual takeover is not supported",
            ));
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
            super::super::delivery::clear(tx, ticket.id, "review")?;
            super::super::delivery::clear(tx, ticket.id, "rework")?;
            ticket.status = TicketState::Validating;
            ticket.routing_note.clear();
            event(tx, "session.manual", root.to_string(), &false)?;
            super::super::scheduler::save_ticket(tx, &mut ticket)?;
            Ok(body.manual)
        });
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }
}
