use super::*;
use factory_protocol::input_purges::*;
use std::collections::{BTreeMap, BTreeSet};
#[path = "input_purges/work.rs"]
mod work;

const NEXT_PURGE_SQL: &str = "SELECT ticket_id,prepared,input_version FROM input_purges p WHERE complete=0
    AND ((prepared=0 AND checked_ms=0) OR (prepared=1
        AND NOT EXISTS(SELECT 1 FROM input_purge_jobs j WHERE j.ticket_id=p.ticket_id AND j.complete=0)))
    ORDER BY checked_ms,rowid LIMIT 1";

// A concrete, already reported storage/identity failure does not improve by
// repeating the same destructive preflight every fifteen seconds. Keep the job
// visible and durable, but recheck failed prerequisites at a lower rate.
const PENDING_RUNNER_JOBS_SQL: &str = "WITH pending AS (
    SELECT request_id,ticket_id,checked_ms,rowid FROM input_purge_jobs
    WHERE runner_id=$1 AND complete=0 AND retryable
      AND checked_ms<=CASE WHEN blocker IS NULL THEN $2::bigint ELSE $3::bigint END
    ORDER BY checked_ms,rowid LIMIT 10)
    SELECT p.request_id,p.ticket_id,c.command_id,c.root_command_id,
        c.ownership_epoch,c.may_have_session
    FROM pending p LEFT JOIN input_purge_job_commands c ON c.request_id=p.request_id
    ORDER BY p.checked_ms,p.rowid,c.position";

const NEXT_SCOPED_RECEIPT_SQL: &str = "WITH scoped AS MATERIALIZED (
    SELECT request_id FROM request_scopes WHERE scope_id=ANY($1::text[]))
    SELECT r.rowid,r.id FROM scoped s JOIN requests r ON r.id=s.request_id
    WHERE r.rowid>$2 AND r.has_attachment ORDER BY r.rowid LIMIT 1";

pub(super) fn remember(tx: &Transaction<'_>, ticket: TicketId, command: CommandId) -> Result<()> {
    tx.execute("INSERT INTO intent_input_commands(ticket_id,command_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
        params![ticket.to_string(), command.to_string()])?;
    Ok(())
}

pub(super) fn requested_sql(root: &'static str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM (
            SELECT id FROM commands WHERE id={root}
            UNION ALL SELECT command_id FROM command_agents WHERE continuation_root={root}
        ) family JOIN input_purge_commands p ON p.command_id=family.id
        JOIN input_purges i ON i.ticket_id=p.ticket_id WHERE i.prepared=1)"
    )
}

pub(super) fn requested(tx: &Connection, root: CommandId) -> Result<bool> {
    Ok(tx.query_row(
        &format!("SELECT {}", requested_sql("$1")),
        [root.to_string()],
        |row| row.get(0),
    )?)
}

fn link(tx: &Transaction<'_>, ticket: TicketId, command: &str) -> Result<()> {
    if command.parse::<CommandId>().is_ok() {
        tx.execute("INSERT INTO input_purge_commands(ticket_id,command_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
            params![ticket.to_string(), command])?;
    }
    Ok(())
}

/// Capture references before deletion closes/removes routing and question state.
pub(super) fn request(tx: &Transaction<'_>, ticket: &Ticket) -> Result<()> {
    tx.execute(
        "INSERT INTO input_purges(ticket_id) VALUES($1) ON CONFLICT DO NOTHING",
        [ticket.id.to_string()],
    )?;
    for id in [ticket.execution_command, ticket.requested_session]
        .into_iter()
        .flatten()
    {
        link(tx, ticket.id, &id.to_string())?;
    }
    let routing: Option<String> = tx
        .query_row(
            "SELECT command_id FROM task_routing WHERE ticket_id=$1",
            [ticket.id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(command) = routing {
        link(tx, ticket.id, &command)?;
    }
    let mut stmt =
        tx.prepare("SELECT source_id,reviewer_id,rework_id FROM validations WHERE ticket_id=$1")?;
    for row in stmt.query_map([ticket.id.to_string()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (source, reviewer, rework) = row?;
        for id in [Some(source), Some(reviewer), rework].into_iter().flatten() {
            link(tx, ticket.id, &id)?;
        }
    }
    Ok(())
}

struct TicketLinks {
    project_id: ProjectId,
    key: Option<String>,
    execution_command: Option<CommandId>,
}

// Repeated progress events do not create new ownership relationships. Select
// each historical relationship once before doing any serialized write work.
const TICKET_HISTORY_SQL: &str = "SELECT DISTINCT project_id,entity_key,command_id FROM events
    WHERE aggregate_id=$1 AND ticket_id=$1 AND project_id IS NOT NULL";

fn ticket_history(tx: &Connection, ticket: TicketId) -> Result<Vec<TicketLinks>> {
    let mut result = Vec::new();
    result.push(tx.query_row(
        "SELECT project_id,key,execution_command FROM tickets WHERE id=$1",
        [ticket.to_string()],
        |r| {
            Ok(TicketLinks {
                project_id: r
                    .get::<_, String>(0)?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                key: r.get(1)?,
                execution_command: r
                    .get::<_, Option<String>>(2)?
                    .map(|id| id.parse().map_err(|_| pg::Error::Conversion))
                    .transpose()?,
            })
        },
    )?);
    let mut stmt = tx.prepare(TICKET_HISTORY_SQL)?;
    for row in stmt.query_map([ticket.to_string()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (pid, key, cmd) = row?;
        if let Ok(project_id) = pid.parse() {
            result.push(TicketLinks {
                project_id,
                key,
                execution_command: cmd.and_then(|s| s.parse().ok()),
            });
        }
    }
    Ok(result)
}

fn blocker(tx: &Transaction<'_>, ticket: TicketId, reason: &str, solution: &str) -> Result<()> {
    let previous: (Option<String>, Option<String>) = tx.query_row(
        "SELECT blocker,solution FROM input_purges WHERE ticket_id=$1",
        [ticket.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    tx.execute(
        "UPDATE input_purges SET checked_ms=$2,blocker=$3,solution=$4 WHERE ticket_id=$1",
        params![
            ticket.to_string(),
            super::super::unix_ms(),
            reason,
            solution
        ],
    )?;
    if previous != (Some(reason.into()), Some(solution.into())) {
        event(
            tx,
            "attachments.purge_blocked",
            ticket.to_string(),
            &serde_json::json!({"ticket_id":ticket,"blocker":reason,"solution":solution}),
        )?;
    }
    Ok(())
}

struct PurgeCommand {
    id: CommandId,
    root: CommandId,
    runner_id: RunnerId,
    ownership_epoch: u64,
    kind: CommandKind,
    state: CommandState,
    inputs: bool,
    may_have_session: bool,
}

impl PurgeCommand {
    fn session_root(&self) -> CommandId {
        self.root
    }
}

const EXPAND_SCOPE_SQL: &str = "WITH roots AS (
    SELECT COALESCE(a.continuation_root,c.id) AS id FROM commands c
    JOIN streams s ON s.id=c.stream_id LEFT JOIN command_agents a ON a.command_id=c.id
    WHERE s.project_id=$1 AND c.id=ANY($2::text[]))
    SELECT c.id FROM commands c JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$1 AND c.id IN (SELECT id FROM roots)
    UNION SELECT c.id FROM command_agents a JOIN commands c ON c.id=a.command_id
        JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$1 AND a.continuation_root IN (SELECT id FROM roots)
    UNION SELECT command_id FROM supervisor_evaluations WHERE target_command_id=ANY($2::text[])";

fn expand_scope(
    tx: &Connection,
    project: ProjectId,
    mut selected: BTreeSet<String>,
) -> Result<BTreeSet<String>> {
    loop {
        let before = selected.len();
        let mut statement = tx.prepare(EXPAND_SCOPE_SQL)?;
        for id in statement.query_map(
            params![
                project.to_string(),
                selected.iter().cloned().collect::<Vec<_>>()
            ],
            |row| row.get::<_, String>(0),
        )? {
            selected.insert(id?);
        }
        if selected.len() == before {
            return Ok(selected);
        }
    }
}

enum Preparation {
    Blocked(String, String),
    Ready {
        commands: Vec<PurgeCommand>,
        roots_with_inputs: BTreeSet<CommandId>,
    },
}

enum PurgePlan {
    Prepare(Preparation),
    Cleanup(work::Cleanup),
}

fn preparation_blocker(
    reason: impl Into<String>,
    solution: impl Into<String>,
) -> Result<Preparation> {
    Ok(Preparation::Blocked(reason.into(), solution.into()))
}

// Discovery and provenance checks use a reserved background MVCC snapshot.
// No history traversal, attachment decoding or scope expansion owns the writer.
// Start with the small deletion scope, not every retained ticket and its history.
// Historical references still protect completed and re-routed intents.
const RETAINED_SESSION_SQL: &str = "WITH owners AS (
    SELECT id FROM tickets WHERE project_id=$1 AND execution_command=ANY($2::text[])
    UNION SELECT id FROM tickets WHERE project_id=$1 AND requested_session=ANY($3::text[])
    UNION SELECT ticket_id FROM events WHERE command_id=ANY($2::text[]) AND ticket_id=aggregate_id
    UNION SELECT ticket_id FROM events WHERE requested_session_id=ANY($3::text[]) AND ticket_id=aggregate_id)
    SELECT COALESCE(NULLIF(t.key,''),t.id) FROM owners o JOIN tickets t ON t.id=o.id
    WHERE t.project_id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
    LIMIT 1";

fn redact_scoped(value: &mut serde_json::Value, ids: &BTreeSet<String>) -> usize {
    if let Some(object) = value.as_object() {
        if ["id", "ticket_id", "command_id", "root_command_id"]
            .iter()
            .any(|key| {
                object
                    .get(*key)
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|id| ids.contains(id))
            })
        {
            return redact_input_attachments(value);
        }
    }
    match value {
        serde_json::Value::Array(values) => values
            .iter_mut()
            .map(|value| redact_scoped(value, ids))
            .sum(),
        serde_json::Value::Object(values) => values
            .values_mut()
            .map(|value| redact_scoped(value, ids))
            .sum(),
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CleanupCursor {
    phase: usize,
    item: usize,
    after: u64,
}

// Read-only planning can skip empty cursor slots, but yields before a second
// mutation. None of this budget is spent holding the workflow writer lock.
const CLEANUP_MAX_STEPS: usize = 32;
const CLEANUP_MAX_BYTES: usize = 512 * 1024;
const CLEANUP_TIME_BUDGET: std::time::Duration = std::time::Duration::from_millis(50);

impl CleanupCursor {
    fn advance_phase(&mut self) {
        self.phase += 1;
        self.item = 0;
        self.after = 0;
    }
}

const CLEANUP_TABLES: &[(&str, &str, &str)] = &[
    ("tickets", "", "id"),
    ("commands", "", "id"),
    ("questions", "data", "command_id"),
    ("events", "payload", "aggregate_id"),
    ("archive_messages", "data", "command_id"),
    // Keep this phase slot stable for persisted cursors. Typed excerpt messages
    // contain text, never attachment objects requiring structural redaction.
    ("excerpts", "", "command_id"),
    ("session_prompt_queue", "", "command_id"),
    ("deferred_manual_turns", "", "root_id"),
    ("task_routing", "", "ticket_id"),
    ("archive_status", "", "command_id"),
    ("supervisor_evaluations", "", "command_id"),
    ("question_evaluations", "", "question_id"),
    ("memory_evaluations", "", "source_command_id"),
    ("runtime_terminations", "", "command_id"),
    ("knowledge", "", "ticket_id"),
];

/// Called only after provenance, shared-session protection and Runner deletion
/// confirmations have succeeded. Remove this owner's links, then collect only
/// the blobs they referenced; never scan or delete unrelated originals.
pub(super) fn purge_ticket_inputs(tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
    let mut statement =
        tx.prepare("DELETE FROM ticket_attachments WHERE ticket_id=$1 RETURNING blob_digest")?;
    let digests = statement
        .query_map([ticket.to_string()], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    super::relational::collect_input_blobs(tx, digests)
}

pub(super) fn purge_command_inputs(tx: &Transaction<'_>, command: CommandId) -> Result<()> {
    let mut statement =
        tx.prepare("DELETE FROM command_attachments WHERE command_id=$1 RETURNING blob_digest")?;
    let digests = statement
        .query_map([command.to_string()], |row| row.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    super::relational::collect_input_blobs(tx, digests)
}

fn finish(tx: &Connection, ticket: TicketId) -> Result<Option<work::Cleanup>> {
    use work::Action;
    let started = std::time::Instant::now();
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM input_purge_jobs WHERE ticket_id=$1 AND complete=0)",
        [ticket.to_string()],
        |row| row.get::<_, bool>(0),
    )? {
        return Ok(None);
    }
    let mut ids = BTreeSet::from([ticket.to_string()]);
    let mut stmt = tx.prepare(
        "SELECT command_id FROM input_purge_commands WHERE ticket_id=$1 ORDER BY command_id",
    )?;
    let commands = stmt
        .query_map([ticket.to_string()], |row| row.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    ids.extend(commands.iter().cloned());
    let mut stmt = tx.prepare("SELECT id FROM questions WHERE command_id=ANY($1::text[])")?;
    for id in stmt.query_map([commands.clone()], |row| row.get::<_, String>(0))? {
        ids.insert(id?);
    }
    let before = work::cursor(tx, ticket)?;
    let mut cursor = before;
    let mut action = Action::None;
    let ordered_ids = ids.iter().cloned().collect::<Vec<_>>();
    let mut bytes = 0usize;
    // Read-only planning yields after one mutation candidate. A large record's
    // decoding/redaction may exceed this read budget, never a writer lease.
    for step in 0..CLEANUP_MAX_STEPS {
        if !action.is_empty() || !cleanup_step_allowed(step, bytes, started.elapsed()) {
            break;
        }
        if let Some(&(table, column, _scope)) = CLEANUP_TABLES.get(cursor.phase) {
            if table == "tickets" {
                action = Action::TicketInputs;
                cursor.advance_phase();
                continue;
            }
            if matches!(
                table,
                "commands" | "session_prompt_queue" | "deferred_manual_turns"
            ) {
                // Preserve offsets in old cursors, but never schedule a write
                // per unrelated question, ticket or attachment-free command.
                let Some((item, id)) = work::next_attachment(tx, table, &ordered_ids, cursor.item)?
                else {
                    cursor.advance_phase();
                    continue;
                };
                action = match table {
                    "commands" => {
                        Action::CommandInputs(id.parse().map_err(|_| StoreError::Internal)?)
                    }
                    "session_prompt_queue" => {
                        Action::QueuedInputs(id.parse().map_err(|_| StoreError::Internal)?)
                    }
                    _ => Action::DeferredInputs(id),
                };
                cursor.item = item + 1;
                cursor.after = 0;
                continue;
            }
            if column.is_empty() {
                cursor.advance_phase();
                continue;
            }
            let Some(id) = ordered_ids.get(cursor.item) else {
                cursor.phase += 1;
                cursor.item = 0;
                cursor.after = 0;
                continue;
            };
            if table == "questions" {
                // The closed native form/permission contract contains no inline
                // attachment fields. Unsupported legacy payloads block schema 76
                // rather than being silently lost or bypassing purge protection.
                cursor.item += 1;
                cursor.after = 0;
            } else if table == "events" {
                let row: Option<(u64, String)> = tx.query_row(
                    "SELECT sequence,kind FROM events WHERE aggregate_id=$1 AND has_attachment AND sequence>$2 ORDER BY sequence LIMIT 1",
                    params![id.as_str(), cursor.after], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
                if let Some((seq, kind)) = row {
                    cursor.after = seq;
                    if let Some(mut val) =
                        super::structured_storage::event_payloads_by_sequences(tx, &[seq])?
                            .remove(&seq)
                    {
                        bytes = bytes.saturating_add(4096);
                        if redact_input_attachments(&mut val) > 0 {
                            action = Action::Event {
                                sequence: seq,
                                kind,
                                value: val,
                            };
                        }
                    }
                } else {
                    cursor.item += 1;
                    cursor.after = 0;
                }
            } else if table == "archive_messages" {
                let row: Option<(u64, i32, bool)> = tx
                    .query_row(
                        &super::structured_storage::archive_purge_page_query(),
                        params![id.as_str(), cursor.after],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )
                    .optional()?;
                if let Some((seq, est, has_attachment)) = row {
                    let previous_after = cursor.after;
                    cursor.after = seq;
                    bytes = bytes.saturating_add(est.max(0) as usize);
                    if has_attachment {
                        if let Some((runner, command)) = work::archive_purge_job(tx, ticket, id)? {
                            cursor.after = previous_after;
                            action = Action::RunnerPurge { runner, command };
                            break;
                        }
                        if let Some(mut val) =
                            super::structured_storage::archive_messages_by_sequences(tx, &[seq])?
                                .remove(&seq)
                        {
                            if redact_input_attachments(&mut val) > 0 {
                                let serialized = serde_json::to_string(&val)?;
                                let hash = format!("{:x}", Sha256::digest(serialized.as_bytes()));
                                action = Action::Archive {
                                    sequence: seq,
                                    hash,
                                    value: val,
                                    bytes: serialized.len(),
                                };
                            }
                        }
                    }
                } else {
                    cursor.item += 1;
                    cursor.after = 0;
                }
            } else {
                cursor.item += 1;
                cursor.after = 0;
            }
        } else if cursor.phase == CLEANUP_TABLES.len() {
            // Use indexed structural references, not substring scans of every
            // historical receipt. Keep fingerprints so replay cannot resurrect bytes.
            let row: Option<(u64, String)> = tx
                .query_row(
                    NEXT_SCOPED_RECEIPT_SQL,
                    params![ordered_ids.clone(), cursor.after],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if let Some((rowid, id)) = row {
                cursor.after = rowid;
                let mut value = super::structured_storage::load_request_value_by_str(tx, &id)?;
                bytes = bytes.saturating_add(4096);
                if redact_scoped(&mut value, &ids) > 0 {
                    action = Action::Receipt { id, value };
                }
            } else {
                cursor.phase += 1;
                cursor.item = 0;
                cursor.after = 0;
            }
        } else if let Some(command) = commands.get(cursor.item) {
            let rowid: Option<u64> = tx
                .query_row(
                    "SELECT rowid FROM archive_blob_chunks
                WHERE command_id=$1 ORDER BY rowid LIMIT 1",
                    [command],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(rowid) = rowid {
                action = Action::BlobChunk(rowid);
            } else {
                action = Action::ResetBlob(command.clone());
                cursor.item += 1;
            }
        } else {
            action = Action::Complete;
            break;
        }
    }
    Ok(Some(work::Cleanup {
        before,
        after: cursor,
        action,
    }))
}

fn cleanup_step_allowed(step: usize, bytes: usize, elapsed: std::time::Duration) -> bool {
    step == 0
        || (step < CLEANUP_MAX_STEPS && bytes < CLEANUP_MAX_BYTES && elapsed < CLEANUP_TIME_BUDGET)
}

#[cfg(test)]
#[path = "../../tests/unit/store/input_purges/tests.rs"]
mod tests;

mod preparation;
use preparation::*;

mod administration;

fn historical_scope(history: Vec<TicketLinks>) -> (BTreeSet<String>, Vec<String>) {
    let mut commands = BTreeSet::new();
    let mut keys = BTreeSet::new();
    for link in history {
        if let Some(command) = link.execution_command {
            commands.insert(command.to_string());
        }
        if let Some(key) = link.key.filter(|key| !key.is_empty()) {
            keys.insert(key);
        }
    }
    (commands, keys.into_iter().collect())
}

fn plan_is_current(prepared: bool, revision: u64, current: Option<(bool, bool, u64)>) -> bool {
    current == Some((prepared, false, revision))
}

fn purge_status(
    ticket: TicketId,
    complete: bool,
    prepared: bool,
    blocker: Option<String>,
    solution: Option<String>,
    pending: Option<(Option<String>, bool)>,
) -> InputPurgeStatus {
    let cleaning = prepared && pending.is_none();
    let stopped = pending.as_ref().is_some_and(|(_, retryable)| !retryable);
    let pending = pending.and_then(|(blocker, _)| blocker);
    InputPurgeStatus {
        ticket_id: ticket,
        complete,
        blocker: if complete {
            None
        } else if cleaning {
            Some("Serverseitige Anhangbereinigung läuft in begrenzten Schritten.".into())
        } else if stopped {
            pending.or(blocker)
        } else {
            blocker
                .or(pending)
                .or(Some("Runner-Löschbestätigung fehlt.".into()))
        },
        solution: if complete {
            None
        } else if cleaning {
            Some("Die Hintergrundverarbeitung setzt den gespeicherten Löschauftrag automatisch fort; kein erneutes Löschen nötig.".into())
        } else if stopped {
            Some("Automatische Löschversuche sind beendet. Der konkrete Löschfehler bleibt gespeichert; mögliche Datenreste wurden nicht als gelöscht bestätigt.".into())
        } else {
            solution.or(Some("Die betroffenen Runner verbinden bzw. aktualisieren; sie setzen den gespeicherten Löschauftrag automatisch fort.".into()))
        },
    }
}
