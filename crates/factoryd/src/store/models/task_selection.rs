use super::*;

fn revised_selection(
    ticket: &Ticket,
    current: &TaskModels,
    body: &SetTaskModel,
    effective_reasoning: Reasoning,
) -> Result<TaskModels> {
    if ticket.revision != body.expected_revision {
        return Err(StoreError::RevisionConflict(ticket.revision));
    }
    if !task_model_editable(ticket) {
        return Err(StoreError::Invalid(
            "Das Modell einer gestarteten Ausführung über die Session-Einstellungen ändern",
        ));
    }
    let mut next = current.clone();
    next.implementer_override = Some(body.implementer.clone());
    next.implementer = Some(body.implementer.clone());
    next.reasoning
        .insert("override".into(), body.reasoning.clone());
    next.reasoning
        .insert("implementer".into(), effective_reasoning);
    Ok(next)
}

impl Store {
    pub fn set_task_model(&self, id: TicketId, body: SetTaskModel) -> Result<TaskModels> {
        let result = self.mutate(
            body.request_id,
            &format!("models.task/{id}"),
            &body,
            |tx| {
                let mut ticket = super::super::relational::load_ticket(tx, id)?;
                verify_project(tx, ticket.project_id)?;
                let current = super::ticket(tx, id)?.ok_or(StoreError::WorkConflict)?;
                require_available(tx, &body.implementer)?;
                if let Some(runner) = ticket.requested_runner {
                    require_runner(tx, runner, &body.implementer.access_id)?;
                }
                let reasoning = reasoning_for_role(
                    tx,
                    ticket.project_id,
                    "implementer",
                    &body.implementer,
                    &body.reasoning,
                )?;
                let next = revised_selection(&ticket, &current, &body, reasoning)?;
                save_ticket(tx, id, &next)?;
                ticket.revision.0 += 1;
                ticket.updated_unix_ms = crate::unix_ms();
                super::super::relational::save_ticket_header(tx, &mut ticket)?;
                event(tx, "ticket.updated", id.to_string(), &ticket)?;
                Ok(next)
            },
        );
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/store/models/task_selection_tests.rs"]
mod tests;
