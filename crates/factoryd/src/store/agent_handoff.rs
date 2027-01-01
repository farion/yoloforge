//! A tool requests handoff; only a settled Runner snapshot releases it.
//! While held=1, manual_sessions.review_source is the durable pending source.
//! After release it retains its existing meaning: the exact source for Review.
use super::*;

#[derive(Debug, PartialEq, Eq)]
enum SnapshotState {
    TurnRunning,
    Retry,
    Blocked,
    Ready,
}

fn snapshot_state(command: &RunnerCommand) -> SnapshotState {
    if matches!(
        command.state,
        CommandState::Pending | CommandState::Accepted
    ) {
        SnapshotState::TurnRunning
    } else if review_snapshot_retry_pending(command) {
        SnapshotState::Retry
    } else if review_handoff_ready(command) {
        SnapshotState::Ready
    } else {
        SnapshotState::Blocked
    }
}

pub(super) fn pending_status(command: &RunnerCommand, confirmed: bool) -> TicketState {
    match snapshot_state(command) {
        SnapshotState::TurnRunning if command.state == CommandState::Pending => {
            TicketState::ImplementationStarting
        }
        SnapshotState::TurnRunning => match command.agent_progress.as_ref().map(|p| p.phase) {
            Some(AgentPhase::Finalizing | AgentPhase::Succeeded) => {
                TicketState::ImplementationSaving
            }
            _ => TicketState::InProgress,
        },
        SnapshotState::Retry => TicketState::SnapshotRetry,
        SnapshotState::Blocked => TicketState::HandoffBlocked,
        SnapshotState::Ready if confirmed => TicketState::ValidationQueued,
        SnapshotState::Ready => TicketState::HandoffPending,
    }
}

pub(super) fn is_request(external: &ExternalQuestion) -> bool {
    external.kind == QuestionKind::Permission
        && external.payload["action"] == FACTORY_HANDOFF_ACTION
}

pub(super) fn request(
    tx: &Transaction<'_>,
    command: &RunnerCommand,
    external: &ExternalQuestion,
) -> Result<()> {
    let payload = &external.payload;
    let tool = payload["source"]["id"].as_str().filter(|s| !s.is_empty());
    if !agent_can_handoff(command)
        || command.state != CommandState::Accepted
        || payload["source"]["type"] != "tool"
        || tool.is_none()
        || payload["resources"] != serde_json::json!([tool.unwrap_or_default()])
        || payload["metadata"]["factory_handoff"] != serde_json::json!({})
    {
        return Err(StoreError::Invalid(
            "Übergabe nur aus dem aktuellen Implementer-Tool ohne fremde Ziel-IDs möglich.",
        ));
    }
    let root = command.session_root();
    let (latest, owner, mut ticket) = super::manual_sessions::context(tx, root)?;
    if latest.id != command.id {
        return Err(StoreError::Invalid(
            "Übergabe stammt nicht aus dem aktuellen Session-Turn.",
        ));
    }
    let already = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM manual_sessions
        WHERE root_id=$1 AND held=1 AND review_source=$2)",
        params![root.to_string(), command.id.to_string()],
        |r| r.get::<_, bool>(0),
    )?;
    if already {
        return Ok(());
    }
    tx.execute("INSERT INTO manual_sessions(root_id,stream_id,ticket_id,held,review_source)
        VALUES($1,$2,$3,1,$4) ON CONFLICT(root_id) DO UPDATE SET held=1,review_source=excluded.review_source",
        params![root.to_string(), owner.id.to_string(), ticket.id.to_string(), command.id.to_string()])?;
    ticket.status = TicketState::InProgress;
    ticket.routing_note.clear();
    super::scheduler::save_ticket(tx, &mut ticket)?;
    event(
        tx,
        "session.handoff_requested",
        root.to_string(),
        &serde_json::json!({"source":command.id}),
    )
}

pub(super) fn supersede(tx: &Transaction<'_>, root: CommandId) -> Result<()> {
    let changed = tx.execute(
        "UPDATE manual_sessions SET review_source=NULL
        WHERE root_id=$1 AND held=1 AND review_source IS NOT NULL",
        [root.to_string()],
    )?;
    if changed != 0 {
        let ticket=super::relational::select_tickets(tx,
            "SELECT t.id FROM manual_sessions m JOIN tickets t ON t.id=m.ticket_id WHERE m.root_id=$1",
            [root.to_string()])?.pop();
        if let Some(mut ticket) = ticket {
            if matches!(
                ticket.status,
                TicketState::HandoffPending | TicketState::ImplementationSaving
            ) {
                ticket.status = TicketState::InProgress;
                ticket.routing_note.clear();
                super::scheduler::save_ticket(tx, &mut ticket)?;
            }
        }
        event(tx, "session.handoff_superseded", root.to_string(),
            &"Übergabewunsch ist nicht mehr aktuell. Aktuellen Sessionstand prüfen und gegebenenfalls erneut übergeben.")?;
    }
    Ok(())
}

/// A native follow-up invalidates the pending snapshot, not automatic ownership.
/// The inbox seal prevents the current execution from completing before the
/// newly accepted input has reached OpenCode.
pub(super) fn supersede_for_native_input(tx: &Transaction<'_>, root: CommandId) -> Result<()> {
    let changed = tx.execute(
        "UPDATE manual_sessions SET review_source=NULL,held=0
        WHERE root_id=$1 AND held=1 AND review_source IS NOT NULL",
        [root.to_string()],
    )?;
    if changed != 0 {
        let ticket = super::relational::select_tickets(tx,
            "SELECT t.id FROM manual_sessions m JOIN tickets t ON t.id=m.ticket_id WHERE m.root_id=$1",
            [root.to_string()])?.pop();
        if let Some(mut ticket) = ticket {
            if matches!(
                ticket.status,
                TicketState::HandoffPending | TicketState::ImplementationSaving
            ) {
                ticket.status = TicketState::InProgress;
                ticket.routing_note.clear();
                super::scheduler::save_ticket(tx, &mut ticket)?;
            }
        }
        event(
            tx,
            "session.handoff_superseded",
            root.to_string(),
            &"Der Implementer verarbeitet die zusätzliche Anforderung vor dem Review.",
        )?;
    }
    Ok(())
}

pub(super) fn advance(tx: &Transaction<'_>, project: Option<ProjectId>) -> Result<()> {
    resume_recovered_snapshots(tx, project)?;
    let scope=project.map_or_else(||"TRUE".into(),|id|format!(
        "EXISTS(SELECT 1 FROM tickets scoped WHERE scoped.id=manual_sessions.ticket_id AND scoped.project_id='{id}')"));
    let rows = tx.prepare(&format!("SELECT root_id,review_source FROM manual_sessions WHERE {scope} AND held=1 AND review_source IS NOT NULL"))?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    for (root, source) in rows {
        let root: CommandId = root.parse().map_err(|_| StoreError::Internal)?;
        let (command, owner, mut ticket) = match super::manual_sessions::context(tx, root) {
            Ok(value) => value,
            Err(StoreError::NotFound | StoreError::WorkConflict) => {
                supersede(tx, root)?;
                continue;
            }
            Err(error) => return Err(error),
        };
        if command.id.to_string() != source || !agent_can_handoff(&command) {
            supersede(tx, root)?;
            continue;
        }
        // A between-prompt must run next, not prevent the current tool from
        // finishing. Acknowledge the control call and wait; the new turn will
        // request its own handoff after processing the user's actual input.
        if super::manual_sessions::has_deferred(tx, root)? {
            continue;
        }
        if !super::intent_inputs::review_ready(tx, command.id)? {
            continue;
        }
        let snapshot = snapshot_state(&command);
        if snapshot == SnapshotState::TurnRunning {
            continue;
        }
        if snapshot == SnapshotState::Retry && !super::validation::can_review_report(tx, &command)?
        {
            // Keep the acknowledged source and manual ownership until recovery
            // has secured this exact result. Do not send it back to orchestration.
            if ticket.status != TicketState::SnapshotRetry {
                ticket.status = TicketState::SnapshotRetry;
                ticket.routing_note = SNAPSHOT_RETRY_NOTE.into();
                super::scheduler::save_ticket(tx, &mut ticket)?;
            }
            continue;
        }
        if snapshot == SnapshotState::Blocked {
            tx.execute(
                "UPDATE manual_sessions SET review_source=NULL WHERE root_id=$1",
                [root.to_string()],
            )?;
            ticket.status = TicketState::HandoffBlocked;
            ticket.routing_note = if !implementation_complete(&command) {
                "Der Implementer-Turn wurde nicht erfolgreich abgeschlossen; die Factory prüft die Wiederaufnahme des erhaltenen Arbeitsstands."
             } else {
                "Der abgeschlossene Implementer-Turn hat keinen verwalteten Review-Snapshot erzeugt."
            }.into();
            super::scheduler::save_ticket(tx, &mut ticket)?;
            super::desktop::require_intent_attention(tx, &ticket, &ticket.routing_note)?;
            continue;
        }
        if !handoff_answered(tx, command.id)? {
            if ticket.status != TicketState::HandoffPending {
                ticket.status = TicketState::HandoffPending;
                ticket.routing_note.clear();
                super::scheduler::save_ticket(tx, &mut ticket)?;
            }
            continue;
        }
        if !super::manual_sessions::idle(tx, &command)?
            || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
            || tx.query_row(
                "SELECT paused
                FROM active_projects WHERE id=$1",
                [owner.project_id.to_string()],
                |r| r.get::<_, bool>(0),
            )?
        {
            continue;
        }
        let released = tx.execute(
            "UPDATE manual_sessions SET held=0,
            review_source=CASE WHEN EXISTS(SELECT 1 FROM manual_session_turns WHERE root_id=$1)
                OR EXISTS(SELECT 1 FROM session_prompt_queue WHERE command_id=$1)
                THEN review_source ELSE NULL END
             WHERE root_id=$1 AND review_source=$2 AND held=1",
            params![root.to_string(), source],
        )?;
        let Some(status) = released_status(released) else {
            continue;
        };
        if ticket.status != TicketState::ValidationQueued || !ticket.routing_note.is_empty() {
            ticket.status = status;
            ticket.routing_note.clear();
            super::scheduler::save_ticket(tx, &mut ticket)?;
        }
        event(tx, "session.manual", root.to_string(), &false)?;
    }
    Ok(())
}

pub(super) fn latest_grant_sql(command: &str) -> String {
    format!("SELECT q.id FROM questions q
            JOIN question_native n ON n.question_id=q.id
            JOIN question_answer_values a ON a.question_id=q.id AND a.field_key_utf8=convert_to('decision','UTF8')
            WHERE q.command_id={command} AND q.kind='permission'
              AND n.permission_action=convert_to($2,'UTF8')
              AND a.kind='text' AND a.text_utf8=convert_to('once','UTF8')
            ORDER BY q.rowid DESC NULLS LAST LIMIT 1")
}

pub(super) fn handoff_answered(tx: &Transaction<'_>, command: CommandId) -> Result<bool> {
    let receipt: Option<String> = tx
        .query_row(
            &format!(
                "SELECT state FROM questions WHERE id=({})",
                latest_grant_sql("$1")
            ),
            params![command.to_string(), FACTORY_HANDOFF_ACTION],
            |r| r.get(0),
        )
        .optional()?;
    Ok(receipt.as_deref() == Some("answered"))
}

// Missing snapshots clear the pending handoff source but retain manual ownership.
// Recovery later queues Review; restore the original acknowledged handoff so the
// normal archive/control checks can release that ownership before publication.
// This also repairs snapshots recovered before this fix was installed.
fn resume_recovered_snapshots(tx: &Transaction<'_>, project: Option<ProjectId>) -> Result<()> {
    let scope = crate::background::project_scope(project, "t.project_id");
    let roots = tx.prepare(&format!("SELECT m.root_id FROM manual_sessions m
        JOIN tickets t ON t.id=m.ticket_id
        JOIN commands c ON c.id=t.execution_command AND c.stream_id=m.stream_id
        WHERE {scope} AND m.held=1 AND m.review_source IS NULL
          AND factory_intent_lifecycle(t.status)='validating' AND c.state='succeeded'
          AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
          AND EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=c.id AND e.kind='validation.snapshot_recovered')"))?
        .query_map([], |r| r.get::<_, String>(0))?.collect::<pg::Result<Vec<_>>>()?;
    for root in roots {
        let root = root.parse().map_err(|_| StoreError::Internal)?;
        let (command, _, ticket) = match super::manual_sessions::context(tx, root) {
            Ok(context) => context,
            Err(StoreError::NotFound | StoreError::WorkConflict) => continue,
            Err(error) => return Err(error),
        };
        if ticket.execution_command != Some(command.id) {
            continue;
        }
        let snapshot = review_handoff_ready(&command);
        if recovered_handoff_ready(
            ticket.status,
            command.state,
            snapshot,
            agent_can_handoff(&command) && handoff_answered(tx, command.id)?,
        ) {
            tx.execute(
                "UPDATE manual_sessions SET review_source=$1
                WHERE root_id=$2 AND held=1 AND review_source IS NULL",
                params![command.id.to_string(), root.to_string()],
            )?;
        }
    }
    Ok(())
}

fn recovered_handoff_ready(
    status: TicketState,
    state: CommandState,
    snapshot: bool,
    authorized: bool,
) -> bool {
    status.lifecycle() == TicketState::Validating
        && state == CommandState::Succeeded
        && snapshot
        && authorized
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/agent_handoff/support/stateless_snapshot_timeout_keeps_completed_implementation_out_of_orchestration.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/agent_handoff/support/stateless_recovered_snapshot_resumes_only_the_acknowledged_review_handoff.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/agent_handoff/support/stateless_handoff_resumes_the_same_saved_turn_without_replaying_work.rs"));

fn released_status(affected: usize) -> Option<TicketState> {
    (affected == 1).then_some(TicketState::Validating)
}
