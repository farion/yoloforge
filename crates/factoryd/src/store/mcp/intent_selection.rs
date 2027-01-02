use super::*;

// Older clients stored an Intent's selection on its native session. Read that
// preference until the next save consolidates it into the existing task tables.
pub(super) fn legacy_optional(db: &Connection, ticket: TicketId) -> Result<Option<Vec<String>>> {
    let root = db
        .query_row(
            "SELECT COALESCE(a.continuation_root,a.command_id)
             FROM tickets t JOIN command_agents a ON a.command_id=t.execution_command
             WHERE t.id=$1",
            [ticket.to_string()],
            |row| relational::parsed(row, 0),
        )
        .optional()?;
    match root {
        Some(root) => super::super::session_options::optional(db, root),
        None => Ok(None),
    }
}

fn revised_selection(
    ticket: &Ticket,
    body: &SetIntentMcps,
    grants: &ProjectLocalMcps,
) -> Result<Vec<String>> {
    if ticket.revision != body.expected_revision {
        return Err(StoreError::RevisionConflict(ticket.revision));
    }
    reconcile_optional(grants, &body.optional_mcps, &[])
}

impl Store {
    pub fn intent_mcps(&self, id: TicketId) -> Result<IntentMcps> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let revision = tx
            .query_row(
                "SELECT revision FROM tickets t WHERE t.id=$1
                 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()],
                |row| Ok(Revision(row.get(0)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?;
        Ok(IntentMcps {
            revision,
            optional_mcps: task_optional(&tx, id)?,
        })
    }

    pub fn set_intent_mcps(&self, id: TicketId, body: SetIntentMcps) -> Result<IntentMcps> {
        self.mutate(body.request_id, &format!("mcp.intent/{id}"), &body, |tx| {
            let mut ticket = super::super::relational::load_visible_ticket(tx, id)?;
            let grants = project(tx, ticket.project_id)?;
            let ids = revised_selection(&ticket, &body, &grants)?;
            save_selection(tx, &mut ticket, ids)
        })
    }
}

pub(in super::super) fn save_selection(
    tx: &Transaction<'_>,
    ticket: &mut Ticket,
    ids: Vec<String>,
) -> Result<IntentMcps> {
    let profile = resolve(tx, ticket.project_id, &ids)?;
    // The Intent is the durable selection owner, including before any
    // command exists. Accepted commands and their permissions stay immutable.
    pin(tx, ticket.id, profile, ids.clone())?;
    tx.execute(
        "DELETE FROM session_mcp_overrides WHERE root_id IN (
            SELECT COALESCE(a.continuation_root,a.command_id)
            FROM scheduler_runs r JOIN command_agents a ON a.command_id=r.agent_id
            WHERE r.ticket_id=$1)",
        [ticket.id.to_string()],
    )?;
    clear_inferred(tx, ticket.id)?;
    ticket.revision.0 += 1;
    ticket.updated_unix_ms = crate::unix_ms();
    super::super::relational::save_ticket_header(tx, ticket)?;
    event(tx, "ticket.updated", ticket.id.to_string(), ticket)?;
    Ok(IntentMcps {
        revision: ticket.revision,
        optional_mcps: ids,
    })
}

#[cfg(test)]
#[path = "../../../tests/unit/store/mcp/intent_selection.rs"]
mod tests;
