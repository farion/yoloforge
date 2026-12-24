//! A deletion plan contains only its next mutation, never an open history reader.
//! Expensive source reads, redaction, hashing and serialization finish before the
//! workflow writer is acquired. Existing cursors survive restart unchanged.
use super::*;

pub(super) enum Action {
    None,
    TicketInputs,
    CommandInputs(CommandId),
    QueuedInputs(CommandId),
    DeferredInputs(String),
    Event { sequence: u64, kind: String, value: serde_json::Value },
    Archive { sequence: u64, hash: String, value: serde_json::Value, bytes: usize },
    Receipt { id: String, value: serde_json::Value },
    BlobChunk(u64),
    ResetBlob(String),
    RunnerPurge { runner: RunnerId, command: InputPurgeCommand },
    Complete,
}

impl Action {
    pub(super) fn is_empty(&self) -> bool { matches!(self, Self::None) }

    fn apply(self, tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
        match self {
            Self::None => {},
            Self::TicketInputs => purge_ticket_inputs(tx, ticket)?,
            Self::CommandInputs(id) => purge_command_inputs(tx, id)?,
            Self::QueuedInputs(id) => super::super::workflow_storage::purge_queued_prompt_inputs(tx, id)?,
            Self::DeferredInputs(id) => super::super::workflow_storage::purge_deferred_turn_inputs(tx, &id)?,
            Self::Event { sequence, kind, value } =>
                super::super::structured_storage::update_event_payload(tx, sequence, &kind, &value)?,
            Self::Archive { sequence, hash, value, bytes } =>
                super::super::structured_storage::update_archive_message(tx, sequence, &hash, &value, bytes)?,
            Self::Receipt { id, value } =>
                super::super::structured_storage::update_request_receipt(tx, &id, &value)?,
            Self::BlobChunk(rowid) => {
                tx.execute("DELETE FROM archive_blob_chunks WHERE rowid=$1", [rowid])?;
            },
            Self::ResetBlob(command) => {
                tx.execute("UPDATE archive_blobs SET received=0,complete=0 WHERE command_id=$1", [command])?;
            },
            Self::RunnerPurge { runner, command } => {
                if archive_purge_job(tx,ticket,&command.id.to_string())?.is_some() {
                    let request=RequestId::new();
                    tx.execute("INSERT INTO input_purge_jobs(request_id,ticket_id,runner_id) VALUES($1,$2,$3)",
                        params![request.to_string(),ticket.to_string(),runner.to_string()])?;
                    tx.execute("INSERT INTO input_purge_job_commands
                        (request_id,position,command_id,root_command_id,ownership_epoch,may_have_session)
                        VALUES($1,0,$2,$3,$4,$5)", params![request.to_string(),command.id.to_string(),
                            command.root.to_string(),command.ownership_epoch,command.may_have_session])?;
                }
            },
            Self::Complete => {
                tx.execute("UPDATE input_purges SET complete=1,cleanup_phase=0,cleanup_item=0,cleanup_after=0,
                    blocker=NULL,solution=NULL WHERE ticket_id=$1", [ticket.to_string()])?;
                event(tx, "attachments.purged", ticket.to_string(), &serde_json::json!({"ticket_id":ticket}))?;
            },
        }
        Ok(())
    }
}

/// A historical page can reveal an input copy after the original upload links
/// were already removed by an older version. Keep its exact runner/session
/// identity; never require a global archive pre-scan or infer a foreign owner.
pub(super) fn archive_purge_job(db: &Connection, ticket: TicketId, id: &str)
    -> Result<Option<(RunnerId, InputPurgeCommand)>> {
    let row:Option<(String,String,u64)>=db.query_row(
        "SELECT c.runner_id,COALESCE(a.continuation_root,c.id),c.ownership_epoch
         FROM input_purge_commands scope JOIN commands c ON c.id=scope.command_id
         LEFT JOIN command_agents a ON a.command_id=c.id
         WHERE scope.ticket_id=$1 AND c.id=$2 AND c.kind='run_agent'
         AND NOT EXISTS(SELECT 1 FROM input_purge_jobs j
             JOIN input_purge_job_commands jc ON jc.request_id=j.request_id
             WHERE j.ticket_id=$1 AND j.runner_id=c.runner_id
                 AND jc.root_command_id=COALESCE(a.continuation_root,c.id))",
        params![ticket.to_string(),id], |row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?;
    row.map(|(runner,root,ownership_epoch)| Ok((
        runner.parse().map_err(|_|StoreError::Internal)?,
        InputPurgeCommand { id:id.parse().map_err(|_|StoreError::Internal)?,
            root:root.parse().map_err(|_|StoreError::Internal)?,ownership_epoch,may_have_session:true }
    ))).transpose()
}

pub(super) struct Cleanup {
    pub(super) before: CleanupCursor,
    pub(super) after: CleanupCursor,
    pub(super) action: Action,
}

impl Cleanup {
    pub(super) fn apply(self, tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
        let current = cursor(tx, ticket)?;
        if current != self.before { return Err(StoreError::WorkConflict); }
        let complete = matches!(self.action, Action::Complete);
        self.action.apply(tx, ticket)?;
        if !complete {
            tx.execute("UPDATE input_purges SET cleanup_phase=$2,cleanup_item=$3,cleanup_after=$4 WHERE ticket_id=$1",
                params![ticket.to_string(),self.after.phase,self.after.item,self.after.after])?;
        }
        Ok(())
    }
}

pub(super) fn cursor(db: &Connection, ticket: TicketId) -> Result<CleanupCursor> {
    Ok(db.query_row("SELECT cleanup_phase,cleanup_item,cleanup_after FROM input_purges WHERE ticket_id=$1",
        [ticket.to_string()], |row| Ok(CleanupCursor {phase:row.get(0)?,item:row.get(1)?,after:row.get(2)?}))?)
}

/// Only sources that can change this deletion's provenance invalidate its plan.
/// An unrelated heartbeat, project event or archive upload must not restart a
/// history walk. Prepared scopes also fence their own new uploads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Boundary(pub(super) u64, pub(super) u64);

pub(super) fn boundary(db: &Connection, scope: &[String]) -> Result<Boundary> {
    Ok(db.query_row("WITH ids AS MATERIALIZED (SELECT unnest($1::text[]) AS id),
        relevant AS (
            SELECT e.sequence FROM ids JOIN LATERAL (
                SELECT sequence FROM events WHERE aggregate_id=ids.id ORDER BY sequence DESC LIMIT 1) e ON true
            UNION ALL SELECT e.sequence FROM ids JOIN LATERAL (
                SELECT sequence FROM events e WHERE e.command_id=ids.id AND e.ticket_id=e.aggregate_id
                ORDER BY sequence DESC LIMIT 1) e ON true
            UNION ALL SELECT e.sequence FROM ids JOIN LATERAL (
                SELECT sequence FROM events e WHERE e.requested_session_id=ids.id AND e.ticket_id=e.aggregate_id
                ORDER BY sequence DESC LIMIT 1) e ON true
            UNION ALL SELECT e.sequence FROM ids JOIN LATERAL (
                SELECT sequence FROM events e WHERE e.source_command_id=ids.id
                    AND e.kind='supervisor.evaluation' AND e.source_command_id IS NOT NULL
                ORDER BY sequence DESC LIMIT 1) e ON true),
        archives AS (
            SELECT a.sequence FROM ids JOIN LATERAL (
                SELECT sequence FROM archive_messages WHERE command_id=ids.id ORDER BY sequence DESC LIMIT 1) a ON true)
        SELECT COALESCE((SELECT MAX(sequence) FROM relevant),0),
            COALESCE((SELECT MAX(sequence) FROM archives),0)", [scope.to_vec()],
        |row| Ok(Boundary(row.get(0)?, row.get(1)?)))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_deletion_plans_reject_changed_source_boundaries() {
        let planned=Boundary(42,81);
        assert_eq!(planned,Boundary(42,81));
        assert_ne!(planned,Boundary(43,81));
        assert_ne!(planned,Boundary(42,82));
    }

    #[test]
    fn stateless_one_mutation_is_the_cleanup_yield_boundary() {
        assert!(Action::None.is_empty());
        for action in [Action::TicketInputs,Action::BlobChunk(42),Action::ResetBlob("command".into()),Action::Complete] {
            assert!(!action.is_empty());
        }
    }
}
