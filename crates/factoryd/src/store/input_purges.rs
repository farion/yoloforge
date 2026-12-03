use super::*;
use factory_protocol::input_purges::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn remember(tx: &Transaction<'_>, ticket: TicketId, command: CommandId) -> Result<()> {
    tx.execute("INSERT INTO intent_input_commands(ticket_id,command_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
        params![ticket.to_string(), command.to_string()])?;
    Ok(())
}

pub(super) fn requested(tx: &Connection, root: CommandId) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM input_purge_commands p JOIN commands c ON c.id=p.command_id
        JOIN input_purges i ON i.ticket_id=p.ticket_id WHERE i.prepared=1 AND
        (c.id=$1 OR COALESCE(((c.data)::jsonb #>> ARRAY['agent_spec','continuation','root_command_id']),c.id)=$1))",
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
    let routing: Option<String> = tx.query_row("SELECT data FROM task_routing WHERE ticket_id=$1",
        [ticket.id.to_string()], |row| row.get(0)).optional()?;
    if let Some(raw) = routing {
        if let Some(command) = serde_json::from_str::<serde_json::Value>(&raw)?["command"].as_str() {
            link(tx, ticket.id, command)?;
        }
    }
    let mut stmt = tx.prepare("SELECT source_id,reviewer_id,rework_id FROM validations WHERE ticket_id=$1")?;
    for row in stmt.query_map([ticket.id.to_string()], |row| Ok((
        row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, Option<String>>(2)?)))? {
        let (source, reviewer, rework) = row?;
        for id in [Some(source), Some(reviewer), rework].into_iter().flatten() { link(tx, ticket.id, &id)?; }
    }
    Ok(())
}

#[derive(serde::Deserialize)]
struct TicketLinks {
    id: TicketId,
    project_id: ProjectId,
    #[serde(default)]
    key: Option<String>,
    execution_command: Option<CommandId>,
}

fn ticket_history(tx: &Transaction<'_>, ticket: TicketId) -> Result<Vec<TicketLinks>> {
    let mut result = Vec::new();
    let raw: String = tx.query_row("SELECT archive_metadata::text FROM tickets WHERE id=$1",
        [ticket.to_string()], |row| row.get(0))?;
    result.push(serde_json::from_str(&raw)?);
    let mut stmt = tx.prepare("SELECT snapshot_metadata::text FROM events
        WHERE aggregate_id=$1 AND snapshot_metadata->>'project_id' IS NOT NULL ORDER BY sequence")?;
    for raw in stmt.query_map([ticket.to_string()], |row| row.get::<_, String>(0))? {
        if let Ok(value) = serde_json::from_str::<TicketLinks>(&raw?) {
            if value.id == ticket { result.push(value); }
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

fn prepare(tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
    let history = ticket_history(tx, ticket)?;
    let current = &history[0];
    for value in &history {
        if let Some(command) = value.execution_command { link(tx, ticket, &command.to_string())?; }
    }
    let keys = history.iter().filter_map(|value| value.key.as_deref()).filter(|key| !key.is_empty()).collect::<BTreeSet<_>>();
    // Provenance checks need metadata, not every historical 64-MiB original in RAM.
    let mut statement = tx.prepare("SELECT c.desktop_metadata::text,
        (COALESCE(jsonb_array_length(c.desktop_metadata #> ARRAY['agent_spec','files']),0)>0
         OR COALESCE(jsonb_array_length(c.desktop_metadata #> ARRAY['agent_spec','images']),0)>0)
        FROM commands c JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$1 ORDER BY c.rowid")?;
    let rows = statement.query_map([current.project_id.to_string()], |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)))?;
    let mut commands = Vec::new();
    let mut input_commands = BTreeSet::new();
    for row in rows {
        let (raw, inputs) = row?;
        let command: RunnerCommand = serde_json::from_str(&raw)?;
        if inputs { input_commands.insert(command.id); }
        commands.push(command);
    }
    let mut selected = BTreeSet::new();
    let mut stmt = tx.prepare("SELECT command_id FROM input_purge_commands WHERE ticket_id=$1
        UNION SELECT command_id FROM intent_input_commands WHERE ticket_id=$1")?;
    for id in stmt.query_map([ticket.to_string()], |row| row.get::<_, String>(0))? { selected.insert(id?); }
    for command in &commands {
        if command.intent_key.as_deref().is_some_and(|key| keys.contains(key)) { selected.insert(command.id.to_string()); }
    }
    // Include every continuation in the same native session, and supervisors holding copies.
    loop {
        let before = selected.len();
        let roots = commands.iter().filter(|command| selected.contains(&command.id.to_string()))
            .map(RunnerCommand::session_root).collect::<BTreeSet<_>>();
        for command in &commands {
            if roots.contains(&command.session_root()) { selected.insert(command.id.to_string()); }
        }
        let mut stmt = tx.prepare("SELECT command_id,target_command_id FROM supervisor_evaluations")?;
        for row in stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))? {
            let (id, target) = row?;
            if selected.contains(&target) { selected.insert(id); }
        }
        if selected.len() == before { break; }
    }
    let roots = commands.iter().filter(|command| selected.contains(&command.id.to_string()))
        .map(RunnerCommand::session_root).collect::<BTreeSet<_>>();
    // Older routing retries could drop their ownership link. An exact payload match
    // identifies a possible surviving copy, never permission to delete somebody else's session.
    let mut statement = tx.prepare("WITH hashes AS (
          SELECT jsonb_array_elements_text(input_hashes) AS digest FROM tickets WHERE id=$1
          UNION SELECT jsonb_array_elements_text(snapshot_metadata->'_input_hashes') FROM events WHERE aggregate_id=$1)
        SELECT DISTINCT c.id FROM commands c JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$2 AND c.input_hashes ?| ARRAY(SELECT digest FROM hashes)
          AND NOT EXISTS(SELECT 1 FROM intent_input_commands known WHERE known.command_id=c.id)")?;
    for raw in statement.query_map(params![ticket.to_string(), current.project_id.to_string()], |row| row.get::<_, String>(0))? {
        let id = raw?;
        if !selected.contains(&id) {
            return blocker(tx, ticket, &format!("Eine historische Dateikopie im Auftrag {id} ist nicht eindeutig zugeordnet."),
                &format!("Die Zuordnung im Archiv prüfen und nur bei bestätigter Herkunft über PUT /v1/tasks/{ticket}/input-purge/scope ausdrücklich freigeben. Fremde Kopien nicht zuordnen oder löschen."));
        }
    }
    for command in commands.iter().filter(|command| selected.contains(&command.id.to_string())) {
        let shared: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM intent_input_commands p
            WHERE p.command_id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=p.ticket_id))",
            [command.id.to_string()], |row| row.get(0))?;
        if shared {
            return blocker(tx, ticket, "Die Session hat eine weiterhin aufbewahrte Referenz eines anderen Intents.",
                "Den gemeinsam nutzenden Intent in einer unabhängigen Session weiterführen und seine alte Referenz löschen; alternativ die gemeinsam nutzenden Intents ebenfalls löschen.");
        }
    }
    // An undeleted Intent owns its historical session references too, even when it is done.
    let selected_json = serde_json::to_string(&selected)?;
    let session_ids = roots.iter().map(ToString::to_string).chain(selected.iter().cloned()).collect::<BTreeSet<_>>();
    let mut stmt = tx.prepare("WITH retained AS MATERIALIZED (
        SELECT t.id,t.archive_metadata FROM tickets t WHERE project_id=$1 AND NOT EXISTS(
            SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
        ), links AS (
          SELECT id,archive_metadata AS doc FROM retained
          UNION ALL SELECT t.id,e.snapshot_metadata FROM retained t JOIN events e ON e.aggregate_id=t.id
              WHERE e.snapshot_metadata->>'id'=t.id)
        SELECT COALESCE(t.archive_metadata->>'key',t.id) FROM links l JOIN retained t ON t.id=l.id
        WHERE ($2::jsonb ? COALESCE(l.doc->>'execution_command',''))
           OR ($3::jsonb ? COALESCE(l.doc->>'requested_session','')) LIMIT 1")?;
    let shared: Option<String> = stmt.query_row(params![current.project_id.to_string(), selected_json,
        serde_json::to_string(&session_ids)?], |row| row.get(0)).optional()?;
    if let Some(key) = shared {
            return blocker(tx, ticket, &format!("Die Session wird noch von einem anderen Intent ({key}) verwendet."),
                "Den anderen Intent in einer unabhängigen Session weiterführen und seine alte Referenz löschen; alternativ die gemeinsam nutzenden Intents ebenfalls löschen.");
    }
    let mut stmt = tx.prepare("SELECT data FROM directs WHERE project_id=$1")?;
    for raw in stmt.query_map([current.project_id.to_string()], |row| row.get::<_, String>(0))? {
        let direct: factory_protocol::directs::Direct = serde_json::from_str(&raw?)?;
        if direct.root_command_id.is_some_and(|root| roots.contains(&root)) {
            return blocker(tx, ticket, "Die Anhänge befinden sich in einer unabhängig aufbewahrten Direct-Session.",
                "Die Direct-Session zunächst exportieren und ihre Löschung ausdrücklich freigeben; der Intent-Löschauftrag löscht keine fremde Session.");
        }
    }
    for command in commands.iter().filter(|command| selected.contains(&command.id.to_string())) {
        if matches!(command.state, CommandState::Pending | CommandState::Accepted) {
            return blocker(tx, ticket, "Ein zugehöriger Auftrag ist noch nicht sicher beendet.",
                "Den zugehörigen Runner verbinden und den angeforderten Stopp bestätigen lassen; bei fehlender Stoppmöglichkeit die Runtime über die Infrastruktur beenden.");
        }
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM runtime_terminations WHERE command_id=$1 AND state!='stopped')",
            [command.id.to_string()], |row| row.get::<_, bool>(0))? {
            return blocker(tx, ticket, "Die Entfernung der zugehörigen Runtime ist noch nicht bestätigt.",
                "Den Runner verbinden und die Runtime-Entfernung in der Infrastruktur bestätigen lassen.");
        }
    }
    let mut roots_with_inputs = commands.iter().filter(|command| selected.contains(&command.id.to_string())
        && input_commands.contains(&command.id))
        .map(RunnerCommand::session_root).collect::<BTreeSet<_>>();
    for command in commands.iter().filter(|command| selected.contains(&command.id.to_string())) {
        for table in ["session_prompt_queue", "archive_messages"] {
            let attached: bool = tx.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE command_id=$1
                AND (strpos(data,'data:')>0 OR (strpos(data,'\"data\"')>0
                  AND (strpos(data,'\"mime\"')>0 OR strpos(data,'\"mimeType\"')>0 OR strpos(data,'\"mediaType\"')>0))))"),
                [command.id.to_string()], |row| row.get(0))?;
            if attached { roots_with_inputs.insert(command.session_root()); }
        }
    }
    let mut runners = BTreeMap::<RunnerId, Vec<InputPurgeCommand>>::new();
    for command in commands.iter().filter(|command| selected.contains(&command.id.to_string())) {
        link(tx, ticket, &command.id.to_string())?;
        if command.kind == CommandKind::RunAgent && roots_with_inputs.contains(&command.session_root()) {
            runners.entry(command.runner_id).or_default().push(InputPurgeCommand {
                id: command.id, root: command.session_root(), ownership_epoch: command.ownership_epoch,
                may_have_session: tx.query_row("SELECT
                    EXISTS(SELECT 1 FROM events WHERE aggregate_id=$1 AND snapshot_metadata->>'state'='accepted')
                    OR EXISTS(SELECT 1 FROM runtime_bindings WHERE command_id=$1)
                    OR EXISTS(SELECT 1 FROM archive_status WHERE command_id=$1)",
                    [command.id.to_string()], |row| row.get(0))?,
            });
        }
    }
    for (runner_id, commands) in runners {
        let job = InputPurgeJob { request_id: RequestId::new(), ticket_id: ticket, runner_id, commands };
        tx.execute("INSERT INTO input_purge_jobs(request_id,ticket_id,runner_id,data) VALUES($1,$2,$3,$4)",
            params![job.request_id.to_string(), ticket.to_string(), runner_id.to_string(), serde_json::to_string(&job)?])?;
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
        if tx.execute("INSERT INTO session_closures(root_command_id,data) VALUES($1,$2) ON CONFLICT DO NOTHING",
            params![root.to_string(), serde_json::to_string(&closure)?])? > 0 {
            event(tx, "session.closed", root.to_string(), &closure)?;
        }
    }
    finish(tx, ticket)
}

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

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CleanupCursor { phase: usize, item: usize, after: u64 }

const CLEANUP_TABLES: &[(&str, &str, &str)] = &[
    ("tickets", "data", "id"), ("commands", "data", "id"), ("questions", "data", "command_id"),
    ("events", "payload", "aggregate_id"), ("archive_messages", "data", "command_id"),
    ("excerpts", "data", "command_id"), ("session_prompt_queue", "data", "command_id"),
    ("deferred_manual_turns", "data", "root_id"), ("task_routing", "data", "ticket_id"),
    ("archive_status", "data", "command_id"), ("supervisor_evaluations", "data", "command_id"),
    ("question_evaluations", "data", "question_id"), ("memory_evaluations", "data", "source_command_id"),
    ("runtime_terminations", "data", "command_id"), ("knowledge", "data", "ticket_id"),
];

fn finish(tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM input_purge_jobs WHERE ticket_id=$1 AND complete=0)",
        [ticket.to_string()], |row| row.get::<_, bool>(0))? { return Ok(()); }
    let mut ids = BTreeSet::from([ticket.to_string()]);
    let mut stmt = tx.prepare("SELECT command_id FROM input_purge_commands WHERE ticket_id=$1 ORDER BY command_id")?;
    let commands = stmt.query_map([ticket.to_string()], |row| row.get::<_, String>(0))?.collect::<pg::Result<Vec<_>>>()?;
    ids.extend(commands.iter().cloned());
    for command in &commands {
        let mut stmt = tx.prepare("SELECT id FROM questions WHERE command_id=$1")?;
        for id in stmt.query_map([command], |row| row.get::<_, String>(0))? { ids.insert(id?); }
    }
    let raw: Option<String> = tx.query_row("SELECT cleanup_cursor FROM input_purges WHERE ticket_id=$1",
        [ticket.to_string()], |row| row.get(0))?;
    let mut cursor: CleanupCursor = raw.map(|raw| serde_json::from_str(&raw)).transpose()?.unwrap_or_default();
    let ordered_ids = ids.iter().collect::<Vec<_>>();
    let selectors = serde_json::to_string(&ids)?;
    let mut bytes = 0usize;
    // At most 256 records/lookups and 4 MiB per transaction (one larger record
    // must still fit). Resume durably instead of holding the writer lease for
    // an entire historical session. Unrelated requests can run between batches.
    for _ in 0..256 {
        if bytes >= 4 * 1024 * 1024 { break; }
        if let Some(&(table, column, scope)) = CLEANUP_TABLES.get(cursor.phase) {
            let Some(id) = ordered_ids.get(cursor.item) else {
                cursor.phase += 1; cursor.item = 0; cursor.after = 0; continue;
            };
            let row: Option<(u64, String)> = tx.query_row(
                &format!("SELECT rowid,{column} FROM {table} WHERE {scope}=$1 AND rowid>$2 ORDER BY rowid LIMIT 1"),
                params![id.as_str(), cursor.after], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
            if let Some((rowid, raw)) = row {
                cursor.after = rowid;
                bytes = bytes.saturating_add(raw.len());
                let mut value = serde_json::from_str(&raw)?;
                if redact_input_attachments(&mut value) > 0 {
                    let serialized = serde_json::to_string(&value)?;
                    if table == "archive_messages" {
                        let hash = format!("{:x}", Sha256::digest(serialized.as_bytes()));
                        tx.execute("UPDATE archive_messages SET data=$1,fingerprint=$2 WHERE rowid=$3",
                            params![serialized, hash, rowid])?;
                    } else {
                        tx.execute(&format!("UPDATE {table} SET {column}=$1 WHERE rowid=$2"),
                            params![serialized, rowid])?;
                    }
                }
            } else { cursor.item += 1; cursor.after = 0; }
        } else if cursor.phase == CLEANUP_TABLES.len() {
            // Use indexed structural references, not substring scans of every
            // historical receipt. Keep fingerprints so replay cannot resurrect bytes.
            let row: Option<(u64, String, String)> = tx.query_row(
                "SELECT rowid,id,response FROM requests WHERE rowid>$2
                 AND scope_ids ?| ARRAY(SELECT jsonb_array_elements_text($1::jsonb))
                 ORDER BY rowid LIMIT 1", params![selectors, cursor.after],
                 |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).optional()?;
            if let Some((rowid, id, raw)) = row {
                cursor.after = rowid; bytes = bytes.saturating_add(raw.len());
                let mut value = serde_json::from_str(&raw)?;
                if redact_scoped(&mut value, &ids) > 0 {
                    tx.execute("UPDATE requests SET response=$1 WHERE id=$2",
                        params![serde_json::to_string(&value)?, id])?;
                }
            } else { cursor.phase += 1; cursor.item = 0; cursor.after = 0; }
        } else if let Some(command) = commands.get(cursor.item) {
            let removed = tx.execute("DELETE FROM archive_blob_chunks WHERE rowid IN
                (SELECT rowid FROM archive_blob_chunks WHERE command_id=$1 ORDER BY rowid LIMIT 1)", [command])?;
            if removed > 0 { bytes = bytes.saturating_add(ARCHIVE_CHUNK_LIMIT); }
            if removed == 0 {
                tx.execute("UPDATE archive_blobs SET received=0,complete=0 WHERE command_id=$1", [command])?;
                cursor.item += 1;
            }
        } else {
            tx.execute("UPDATE input_purges SET complete=1,cleanup_cursor=NULL,blocker=NULL,solution=NULL WHERE ticket_id=$1",
                [ticket.to_string()])?;
            event(tx, "attachments.purged", ticket.to_string(), &serde_json::json!({"ticket_id":ticket}))?;
            return Ok(());
        }
    }
    tx.execute("UPDATE input_purges SET cleanup_cursor=$2 WHERE ticket_id=$1",
        params![ticket.to_string(), serde_json::to_string(&cursor)?])?;
    Ok(())
}

impl Store {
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
        let mut timing = DbTiming::new("input_purge_step");
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        timing.acquired();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let next: Option<(String, bool)> = tx.query_row("SELECT ticket_id,prepared FROM input_purges p WHERE complete=0
            AND ((prepared=0 AND checked_ms<=$1) OR (prepared=1
                AND NOT EXISTS(SELECT 1 FROM input_purge_jobs j WHERE j.ticket_id=p.ticket_id AND j.complete=0)))
            ORDER BY checked_ms,rowid LIMIT 1", [super::super::unix_ms().saturating_sub(60_000)],
            |row| Ok((row.get(0)?,row.get(1)?))).optional()?;
        if let Some((id, prepared)) = next {
            let ticket = id.parse().map_err(|_| StoreError::Internal)?;
            if prepared { finish(&tx, ticket)?; } else { prepare(&tx, ticket)?; }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn input_purge_status(&self, ticket: TicketId) -> Result<InputPurgeStatus> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let row: Option<(bool, Option<String>, Option<String>)> = db.query_row(
            "SELECT complete,blocker,solution FROM input_purges WHERE ticket_id=$1",
            [ticket.to_string()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).optional()?;
        let (complete, blocker, solution) = row.ok_or(StoreError::NotFound)?;
        let pending: Option<String> = db.query_row("SELECT blocker FROM input_purge_jobs WHERE ticket_id=$1 AND complete=0
            ORDER BY rowid LIMIT 1", [ticket.to_string()], |row| row.get::<_, Option<String>>(0)).optional()?.flatten();
        let cleaning: bool = db.query_row("SELECT prepared=1 AND NOT EXISTS(
            SELECT 1 FROM input_purge_jobs j WHERE j.ticket_id=p.ticket_id AND complete=0)
            FROM input_purges p WHERE ticket_id=$1", [ticket.to_string()], |row| row.get(0))?;
        Ok(InputPurgeStatus { ticket_id: ticket, complete,
            blocker: if complete { None } else if cleaning { Some("Serverseitige Anhangbereinigung läuft in begrenzten Schritten.".into()) }
                else { blocker.or(pending).or(Some("Runner-Löschbestätigung fehlt.".into())) },
            solution: if complete { None } else if cleaning { Some("Die Hintergrundverarbeitung setzt den gespeicherten Löschauftrag automatisch fort; kein erneutes Löschen nötig.".into()) }
                else { solution.or(Some("Die betroffenen Runner verbinden bzw. aktualisieren; sie setzen den gespeicherten Löschauftrag automatisch fort.".into())) },
        })
    }

    pub fn pending_input_purges(&self, runner: RunnerId) -> Result<Vec<InputPurgeJob>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut stmt = db.prepare("SELECT data FROM input_purge_jobs WHERE runner_id=$1 AND complete=0
            AND checked_ms<=$2 ORDER BY checked_ms,rowid LIMIT 10")?;
        stmt.query_map(params![runner.to_string(), super::super::unix_ms().saturating_sub(15_000)], |row| row.get::<_, String>(0))?
            .map(|raw| Ok(serde_json::from_str(&raw?)?)).collect()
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
            tx.execute("UPDATE input_purge_jobs SET complete=$1,blocker=$2,checked_ms=$4 WHERE request_id=$3",
                params![report.complete, if report.complete { None } else { report.blocker.as_deref() }, request.to_string(), super::super::unix_ms()])?;
            if report.complete {
                tx.execute("UPDATE input_purges SET blocker=NULL,solution=NULL WHERE ticket_id=$1", [id])?;
                finish(&tx, ticket)?;
            }
            else {
                blocker(&tx, ticket,
                    report.blocker.as_deref().unwrap_or("Runner-Löschbestätigung fehlt."),
                    "Die betroffenen Runner verbinden und die genannte Voraussetzung beheben. Der gespeicherte Löschauftrag wird automatisch erneut versucht.")?;
            }
        }
        tx.commit()?;
        drop(db);
        self.input_purge_status(ticket)
    }
}
