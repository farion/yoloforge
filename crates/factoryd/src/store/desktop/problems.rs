use super::*;

pub(in crate::store) fn require_intent_attention(
    tx: &Transaction<'_>,
    ticket: &Ticket,
    reason: &str,
) -> Result<()> {
    report_intent_problem(tx, ticket, reason, None)
}

pub(super) fn intent_problem_lookup_values(
    ticket: TicketId,
    command: CommandId,
    solution: Option<String>,
    reason: &str,
) -> Vec<pg::Value> {
    params![
        INTENT_ATTENTION_EVENT,
        ticket.to_string(),
        command.to_string(),
        solution,
        reason.as_bytes()
    ]
}

pub(in crate::store) fn report_intent_problem(
    tx: &Transaction<'_>,
    ticket: &Ticket,
    reason: &str,
    solution: Option<IntentSolution>,
) -> Result<()> {
    // Queued recovery alone needs no attention, but an explicitly reported fault can.
    if !ticket.status.requires_attention() && ticket.status != TicketState::RecoveryQueued {
        return Ok(());
    }
    let Some(command_id) = ticket.execution_command.or_else(|| {
        (solution == Some(IntentSolution::ReassignSession))
            .then_some(ticket.requested_session)
            .flatten()
    }) else {
        return Ok(());
    };
    let problem = IntentProblem {
        ticket_id: ticket.id,
        command_id,
        reason: reason.into(),
        solution,
        mcp: None,
    };
    let solution_str: Option<String> = match solution {
        None => None,
        Some(s) => serde_json::to_value(s)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned)),
    };
    let existing: bool = tx.query_row(
         "SELECT COALESCE((SELECT (solution IS NOT DISTINCT FROM $4 OR $4::text IS NULL) AND reason=$5
             FROM events WHERE kind=$1 AND aggregate_id=$2 AND command_id=$3
             ORDER BY sequence DESC NULLS LAST LIMIT 1),false)",
        intent_problem_lookup_values(ticket.id,command_id,solution_str,reason),
        |row| row.get(0),
    )?;
    if existing {
        return Ok(());
    }
    event(tx, INTENT_ATTENTION_EVENT, ticket.id.to_string(), &problem)
}

pub(in crate::store) fn report_mcp_blocker(
    tx: &Transaction<'_>,
    owner: &Workstream,
    failed: &RunnerCommand,
) -> Result<()> {
    let Some((_, name, _)) = super::super::tasks::blocked_mcp(failed) else {
        return Ok(());
    };
    for mut ticket in super::super::relational::related_tickets(tx,&owner.ticket_ids,
        "t.execution_command=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        params![failed.id.to_string()])? {
        let reason = format!("Optionales MCP „{name}“ wird ausgelassen; die Factory reiht den gespeicherten Auftrag automatisch erneut ein.");
        ticket.status = TicketState::RecoveryQueued;
        super::super::routing::note(tx, &mut ticket, &reason)?;
    }
    Ok(())
}

pub(in crate::store) fn require_execution_attention(
    tx: &Transaction<'_>,
    owner: &Workstream,
    command: CommandId,
    reason: &str,
) -> Result<()> {
    for ticket in super::super::relational::related_tickets(
        tx,
        &owner.ticket_ids,
        "t.execution_command=$1 AND factory_intent_lifecycle(t.status)='recovery_queued'
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        params![command.to_string()],
    )? {
        require_intent_attention(tx, &ticket, reason)?;
    }
    Ok(())
}

pub(in crate::store) fn intent_problems(tx: &Transaction<'_>) -> Result<Vec<IntentProblem>> {
    intent_problems_for(tx, None)
}

pub(in crate::store) fn intent_problems_for(
    tx: &Transaction<'_>,
    ticket: Option<TicketId>,
) -> Result<Vec<IntentProblem>> {
    let ticket = ticket.map(|id| id.to_string());
    let mut query = tx.prepare(
        "SELECT COALESCE(e.ticket_id,e.aggregate_id) AS ticket_id,e.command_id,e.reason,e.solution,
            e.mcp_blocker_id,e.mcp_blocker_optional
         FROM events e JOIN tickets t ON t.id=e.aggregate_id
         JOIN active_projects p ON p.id=t.project_id
         WHERE e.kind=$1 AND e.command_id IS NOT NULL AND ($2::text IS NULL OR t.id=$2)
           AND NOT t.draft AND (factory_intent_needs_attention(t.status) OR t.status='recovery_queued')
           AND (t.execution_command=e.command_id OR (e.solution='reassign_session'
                AND t.status='waiting_session' AND t.requested_session=e.command_id
                AND t.execution_command IS NULL))
           AND NOT EXISTS(SELECT 1 FROM draft_resets r WHERE r.ticket_id=t.id AND r.completed=0)
           AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
           AND NOT EXISTS(SELECT 1 FROM events newer WHERE newer.kind=e.kind
               AND newer.aggregate_id=e.aggregate_id AND newer.sequence>e.sequence
               AND newer.command_id=e.command_id)
         ORDER BY e.sequence DESC NULLS LAST",
    )?;
    let mut problems = query
        .query_map(
            params![INTENT_ATTENTION_EVENT, ticket],
            super::super::structured_storage::problem_from_event_row,
        )?
        .collect::<pg::Result<Vec<_>>>()?;

    // Only concrete configuration/session faults require human intervention.
    // Automatic Runner retries must never manufacture a user decision.
    let mut technical = tx.prepare(
        "SELECT t.id, c.id,t.status FROM tickets t
         JOIN active_projects p ON p.id=t.project_id
         JOIN commands c ON c.id=t.execution_command
           WHERE ($1::text IS NULL OR t.id=$1) AND t.status IN ('execution_model_missing','execution_model_mismatch','execution_waiting_session')
           AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
            AND c.state='accepted' AND c.kind='run_agent'
         ORDER BY c.rowid NULLS FIRST",
    )?;
    for row in technical.query_map([ticket], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })? {
        let (ticket, command, status) = row?;
        let ticket_id = ticket.parse().map_err(|_| StoreError::Internal)?;
        let command_id = command.parse().map_err(|_| StoreError::Internal)?;
        if problems
            .iter()
            .any(|p| p.ticket_id == ticket_id && p.command_id == command_id)
        {
            continue;
        }
        problems.push(IntentProblem {
            ticket_id, command_id, solution: None, mcp: None,
            reason: if status=="execution_model_missing" {
                "Provider oder Modell fehlen im Auftrag. Modellzugang in den Projekteinstellungen vervollständigen.".into()
            } else if status=="execution_model_mismatch" {
                "Die Modellzuordnung im Runner-Journal weicht vom Auftrag ab. Der Runner startet keinen zweiten Agent mit einem anderen Modell.".into()
            } else {
                "Die gespeicherte OpenCode-Session existiert nicht mehr. Session wiederherstellen oder die Implementierung ausdrücklich neu starten; der Runner sendet den Worker-Prompt nicht doppelt.".into()
            },
        });
    }
    Ok(problems)
}
