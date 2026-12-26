use super::*;
use factory_protocol::input_purges::*;
use std::collections::{BTreeMap, BTreeSet};
#[path = "input_purges/work.rs"]
mod work;

const NEXT_PURGE_SQL: &str = "SELECT ticket_id,prepared FROM input_purges p WHERE complete=0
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

pub(super) fn requested(tx: &Connection, root: CommandId) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM input_purge_commands p JOIN commands c ON c.id=p.command_id
        LEFT JOIN command_agents a ON a.command_id=c.id
        JOIN input_purges i ON i.ticket_id=p.ticket_id WHERE i.prepared=1 AND
        (c.id=$1 OR COALESCE(a.continuation_root,c.id)=$1))",
        [root.to_string()], |row| row.get(0))?)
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
    tx.execute("INSERT INTO input_purges(ticket_id) VALUES($1) ON CONFLICT DO NOTHING", [ticket.id.to_string()])?;
    for id in [ticket.execution_command, ticket.requested_session].into_iter().flatten() {
        link(tx, ticket.id, &id.to_string())?;
    }
    let routing: Option<String> = tx.query_row("SELECT command_id FROM task_routing WHERE ticket_id=$1",
        [ticket.id.to_string()], |row| row.get(0)).optional()?;
    if let Some(command) = routing {
        link(tx, ticket.id, &command)?;
    }
    let mut stmt = tx.prepare("SELECT source_id,reviewer_id,rework_id FROM validations WHERE ticket_id=$1")?;
    for row in stmt.query_map([ticket.id.to_string()], |row| Ok((
        row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, Option<String>>(2)?)))? {
        let (source, reviewer, rework) = row?;
        for id in [Some(source), Some(reviewer), rework].into_iter().flatten() { link(tx, ticket.id, &id)?; }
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
    result.push(tx.query_row("SELECT project_id,key,execution_command FROM tickets WHERE id=$1",
        [ticket.to_string()],|r|Ok(TicketLinks {
            project_id:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
            key:r.get(1)?,execution_command:r.get::<_,Option<String>>(2)?
                .map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        }))?);
    let mut stmt = tx.prepare(TICKET_HISTORY_SQL)?;
    for row in stmt.query_map([ticket.to_string()], |r| Ok((
        r.get::<_, String>(0)?,
        r.get::<_, Option<String>>(1)?,
        r.get::<_, Option<String>>(2)?,
    )))? {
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
        "SELECT blocker,solution FROM input_purges WHERE ticket_id=$1", [ticket.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?)))?;
    tx.execute("UPDATE input_purges SET checked_ms=$2,blocker=$3,solution=$4 WHERE ticket_id=$1",
        params![ticket.to_string(), super::super::unix_ms(), reason, solution])?;
    if previous != (Some(reason.into()), Some(solution.into())) {
        event(tx, "attachments.purge_blocked", ticket.to_string(),
            &serde_json::json!({"ticket_id":ticket,"blocker":reason,"solution":solution}))?;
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
    fn session_root(&self) -> CommandId { self.root }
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

fn expand_scope(tx: &Connection,project: ProjectId,mut selected: BTreeSet<String>) -> Result<BTreeSet<String>> {
    loop {
        let before=selected.len();
        let mut statement=tx.prepare(EXPAND_SCOPE_SQL)?;
        for id in statement.query_map(params![project.to_string(),selected.iter().cloned().collect::<Vec<_>>()],
            |row|row.get::<_,String>(0))? {
            selected.insert(id?);
        }
        if selected.len()==before {return Ok(selected);}
    }
}

enum Preparation {
    Blocked(String, String),
    Ready { commands: Vec<PurgeCommand>, roots_with_inputs: BTreeSet<CommandId> },
}

enum PurgePlan {
    Prepare(Preparation),
    Cleanup(work::Cleanup),
}

fn preparation_blocker(reason: impl Into<String>, solution: impl Into<String>) -> Result<Preparation> {
    Ok(Preparation::Blocked(reason.into(), solution.into()))
}

// Discovery and provenance checks use a reserved background MVCC snapshot.
// No history traversal, attachment decoding or scope expansion owns the writer.
fn prepare(tx: &Connection, ticket: TicketId) -> Result<Preparation> {
    let history = ticket_history(tx, ticket)?;
    let current = &history[0];
    let historical = history.iter().filter_map(|value| value.execution_command).collect::<BTreeSet<_>>();
    let keys = history.iter().filter_map(|value| value.key.as_deref()).filter(|key| !key.is_empty()).collect::<BTreeSet<_>>();
    let mut selected = historical.into_iter().map(|command| command.to_string()).collect::<BTreeSet<_>>();
    let mut stmt = tx.prepare("SELECT command_id FROM input_purge_commands WHERE ticket_id=$1
        UNION SELECT command_id FROM intent_input_commands WHERE ticket_id=$1
        UNION SELECT c.id FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE s.project_id=$2 AND c.intent_key=ANY($3::text[])")?;
    for id in stmt.query_map(params![ticket.to_string(),current.project_id.to_string(),
        keys.into_iter().map(str::to_owned).collect::<Vec<_>>()], |row| row.get::<_, String>(0))? {
        selected.insert(id?);
    }
    // Expand only this deletion scope. Never load a project's complete command
    // history or all supervisor evaluations to discover a few relationships.
    let selected=expand_scope(tx,current.project_id,selected)?;
    let mut statement=tx.prepare("SELECT c.id,COALESCE(a.continuation_root,c.id) AS root,
        c.runner_id,c.ownership_epoch::text,c.kind,c.state,
        EXISTS(SELECT 1 FROM command_attachments i WHERE i.command_id=c.id) AS inputs,
        (EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=c.id AND e.entity_state='accepted')
         OR EXISTS(SELECT 1 FROM runtime_bindings b WHERE b.command_id=c.id)
         OR EXISTS(SELECT 1 FROM archive_status a WHERE a.command_id=c.id)) AS may_have_session
        FROM commands c JOIN streams s ON s.id=c.stream_id LEFT JOIN command_agents a ON a.command_id=c.id
        WHERE s.project_id=$1 AND c.id=ANY($2::text[]) ORDER BY c.rowid,c.id")?;
    let commands=statement.query_map(params![current.project_id.to_string(),selected.iter().cloned().collect::<Vec<_>>()],
        |row|Ok(PurgeCommand {
            id:row.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
            root:row.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
            runner_id:row.get::<_,String>(2)?.parse().map_err(|_|pg::Error::Conversion)?,
            ownership_epoch:row.get::<_,String>(3)?.parse().map_err(|_|pg::Error::Conversion)?,
            kind:super::command_storage::read_kind(&row.get::<_,String>(4)?)?,
            state:super::command_storage::read_state(&row.get::<_,String>(5)?)?,inputs:row.get(6)?,
            may_have_session:row.get(7)?,
        }))?.collect::<pg::Result<Vec<_>>>()?;
    let roots=commands.iter().map(PurgeCommand::session_root).collect::<BTreeSet<_>>();
    // Older routing retries could drop their ownership link. An exact payload match
    // identifies a possible surviving copy, never permission to delete somebody else's session.
    let mut statement = tx.prepare("WITH hashes AS MATERIALIZED (
          SELECT encoded_sha256 AS digest FROM ticket_attachments WHERE ticket_id=$1
          UNION SELECT ih.digest FROM events e JOIN event_input_hashes ih ON ih.sequence=e.sequence WHERE e.aggregate_id=$1)
        SELECT c.id FROM hashes h JOIN LATERAL (
            SELECT command_id FROM command_attachments WHERE encoded_sha256=h.digest) a ON true
        JOIN commands c ON c.id=a.command_id JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$2 AND NOT(c.id=ANY($3::text[]))
          AND NOT EXISTS(SELECT 1 FROM intent_input_commands known WHERE known.command_id=c.id)
        LIMIT 1")?;
    let foreign:Option<String>=statement.query_row(
        params![ticket.to_string(),current.project_id.to_string(),selected.iter().cloned().collect::<Vec<_>>()],
        |row|row.get(0)).optional()?;
    if let Some(id)=foreign {
        return preparation_blocker(format!("Eine historische Dateikopie im Auftrag {id} ist nicht eindeutig zugeordnet."),
            format!("Die Zuordnung im Archiv prüfen und nur bei bestätigter Herkunft über PUT /v1/tasks/{ticket}/input-purge/scope ausdrücklich freigeben. Fremde Kopien nicht zuordnen oder löschen."));
    }
    let command_ids=commands.iter().map(|command|command.id.to_string()).collect::<Vec<_>>();
    let shared: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM intent_input_commands p
        WHERE p.command_id=ANY($1::text[]) AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=p.ticket_id))",
        [command_ids.clone()], |row| row.get(0))?;
    if shared {
        return preparation_blocker("Die Session hat eine weiterhin aufbewahrte Referenz eines anderen Intents.",
            "Den gemeinsam nutzenden Intent in einer unabhängigen Session weiterführen und seine alte Referenz löschen; alternativ die gemeinsam nutzenden Intents ebenfalls löschen.");
    }
    // An undeleted Intent owns its historical session references too, even when it is done.
    let session_ids = roots.iter().map(ToString::to_string).chain(selected.iter().cloned()).collect::<BTreeSet<_>>();
    let mut stmt = tx.prepare(RETAINED_SESSION_SQL)?;
    let shared: Option<String> = stmt.query_row(params![current.project_id.to_string(),
        selected.iter().cloned().collect::<Vec<_>>(),session_ids.iter().cloned().collect::<Vec<_>>()],
        |row| row.get(0)).optional()?;
    if let Some(key) = shared {
            return preparation_blocker(format!("Die Session wird noch von einem anderen Intent ({key}) verwendet."),
                "Den anderen Intent in einer unabhängigen Session weiterführen und seine alte Referenz löschen; alternativ die gemeinsam nutzenden Intents ebenfalls löschen.");
    }
    let direct_roots = roots.iter().map(ToString::to_string).collect::<Vec<_>>();
    let held_by_direct: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM directs WHERE project_id=$1 AND root_command_id=ANY($2::text[]))",
        params![current.project_id.to_string(), direct_roots],
        |r| r.get(0),
    )?;
    if held_by_direct {
        return preparation_blocker("Die Anhänge befinden sich in einem separat aufbewahrten Chat.",
            "Den Chat zunächst exportieren und seine Löschung ausdrücklich freigeben; der Intent-Löschauftrag löscht keine fremde Session.");
    }
    if commands.iter().any(|command|matches!(command.state,CommandState::Pending|CommandState::Accepted)) {
        return preparation_blocker("Ein zugehöriger Auftrag ist noch nicht sicher beendet.",
            "Den zugehörigen Runner verbinden und den angeforderten Stopp bestätigen lassen; bei fehlender Stoppmöglichkeit die Runtime über die Infrastruktur beenden.");
    }
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM runtime_terminations
        WHERE command_id=ANY($1::text[]) AND state!='stopped')",
        [command_ids.clone()], |row| row.get::<_, bool>(0))? {
        return preparation_blocker("Die Entfernung der zugehörigen Runtime ist noch nicht bestätigt.",
            "Den Runner verbinden und die Runtime-Entfernung in der Infrastruktur bestätigen lassen.");
    }
    let mut roots_with_inputs = commands.iter().filter(|command| command.inputs)
        .map(PurgeCommand::session_root).collect::<BTreeSet<_>>();
    {
        let mut statement = tx.prepare(
            "SELECT DISTINCT COALESCE(a.continuation_root,c.id)
             FROM session_prompt_queue q
             JOIN session_prompt_queue_attachments qa ON qa.sequence=q.sequence
             JOIN commands c ON c.id=q.command_id
             LEFT JOIN command_agents a ON a.command_id=c.id
             WHERE q.command_id=ANY($1::text[])",
        )?;
        for root in statement.query_map([command_ids.clone()], |row| row.get::<_, String>(0))? {
            roots_with_inputs.insert(root?.parse().map_err(|_| StoreError::Internal)?);
        }
        // Historical archive-only copies are discovered by the bounded cleanup
        // cursor. Do not scan every native text/tool field merely to prepare
        // deletion. A matching Runner job is queued before redacting that page.
    }
    Ok(Preparation::Ready { commands, roots_with_inputs })
}

fn apply_preparation(tx: &Transaction<'_>, ticket: TicketId, plan: Preparation) -> Result<()> {
    let Preparation::Ready { commands, roots_with_inputs } = plan else {
        if let Preparation::Blocked(reason, solution) = plan {
            blocker(tx, ticket, &reason, &solution)?;
        }
        return Ok(());
    };
    let roots = commands.iter().map(PurgeCommand::session_root).collect::<BTreeSet<_>>();
    tx.execute("INSERT INTO input_purge_commands(ticket_id,command_id)
        SELECT $1,id FROM unnest($2::text[]) AS ids(id) ON CONFLICT DO NOTHING",
        params![ticket.to_string(),commands.iter().map(|command|command.id.to_string()).collect::<Vec<_>>()])?;
    let mut runners = BTreeMap::<RunnerId, Vec<InputPurgeCommand>>::new();
    for command in &commands {
        if command.kind == CommandKind::RunAgent && roots_with_inputs.contains(&command.session_root()) {
            runners.entry(command.runner_id).or_default().push(InputPurgeCommand {
                id: command.id, root: command.session_root(), ownership_epoch: command.ownership_epoch,
                may_have_session: command.may_have_session,
            });
        }
    }
    for (runner_id, commands) in runners {
        let job = InputPurgeJob { request_id: RequestId::new(), ticket_id: ticket, runner_id, commands };
        tx.execute("INSERT INTO input_purge_jobs(request_id,ticket_id,runner_id) VALUES($1,$2,$3)",
            params![job.request_id.to_string(), ticket.to_string(), runner_id.to_string()])?;
        tx.execute("INSERT INTO input_purge_job_commands
            (request_id,position,command_id,root_command_id,ownership_epoch,may_have_session)
            SELECT $1,position-1,id,root,epoch::bigint,may_have_session::boolean
            FROM unnest($2::text[],$3::text[],$4::text[],$5::text[]) WITH ORDINALITY
                AS commands(id,root,epoch,may_have_session,position)",
            params![job.request_id.to_string(),
                job.commands.iter().map(|command|command.id.to_string()).collect::<Vec<_>>(),
                job.commands.iter().map(|command|command.root.to_string()).collect::<Vec<_>>(),
                job.commands.iter().map(|command|command.ownership_epoch.to_string()).collect::<Vec<_>>(),
                job.commands.iter().map(|command|command.may_have_session.to_string()).collect::<Vec<_>>()])?;
    }
    tx.execute("UPDATE input_purges SET prepared=1,checked_ms=$2,blocker=NULL,solution=NULL WHERE ticket_id=$1",
        params![ticket.to_string(), super::super::unix_ms()])?;
    for root in roots {
        let Some(last) = commands.iter().rev().find(|command| command.kind == CommandKind::RunAgent && command.session_root() == root)
            else { continue; };
        let closure = SessionClosure {
            request_id: RequestId::new(), root_command_id: root, last_command_id: last.id,
            session_id: agent_session_id(root), reason: "Intent gelöscht; Anhänge werden entfernt.".into(),
            closed_unix_ms: super::super::unix_ms(),
        };
        if super::sessions::write_closure(tx, &closure, super::sessions::ClosureConflict::Keep)? > 0 {
            event(tx, "session.closed", root.to_string(), &closure)?;
        }
    }
    Ok(())
}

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
        if ["id", "ticket_id", "command_id", "root_command_id"].iter()
            .any(|key| object.get(*key).and_then(serde_json::Value::as_str).is_some_and(|id| ids.contains(id))) {
            return redact_input_attachments(value);
        }
    }
    match value {
        serde_json::Value::Array(values) => values.iter_mut().map(|value| redact_scoped(value, ids)).sum(),
        serde_json::Value::Object(values) => values.values_mut().map(|value| redact_scoped(value, ids)).sum(),
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CleanupCursor { phase: usize, item: usize, after: u64 }

// Read-only planning can skip empty cursor slots, but yields before a second
// mutation. None of this budget is spent holding the workflow writer lock.
const CLEANUP_MAX_STEPS: usize = 32;
const CLEANUP_MAX_BYTES: usize = 512 * 1024;
const CLEANUP_TIME_BUDGET: std::time::Duration = std::time::Duration::from_millis(50);

impl CleanupCursor {
    fn advance_phase(&mut self) {
        self.phase+=1;
        self.item=0;
        self.after=0;
    }
}

const CLEANUP_TABLES: &[(&str, &str, &str)] = &[
    ("tickets", "", "id"), ("commands", "", "id"), ("questions", "data", "command_id"),
    ("events", "payload", "aggregate_id"), ("archive_messages", "data", "command_id"),
    // Keep this phase slot stable for persisted cursors. Typed excerpt messages
    // contain text, never attachment objects requiring structural redaction.
    ("excerpts", "", "command_id"), ("session_prompt_queue", "", "command_id"),
    ("deferred_manual_turns", "", "root_id"), ("task_routing", "", "ticket_id"),
    ("archive_status", "", "command_id"), ("supervisor_evaluations", "", "command_id"),
    ("question_evaluations", "", "question_id"), ("memory_evaluations", "", "source_command_id"),
    ("runtime_terminations", "", "command_id"), ("knowledge", "", "ticket_id"),
];

/// Called only after provenance, shared-session protection and Runner deletion
/// confirmations have succeeded. Remove this owner's links, then collect only
/// the blobs they referenced; never scan or delete unrelated originals.
pub(super) fn purge_ticket_inputs(tx: &Transaction<'_>,ticket: TicketId) -> Result<()> {
    let mut statement=tx.prepare("DELETE FROM ticket_attachments WHERE ticket_id=$1 RETURNING blob_digest")?;
    let digests=statement.query_map([ticket.to_string()],|r|r.get::<_,String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    super::relational::collect_input_blobs(tx,digests)
}

pub(super) fn purge_command_inputs(tx: &Transaction<'_>,command: CommandId) -> Result<()> {
    let mut statement=tx.prepare("DELETE FROM command_attachments WHERE command_id=$1 RETURNING blob_digest")?;
    let digests=statement.query_map([command.to_string()],|row|row.get::<_,String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    super::relational::collect_input_blobs(tx,digests)
}

fn finish(tx: &Connection, ticket: TicketId) -> Result<Option<work::Cleanup>> {
    use work::Action;
    let started = std::time::Instant::now();
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM input_purge_jobs WHERE ticket_id=$1 AND complete=0)",
        [ticket.to_string()], |row| row.get::<_, bool>(0))? { return Ok(None); }
    let mut ids = BTreeSet::from([ticket.to_string()]);
    let mut stmt = tx.prepare("SELECT command_id FROM input_purge_commands WHERE ticket_id=$1 ORDER BY command_id")?;
    let commands = stmt.query_map([ticket.to_string()], |row| row.get::<_, String>(0))?.collect::<pg::Result<Vec<_>>>()?;
    ids.extend(commands.iter().cloned());
    let mut stmt = tx.prepare("SELECT id FROM questions WHERE command_id=ANY($1::text[])")?;
    for id in stmt.query_map([commands.clone()], |row| row.get::<_, String>(0))? { ids.insert(id?); }
    let before=work::cursor(tx,ticket)?;
    let mut cursor=before;
    let mut action=Action::None;
    let ordered_ids = ids.iter().cloned().collect::<Vec<_>>();
    let mut bytes = 0usize;
    // Read-only planning yields after one mutation candidate. A large record's
    // decoding/redaction may exceed this read budget, never a writer lease.
    for step in 0..CLEANUP_MAX_STEPS {
        if !action.is_empty() || !cleanup_step_allowed(step, bytes, started.elapsed()) { break; }
        if let Some(&(table, column, _scope)) = CLEANUP_TABLES.get(cursor.phase) {
            if table=="tickets" {
                action=Action::TicketInputs;
                cursor.advance_phase(); continue;
            }
            if table=="commands" {
                if let Some(id)=ordered_ids.get(cursor.item) {
                    action=Action::CommandInputs(id.parse().map_err(|_|StoreError::Internal)?);
                    cursor.item+=1;
                    cursor.after=0;
                } else {cursor.advance_phase();}
                continue;
            }
            if table=="session_prompt_queue" {
                if let Some(id)=ordered_ids.get(cursor.item) {
                    if let Ok(cid) = id.parse::<CommandId>() {
                        action=Action::QueuedInputs(cid);
                    }
                    cursor.item+=1;
                    cursor.after=0;
                } else {cursor.advance_phase();}
                continue;
            }
            if table=="deferred_manual_turns" {
                if let Some(id)=ordered_ids.get(cursor.item) {
                    action=Action::DeferredInputs(id.clone());
                    cursor.item+=1;
                    cursor.after=0;
                } else {cursor.advance_phase();}
                continue;
            }
            if column.is_empty() {
                cursor.advance_phase(); continue;
            }
            let Some(id) = ordered_ids.get(cursor.item) else {
                cursor.phase += 1; cursor.item = 0; cursor.after = 0; continue;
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
                    if let Some(mut val) = super::structured_storage::event_payloads_by_sequences(tx, &[seq])?.remove(&seq) {
                        bytes = bytes.saturating_add(4096);
                        if redact_input_attachments(&mut val) > 0 {
                            action=Action::Event {sequence:seq,kind,value:val};
                        }
                    }
                } else { cursor.item += 1; cursor.after = 0; }
            } else if table == "archive_messages" {
                let row: Option<(u64, i32, bool)> = tx.query_row(
                    &super::structured_storage::archive_purge_page_query(),
                    params![id.as_str(), cursor.after], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).optional()?;
                if let Some((seq, est, has_attachment)) = row {
                    let previous_after=cursor.after;
                    cursor.after = seq;
                    bytes = bytes.saturating_add(est.max(0) as usize);
                    if has_attachment {
                    if let Some((runner,command))=work::archive_purge_job(tx,ticket,id)? {
                        cursor.after=previous_after;
                        action=Action::RunnerPurge {runner,command};
                        break;
                    }
                    if let Some(mut val) = super::structured_storage::archive_messages_by_sequences(tx, &[seq])?.remove(&seq) {
                        if redact_input_attachments(&mut val) > 0 {
                            let serialized = serde_json::to_string(&val)?;
                            let hash = format!("{:x}", Sha256::digest(serialized.as_bytes()));
                            action=Action::Archive {sequence:seq,hash,value:val,bytes:serialized.len()};
                        }
                    }
                    }
                } else { cursor.item += 1; cursor.after = 0; }
            } else {
                cursor.item += 1; cursor.after = 0;
            }
        } else if cursor.phase == CLEANUP_TABLES.len() {
            // Use indexed structural references, not substring scans of every
            // historical receipt. Keep fingerprints so replay cannot resurrect bytes.
            let row: Option<(u64, String)> = tx.query_row(
                NEXT_SCOPED_RECEIPT_SQL, params![ordered_ids.clone(), cursor.after],
                 |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
            if let Some((rowid, id)) = row {
                cursor.after = rowid;
                let mut value = super::structured_storage::load_request_value_by_str(tx, &id)?;
                bytes = bytes.saturating_add(4096);
                if redact_scoped(&mut value, &ids) > 0 {
                    action=Action::Receipt {id,value};
                }
            } else { cursor.phase += 1; cursor.item = 0; cursor.after = 0; }
        } else if let Some(command) = commands.get(cursor.item) {
            let rowid:Option<u64>=tx.query_row("SELECT rowid FROM archive_blob_chunks
                WHERE command_id=$1 ORDER BY rowid LIMIT 1", [command],|row|row.get(0)).optional()?;
            if let Some(rowid)=rowid {
                action=Action::BlobChunk(rowid);
            } else {
                action=Action::ResetBlob(command.clone());
                cursor.item += 1;
            }
        } else {
            action=Action::Complete;
            break;
        }
    }
    Ok(Some(work::Cleanup {before,after:cursor,action}))
}

fn cleanup_step_allowed(step: usize, bytes: usize, elapsed: std::time::Duration) -> bool {
    step == 0 || (step < CLEANUP_MAX_STEPS && bytes < CLEANUP_MAX_BYTES && elapsed < CLEANUP_TIME_BUDGET)
}

fn input_revision(tx:&Connection,ticket:TicketId)->Result<Option<u64>> {
    Ok(tx.query_row("SELECT w.revision FROM background_work w JOIN tickets t ON t.project_id=w.project_id
        WHERE w.kind='purges' AND t.id=$1",[ticket.to_string()],|r|r.get(0)).optional()?)
}

#[cfg(test)]
#[path = "../../tests/unit/store/input_purges/tests.rs"]
mod tests;

impl Store {
    pub(crate) fn input_purge_deadline(&self,runner:RunnerId,before:u64)->Result<Option<u64>> {
        let mut db_lease=self.0.read().map_err(|_|StoreError::Internal)?;
        let db=db_lease.read_transaction().map_err(|_|StoreError::Internal)?;
        db.query_row("SELECT min(checked_ms+CASE WHEN blocker IS NULL THEN 15000 ELSE 300000 END)
            FROM input_purge_jobs WHERE runner_id=$1 AND complete=0 AND retryable
            AND checked_ms+CASE WHEN blocker IS NULL THEN 15000 ELSE 300000 END>$2",
            params![runner.to_string(),before],|row|row.get(0)).map_err(Into::into)
    }
    pub fn confirm_input_purge_scope(&self, ticket: TicketId, body: ConfirmInputPurgeScope) -> Result<bool> {
        if body.commands.is_empty() || body.commands.len() > 100 {
            return Err(StoreError::Invalid("Confirm between one and 100 explicitly inspected command IDs"));
        }
        let result = self.mutate(body.request_id, &format!("input-purge.scope/{ticket}"), &body, |tx| {
            let project: Option<String> = tx.query_row("SELECT t.project_id FROM tickets t JOIN input_purges p ON p.ticket_id=t.id
                JOIN deleted_intents d ON d.ticket_id=t.id WHERE t.id=$1 AND p.prepared=0 AND p.complete=0",
                [ticket.to_string()], |row| row.get(0)).optional()?;
            let project = project.ok_or(StoreError::WorkConflict)?;
            for command in &body.commands {
                let same_project: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                    WHERE c.id=$1 AND s.project_id=$2)", params![command.to_string(), project], |row| row.get(0))?;
                if !same_project { return Err(StoreError::WorkConflict); }
                remember(tx, ticket, *command)?;
            }
            tx.execute("UPDATE input_purges SET checked_ms=0,blocker=NULL,solution=NULL WHERE ticket_id=$1", [ticket.to_string()])?;
            event(tx, "attachments.scope_confirmed", ticket.to_string(),
                &serde_json::json!({"ticket_id":ticket,"commands":body.commands}))?;
            Ok(true)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }

    pub fn advance_input_purges(&self) -> Result<()> {
        self.advance_input_purges_step().map(|_| ())
    }

    /// True means progress was committed. Shared DB capacity waits in the pool;
    /// changed source revisions remain retryable without applying stale plans.
    pub fn advance_input_purges_step(&self) -> Result<bool> {
        self.advance_input_purges_in(None)
    }

    pub(crate) fn advance_project_input_purges(&self,project:ProjectId)->Result<bool> {
        self.advance_input_purges_in(Some(project))
    }

    fn advance_input_purges_in(&self,project:Option<ProjectId>)->Result<bool> {
        // Historical discovery and payload transformations are read-only and
        // share the single reserved background slot, never a foreground pool.
        let planned = {
            let mut db=self.0.projection()?;
            let tx=db.read_transaction()?;
            let query=NEXT_PURGE_SQL.replacen("WHERE complete=0",&format!("WHERE {} AND complete=0",
                project.map_or_else(||"TRUE".into(),|id|format!("EXISTS(SELECT 1 FROM tickets t WHERE t.id=p.ticket_id AND t.project_id='{id}')"))),1);
            let next:Option<(String,bool)>=tx.query_row(&query,[],
                |row|Ok((row.get(0)?,row.get(1)?))).optional()?;
            let Some((id,prepared))=next else {return Ok(false);};
            let mut timing=DbTiming::new("input_purge_plan");
            timing.acquired();
            let ticket=id.parse().map_err(|_|StoreError::Internal)?;
            let revision=input_revision(&tx,ticket)?;
            let plan=if prepared {
                let Some(plan)=finish(&tx,ticket)? else {return Ok(false);};
                PurgePlan::Cleanup(plan)
            } else {PurgePlan::Prepare(prepare(&tx,ticket)?)};
            let mut scope=BTreeSet::from([ticket.to_string()]);
            match &plan {
                PurgePlan::Prepare(Preparation::Ready {commands,..}) => {
                    for command in commands {
                        scope.insert(command.id.to_string());
                        scope.insert(command.root.to_string());
                    }
                },
                PurgePlan::Cleanup(_) => {
                    let mut statement=tx.prepare("SELECT c.id,COALESCE(a.continuation_root,c.id)
                        FROM input_purge_commands p JOIN commands c ON c.id=p.command_id
                        LEFT JOIN command_agents a ON a.command_id=c.id WHERE p.ticket_id=$1")?;
                    for row in statement.query_map([ticket.to_string()],|r|
                        Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))? {
                        let (id,root)=row?;
                        scope.insert(id);
                        scope.insert(root);
                    }
                },
                _ => {},
            }
            let scope=scope.into_iter().collect::<Vec<_>>();
            let boundary=work::boundary(&tx,&scope)?;
            tx.commit()?;
            (ticket,prepared,revision,boundary,scope,plan)
        };
        let (ticket,prepared,revision,boundary,scope,plan)=planned;
        // Wait using reserved background capacity, not a foreground pool slot.
        let mut timing = DbTiming::new("input_purge_apply");
        let mut db = self.0.background_write()?;
        timing.acquired();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Defense in depth for the bounded mutation, not a budget for history
        // scans: those have already finished without any workflow lock.
        tx.execute_batch("SET LOCAL statement_timeout='250ms'; SET LOCAL lock_timeout='25ms'")?;
        let current:Option<(bool,bool)>=tx.query_row(
            "SELECT prepared,complete FROM input_purges WHERE ticket_id=$1",
            [ticket.to_string()],|row|Ok((row.get(0)?,row.get(1)?))).optional()?;
        // A dependency can change while preparation is reading its MVCC
        // snapshot, including another Intent's reference outside this scope.
        // Do not consume its dirty marker or apply a stale deletion plan.
        if input_revision(&tx,ticket)?!=revision {return Err(StoreError::WorkConflict);}
        if current!=Some((prepared,false)) || work::boundary(&tx,&scope)?!=boundary {
            return Ok(false);
        }
        if prepared && tx.query_row("SELECT EXISTS(SELECT 1 FROM input_purge_jobs
            WHERE ticket_id=$1 AND complete=0)", [ticket.to_string()],|row|row.get::<_,bool>(0))? {
            return Ok(false);
        }
        match plan {
            PurgePlan::Prepare(plan)=>apply_preparation(&tx,ticket,plan)?,
            PurgePlan::Cleanup(plan)=>plan.apply(&tx,ticket)?,
        }
        tx.commit()?;
        Ok(true)
    }

    pub fn input_purge_status(&self, ticket: TicketId) -> Result<InputPurgeStatus> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        let row: Option<(bool, Option<String>, Option<String>)> = db.query_row(
            "SELECT complete,blocker,solution FROM input_purges WHERE ticket_id=$1",
            [ticket.to_string()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).optional()?;
        let (complete, blocker, solution) = row.ok_or(StoreError::NotFound)?;
        let pending: Option<(Option<String>, bool)> = db.query_row("SELECT blocker,retryable FROM input_purge_jobs WHERE ticket_id=$1 AND complete=0
            ORDER BY retryable,rowid LIMIT 1", [ticket.to_string()], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
        let stopped = pending.as_ref().is_some_and(|(_, retryable)| !retryable);
        let pending = pending.and_then(|(blocker, _)| blocker);
        let cleaning: bool = db.query_row("SELECT prepared=1 AND NOT EXISTS(
            SELECT 1 FROM input_purge_jobs j WHERE j.ticket_id=p.ticket_id AND complete=0)
            FROM input_purges p WHERE ticket_id=$1", [ticket.to_string()], |row| row.get(0))?;
        Ok(InputPurgeStatus { ticket_id: ticket, complete,
            blocker: if complete { None } else if cleaning { Some("Serverseitige Anhangbereinigung läuft in begrenzten Schritten.".into()) }
                else if stopped { pending.or(blocker) }
                else { blocker.or(pending).or(Some("Runner-Löschbestätigung fehlt.".into())) },
            solution: if complete { None } else if cleaning { Some("Die Hintergrundverarbeitung setzt den gespeicherten Löschauftrag automatisch fort; kein erneutes Löschen nötig.".into()) }
                else if stopped { Some("Automatische Löschversuche sind beendet. Der konkrete Löschfehler bleibt gespeichert; mögliche Datenreste wurden nicht als gelöscht bestätigt.".into()) }
                else { solution.or(Some("Die betroffenen Runner verbinden bzw. aktualisieren; sie setzen den gespeicherten Löschauftrag automatisch fort.".into())) },
        })
    }

    pub fn pending_input_purges(&self, runner: RunnerId) -> Result<Vec<InputPurgeJob>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        // Select the job page first, then fetch its relationships in the same
        // query. No per-job lookups, no JSON, and empty jobs remain visible.
        let mut stmt = db.prepare(PENDING_RUNNER_JOBS_SQL)?;
        let now=super::super::unix_ms();
        let rows=stmt.query_map(params![runner.to_string(),now.saturating_sub(15_000),now.saturating_sub(300_000)],
            |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,
                r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,
                r.get::<_,Option<u64>>(4)?,r.get::<_,Option<bool>>(5)?)))?;
        let mut jobs: Vec<InputPurgeJob>=Vec::new();
        for row in rows {
            let (request,ticket,command,root,epoch,may_have_session)=row?;
            let request_id=request.parse().map_err(|_|StoreError::Internal)?;
            if jobs.last().is_none_or(|job|job.request_id!=request_id) {
                jobs.push(InputPurgeJob {request_id,ticket_id:ticket.parse().map_err(|_|StoreError::Internal)?,
                    runner_id:runner,commands:Vec::new()});
            }
            if let Some(command)=command {
                jobs.last_mut().ok_or(StoreError::Internal)?.commands.push(InputPurgeCommand {
                    id:command.parse().map_err(|_|StoreError::Internal)?,
                    root:root.ok_or(StoreError::Internal)?.parse().map_err(|_|StoreError::Internal)?,
                    ownership_epoch:epoch.ok_or(StoreError::Internal)?,
                    may_have_session:may_have_session.ok_or(StoreError::Internal)?,
                });
            }
        }
        Ok(jobs)
    }

    pub fn report_input_purge(&self, runner: RunnerId, request: RequestId, report: InputPurgeReport) -> Result<InputPurgeStatus> {
        if let Some(reason) = &report.blocker { line(reason, 1024)?; }
        if !report.complete && report.blocker.as_deref().is_none_or(|value| value.trim().is_empty()) {
            return Err(StoreError::Invalid("A failed purge needs a concrete blocker and recovery action"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String, bool)> = tx.query_row("SELECT ticket_id,complete FROM input_purge_jobs WHERE request_id=$1 AND runner_id=$2",
            params![request.to_string(), runner.to_string()], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
        let (id, complete) = row.ok_or(StoreError::WorkConflict)?;
        let ticket = id.parse().map_err(|_| StoreError::Internal)?;
        if !complete {
            tx.execute("UPDATE input_purge_jobs SET complete=$1,blocker=$2,checked_ms=$4,
                retryable=retryable AND $5 WHERE request_id=$3",
                params![report.complete, if report.complete { None } else { report.blocker.as_deref() }, request.to_string(), super::super::unix_ms(), report.retryable])?;
            if report.complete {
                tx.execute("UPDATE input_purges SET blocker=NULL,solution=NULL WHERE ticket_id=$1", [id])?;
            }
            else {
                blocker(&tx, ticket,
                    report.blocker.as_deref().unwrap_or("Runner-Löschbestätigung fehlt."),
                    if report.retryable {
                        "Die betroffenen Runner verbinden und die genannte Voraussetzung beheben. Der gespeicherte Löschauftrag wird automatisch erneut versucht."
                    } else {
                        "Automatische Löschversuche sind beendet. Der konkrete Löschfehler bleibt gespeichert; mögliche Datenreste wurden nicht als gelöscht bestätigt."
                    })?;
            }
        }
        tx.commit()?;
        drop(db);
        self.input_purge_status(ticket)
    }
}
