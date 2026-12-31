//! Idle checks for automatic setup and transactional cancellation on removal.
use super::*;

pub(super) const WORK_STATUS_SQL: &str = "SELECT
    EXISTS(SELECT 1 FROM commands WHERE runner_id=$1 AND state IN ('pending','accepted'))
    OR EXISTS(SELECT 1 FROM streams WHERE runner_id=$1 AND status NOT IN ('idle','completed'))
    OR EXISTS(SELECT 1 FROM integration_main_deliveries WHERE runner_id=$1 AND lease_until_ms>$2)";

const REMOVED: &str = "Auftrag abgebrochen: Runner entfernt.";

fn cancel_command(command: &mut RunnerCommand) {
    command.state = CommandState::Failed;
    if command.kind == CommandKind::RunAgent {
        let progress = AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase: AgentPhase::Failed,
            summary: REMOVED.into(),
        };
        command.agent_progress = Some(progress.clone());
        command.result = Some(CommandOutput::Agent { agent: progress });
    } else if command.kind == CommandKind::PrepareWorkspace {
        command.agent_progress = None;
        command.result = Some(CommandOutput::WorkspaceError {
            workspace_error: REMOVED.into(),
        });
    }
}

pub(super) fn cancel_all(tx: &Transaction<'_>, runner: RunnerId) -> Result<()> {
    let key = runner.to_string();
    // Match current ownership, including reviews on a separate stream.
    let tickets = super::relational::select_tickets(tx,
        "SELECT t.id FROM tickets t WHERE NOT t.draft
         AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
         AND ((t.execution_command IS NULL AND t.requested_runner=$1) OR EXISTS (
             SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
             WHERE c.runner_id=$1 AND s.runner_id=$1 AND c.ownership_epoch=s.ownership_epoch
             AND c.state IN ('pending','accepted') AND (c.id=t.execution_command
                 OR EXISTS (SELECT 1 FROM stream_tickets st WHERE st.ticket_id=t.id AND st.stream_id=s.id)
                 OR EXISTS (SELECT 1 FROM validations v WHERE v.ticket_id=t.id AND v.retired=0
                     AND v.source_id=t.execution_command AND v.reviewer_id=c.id))))", [&key])?;
    for mut ticket in tickets {
        ticket.status = TicketState::Cancelled;
        ticket.routing_note = REMOVED.into();
        super::scheduler::save_ticket(tx, &mut ticket)?;
        event(tx, "intent.cancelled", ticket.id.to_string(), &ticket)?;
    }
    let chats = tx
        .prepare(
            "SELECT d.id FROM directs d JOIN streams s ON s.id=d.stream_id
        WHERE s.runner_id=$1 AND (EXISTS (SELECT 1 FROM direct_pending_turns WHERE direct_id=d.id)
            OR EXISTS (SELECT 1 FROM session_prompt_queue WHERE deferred_direct_id=d.id))",
        )?
        .query_map([&key], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    for chat in chats {
        let id = chat.parse().map_err(|_| StoreError::Internal)?;
        super::workflow_storage::remove_direct_prompts(tx, id, None)?;
        super::workflow_storage::clear_direct_pending_turn(tx, id)?;
    }
    for mut command in super::command_storage::select(
        tx,
        "SELECT id FROM commands WHERE runner_id=$1 AND state IN ('pending','accepted')",
        [&key],
    )? {
        super::questions::close(tx, command.id)?;
        if command.kind == CommandKind::RunAgent {
            super::compaction::terminate(tx, command.id)?;
            super::session_prompt_queue::seal_lost_source(tx, command.id)?;
            tx.execute(
                "UPDATE session_interrupts SET settled=TRUE WHERE command_id=$1 AND NOT settled",
                [command.id.to_string()],
            )?;
            tx.execute(
                "UPDATE session_prompt_deliveries d SET actual='cancelled',pending=false,error=NULL
                FROM session_prompt_queue q WHERE d.sequence=q.sequence AND q.command_id=$1
                AND d.actual NOT IN ('delivered','cancelled')",
                [command.id.to_string()],
            )?;
        }
        cancel_command(&mut command);
        super::command_storage::save_result(tx, &command)?;
        event(tx, "command.updated", command.id.to_string(), &command)?;
    }
    for mut stream in super::relational::query_streams(
        tx,
        "WHERE s.runner_id=$1 AND s.status NOT IN ('idle','completed')",
        [&key],
    )? {
        super::controls::runner_removed(tx, stream.id)?;
        super::work::save_stream(tx, &mut stream, StreamState::Idle)?;
    }
    super::releases::cancel_on_removal(tx, runner)?;
    tx.execute(
        "DELETE FROM publication_recovery_holds WHERE runner_id=$1",
        [&key],
    )?;
    tx.execute(
        "UPDATE integration_main_deliveries SET lease_until_ms=0,lease_token=NULL,
        state='blocked',blocker=$2 WHERE runner_id=$1 AND state<>'confirmed'",
        params![key, REMOVED],
    )?;
    super::project_checks::interrupt_runner(tx, runner)
}

impl Store {
    pub fn runner_is_busy(&self, runner: RunnerId) -> Result<bool> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(db.query_row(
            WORK_STATUS_SQL,
            params![runner.to_string(), crate::unix_ms()],
            |row| row.get(0),
        )?)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/runner_work/tests.rs"]
mod tests;
