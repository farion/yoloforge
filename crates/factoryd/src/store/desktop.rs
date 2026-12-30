use super::*;
use factory_protocol::{RunnerActivity, RunnerWork};
use std::collections::BTreeMap;

const INSTANCE_COMMAND_OWNERS:&str=
    "SELECT count(*) FROM commands WHERE runner_id=$1 AND id=ANY($2::text[])";

fn validate_instance_command_owners(
    runner:RunnerId,ids:&[CommandId],
    lookup:impl FnOnce(RunnerId,Vec<String>)->Result<u64>,
)->Result<()> {
    let ids=ids.iter().map(ToString::to_string).collect::<std::collections::BTreeSet<_>>();
    if ids.is_empty() {return Ok(());}
    let expected=ids.len() as u64;
    if lookup(runner,ids.into_iter().collect())?!=expected {return Err(StoreError::WorkConflict);}
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop/support/stateless_instance_presence_validates_all_distinct_commands_in_one_owner_scoped_lookup.rs"));

// Preserve old Engineer histories in the one conversation, without copying
// messages, relabelling native roots or introducing an archive picker.
const ENGINEER_ARCHIVE_SOURCES: &str = "SELECT c.id FROM commands c
    JOIN command_agents a ON a.command_id=c.id JOIN streams s ON s.id=c.stream_id
    JOIN release_agents owner ON owner.project_id=s.project_id
    JOIN directs d ON d.id=owner.direct_id
    JOIN command_agents requested ON requested.command_id=$1
    WHERE a.role='release-agent'
        AND COALESCE(requested.continuation_root,requested.command_id)=d.root_command_id
        AND COALESCE(a.continuation_root,a.command_id)<>d.root_command_id
        AND NOT EXISTS(SELECT 1 FROM project_agent_session_deletions deletion
            WHERE deletion.root_id=COALESCE(a.continuation_root,a.command_id))
        AND NOT EXISTS(SELECT 1 FROM session_closures closed
            WHERE closed.root_command_id=COALESCE(a.continuation_root,a.command_id))
    UNION SELECT $1";

fn engineer_archive_sources(tx: &Transaction<'_>, id: CommandId) -> Result<Vec<String>> {
    Ok(tx.prepare(ENGINEER_ARCHIVE_SOURCES)?.query_map([id.to_string()],|r|r.get(0))?
        .collect::<pg::Result<_>>()?)
}

// A global MAX with command_id=ANY can choose the sequence primary key and
// walk the entire archive backwards for an empty/old conversation. Each source
// instead performs one bounded lookup on its command/session index.
const ROOT_ARCHIVE_LATEST: &str = "SELECT COALESCE(MAX(latest.sequence),0)
    FROM unnest($1::text[]) AS source(command_id)
    CROSS JOIN LATERAL (SELECT sequence FROM archive_messages
        WHERE command_id=source.command_id AND child_session_id IS NULL
        ORDER BY sequence DESC LIMIT 1) latest";
const CHILD_ARCHIVE_LATEST: &str = "SELECT COALESCE(MAX(latest.sequence),0)
    FROM unnest($1::text[]) AS source(command_id)
    CROSS JOIN LATERAL (SELECT sequence FROM archive_messages
        WHERE command_id=source.command_id AND child_session_id=$2
        ORDER BY sequence DESC LIMIT 1) latest";
const ROOT_ARCHIVE_AFTER: &str = "SELECT a.sequence,a.sample_revision,a.captured_unix_ms,a.estimated_bytes,
    NULL::bigint
    FROM unnest($1::text[]) AS source(command_id)
    CROSS JOIN LATERAL (SELECT command_id,message_id,sequence,sample_revision,captured_unix_ms,estimated_bytes
        FROM archive_messages WHERE command_id=source.command_id AND child_session_id IS NULL AND sequence>$2
        ORDER BY sequence ASC LIMIT 33) a
    ORDER BY a.sequence ASC LIMIT 33";
const ROOT_ARCHIVE_BEFORE: &str = "SELECT a.sequence,a.sample_revision,a.captured_unix_ms,a.estimated_bytes,NULL::bigint
    FROM unnest($1::text[]) AS source(command_id)
    CROSS JOIN LATERAL (SELECT sequence,sample_revision,captured_unix_ms,estimated_bytes
        FROM archive_messages WHERE command_id=source.command_id AND child_session_id IS NULL AND sequence<$2
        ORDER BY sequence DESC LIMIT 33) a
    ORDER BY a.sequence DESC LIMIT 33";

fn latest_archive_sequence(tx:&Transaction<'_>,sources:&[String],child:Option<&str>)->Result<u64> {
    Ok(if let Some(child)=child {
        tx.query_row(CHILD_ARCHIVE_LATEST,params![sources.to_vec(),child],|r|r.get(0))?
    } else {
        tx.query_row(ROOT_ARCHIVE_LATEST,[sources.to_vec()],|r|r.get(0))?
    })
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop/support/stateless_archive_cursor_uses_command_scoped_index_probes_including_empty_sessions.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop/support/stateless_engineer_history_is_project_scoped_without_copying_or_discarding_legacy_messages.rs"));

const LIVE_AGENT_SQL: &str = "c.kind='run_agent' AND c.state='accepted'
    AND (progress.phase IS NULL OR progress.phase IN ('starting','running','finalizing'))
    AND NOT EXISTS(SELECT 1 FROM controls control WHERE control.stream_id=c.stream_id AND control.state<>'released')
    AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','rejected'))
    AND NOT EXISTS(SELECT 1 FROM runtime_terminations t WHERE t.command_id=c.id)";

// Used before pagination as well as for the global totals. A pending question
// or accepted command can outlive the execution that originally owned it.
pub(super) const CURRENT_RUNNER_WORK_SQL: &str = "c.state IN ('pending','accepted') AND c.kind<>'check_open_code'
    AND c.runner_id=s.runner_id AND c.ownership_epoch=s.ownership_epoch
    AND NOT EXISTS(SELECT 1 FROM session_closures sc WHERE sc.root_command_id=COALESCE(a.continuation_root,c.id))
    AND NOT EXISTS(SELECT 1 FROM runtime_terminations rt WHERE rt.command_id=c.id)
    AND NOT EXISTS(SELECT 1 FROM controls control WHERE control.stream_id=c.stream_id AND control.state<>'released')
    AND (c.kind<>'run_agent' OR (
        NOT EXISTS(SELECT 1 FROM command_agents later JOIN commands newer ON newer.id=later.command_id
            WHERE later.continuation_root=COALESCE(a.continuation_root,c.id) AND newer.rowid>c.rowid)
        AND ((NULLIF(c.intent_key,'') IS NULL AND a.review_of IS NULL) OR EXISTS(SELECT 1 FROM tickets t
            WHERE t.project_id=s.project_id AND NOT t.draft
              AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
              AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
              AND (t.execution_command=c.id OR (t.id=a.review_of AND EXISTS(SELECT 1 FROM validations v
                  WHERE v.ticket_id=t.id AND v.source_id=t.execution_command AND v.reviewer_id=c.id
                    AND v.retired=0 AND factory_intent_lifecycle(t.status)='validating')))))))";

#[derive(Default)]
pub(crate) struct RunnerObservation {
    pub counts: BTreeMap<RunnerId, RunnerActivity>,
    pub work: BTreeMap<RunnerId, Vec<RunnerWork>>,
}

impl RunnerObservation {
    fn record(&mut self, runner: RunnerId, state: &str, phase: Option<&str>, question: bool, work: RunnerWork) {
        if count_runner_command(self.counts.entry(runner).or_default(), state, phase, question) {
            self.work.entry(runner).or_default().push(work);
        }
    }
}

fn count_runner_command(activity: &mut RunnerActivity, state: &str, phase: Option<&str>, question: bool) -> bool {
    match (state, phase) {
        ("pending", _) => activity.queued += 1,
        ("accepted", None | Some("starting" | "running" | "waiting_input")) if question => activity.waiting += 1,
        ("accepted", None | Some("starting" | "running" | "finalizing")) => {
            activity.running += 1;
            return true;
        }
        _ => {}
    }
    false
}

const EVENT_HISTORY_SQL: &str = "SELECT sequence,kind,aggregate_id,created_unix_ms,
    entity_state,command_kind,agent_phase,runner_id FROM factory_event_feed WHERE sequence<$1
    ORDER BY sequence DESC NULLS LAST LIMIT 101";

fn event_history_summary(
    header: (u64, String, String, u64),
    state: Option<String>,
    command_kind: Option<String>,
    phase: Option<String>,
    runner_id: Option<String>,
) -> FactoryEvent {
    let (sequence, kind, aggregate_id, created_unix_ms) = header;
    let mut payload = serde_json::Map::new();
    for (key, value) in [("state", state), ("kind", command_kind), ("runner_id", runner_id)] {
        if let Some(value) = value { payload.insert(key.into(), value.into()); }
    }
    if let Some(phase) = phase {
        payload.insert("agent_progress".into(), serde_json::json!({"phase": phase}));
    }
    FactoryEvent { sequence, kind, aggregate_id, created_unix_ms, payload: payload.into() }
}

fn event_history_page(mut events: Vec<FactoryEvent>) -> Result<EventHistoryPage> {
    let more = events.len() > 100;
    events.truncate(100);
    let next_before = if more { events.last().map(|e| e.sequence) } else { None };
    events.reverse();
    let page = EventHistoryPage { events, next_before };
    // Fail explicitly instead of silently truncating originals or cursor pages.
    if serde_json::to_vec(&page)?.len() > 200_000 { return Err(StoreError::Internal); }
    Ok(page)
}

pub(super) fn require_intent_attention(tx: &Transaction<'_>, ticket: &Ticket, reason: &str) -> Result<()> {
    report_intent_problem(tx, ticket, reason, None)
}

fn intent_problem_lookup_values(ticket: TicketId, command: CommandId, solution: Option<String>,
    reason: &str) -> Vec<pg::Value> {
    params![INTENT_ATTENTION_EVENT,ticket.to_string(),command.to_string(),solution,reason.as_bytes()]
}

pub(super) fn report_intent_problem(
    tx: &Transaction<'_>, ticket: &Ticket, reason: &str, solution: Option<IntentSolution>,
) -> Result<()> {
    // Queued recovery alone needs no attention, but an explicitly reported fault can.
    if !ticket.status.requires_attention() && ticket.status != TicketState::RecoveryQueued {return Ok(());}
    let Some(command_id) = ticket.execution_command.or_else(||
        (solution == Some(IntentSolution::ReassignSession)).then_some(ticket.requested_session).flatten())
    else { return Ok(()); };
    let problem = IntentProblem { ticket_id: ticket.id, command_id, reason: reason.into(), solution, mcp: None };
    let solution_str: Option<String> = match solution {
        None => None,
        Some(s) => serde_json::to_value(s).ok().and_then(|v| v.as_str().map(str::to_owned)),
    };
    let existing: bool = tx.query_row(
         "SELECT COALESCE((SELECT (solution IS NOT DISTINCT FROM $4 OR $4::text IS NULL) AND reason=$5
             FROM events WHERE kind=$1 AND aggregate_id=$2 AND command_id=$3
             ORDER BY sequence DESC NULLS LAST LIMIT 1),false)",
        intent_problem_lookup_values(ticket.id,command_id,solution_str,reason),
        |row| row.get(0),
    )?;
    if existing { return Ok(()); }
    event(tx, INTENT_ATTENTION_EVENT, ticket.id.to_string(), &problem)
}

pub(super) fn report_mcp_blocker(tx: &Transaction<'_>, owner: &Workstream, failed: &RunnerCommand) -> Result<()> {
    let Some((_, name, _)) = super::tasks::blocked_mcp(failed) else { return Ok(()); };
    for mut ticket in super::relational::related_tickets(tx,&owner.ticket_ids,
        "t.execution_command=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        params![failed.id.to_string()])? {
        let reason = format!("Optionales MCP „{name}“ wird ausgelassen; die Factory reiht den gespeicherten Auftrag automatisch erneut ein.");
        ticket.status = TicketState::RecoveryQueued;
        super::routing::note(tx, &mut ticket, &reason)?;
    }
    Ok(())
}

pub(super) fn require_execution_attention(tx: &Transaction<'_>, owner: &Workstream, command: CommandId, reason: &str) -> Result<()> {
    for ticket in super::relational::related_tickets(tx,&owner.ticket_ids,
        "t.execution_command=$1 AND factory_intent_lifecycle(t.status)='recovery_queued'
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        params![command.to_string()])? {
        require_intent_attention(tx,&ticket,reason)?;
    }
    Ok(())
}

pub(super) fn intent_problems(tx: &Transaction<'_>) -> Result<Vec<IntentProblem>> {
    intent_problems_for(tx,None)
}

pub(super) fn intent_problems_for(tx: &Transaction<'_>, ticket: Option<TicketId>) -> Result<Vec<IntentProblem>> {
    let ticket = ticket.map(|id|id.to_string());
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
    let mut problems = query.query_map(params![INTENT_ATTENTION_EVENT,ticket], super::structured_storage::problem_from_event_row)?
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
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?,row.get::<_,String>(2)?))
    })? {
        let (ticket, command,status) = row?;
        let ticket_id = ticket.parse().map_err(|_| StoreError::Internal)?;
        let command_id = command.parse().map_err(|_| StoreError::Internal)?;
        if problems.iter().any(|p| p.ticket_id == ticket_id && p.command_id == command_id) {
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

/// Preserve names/types and all nonbinary fields; raw bytes remain in the original event.
fn defer_binary(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            if map.get("mime").is_some()
                && map.get("data").is_some_and(serde_json::Value::is_string)
            {
                map.insert(
                    "data".into(),
                    serde_json::Value::String(
                        "[Anhangbytes: vollständiges Originalereignis laden]".into(),
                    ),
                );
            }
            for child in map.values_mut() {
                defer_binary(child);
            }
        }
        serde_json::Value::Array(values) => {
            for child in values {
                defer_binary(child);
            }
        }
        _ => {}
    }
}

impl Store {

    pub fn event_payload(&self, id: u64) -> Result<FactoryEvent> {
        if id == 0 || id > i64::MAX as u64 {
            return Err(StoreError::Invalid("Invalid event ID"));
        }
        let page = self.events(id - 1, 1)?;
        page.events
            .into_iter()
            .find(|e| e.sequence == id)
            .ok_or(StoreError::NotFound)
    }
    pub fn event_headers(&self, after: u64, limit: u32) -> Result<EventPage> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        Self::stream_headers(&db,after,limit).map(|(page,_,_)|page)
    }

    pub(super) fn stream_headers(db:&Transaction<'_>,after:u64,limit:u32)
        ->Result<(EventPage,BTreeMap<u64,u64>,BTreeMap<u64,ArchiveStatus>)> {
        if after > i64::MAX as u64 || !(1..=500).contains(&limit) {
            return Err(StoreError::Invalid("Invalid event cursor or limit"));
        }
        let mut stmt = db.prepare("SELECT e.sequence,e.kind,e.aggregate_id,e.created_unix_ms,
            COALESCE(e.project_id,t.project_id,s.project_id,qs.project_id,p.id,d.project_id),
            COALESCE(ca.continuation_root,c.id,qa.continuation_root,qc.id),
            t.id,CASE WHEN e.kind='archive.updated' THEN rev.record_root_value::bigint
                WHEN e.kind IN ('release.started','release.finished') THEN e.history_id END,
            a.session_id,a.captured_ms::text,a.final_scan_complete
            FROM (SELECT sequence,kind,aggregate_id,created_unix_ms,project_id,history_id FROM factory_event_feed
                WHERE sequence>$1 ORDER BY sequence LIMIT $2) e
            LEFT JOIN history_revision rev ON e.kind='archive.updated' AND rev.event_sequence=e.history_id
            LEFT JOIN archive_status a ON a.command_id=e.aggregate_id AND a.revision=rev.record_root_value
            LEFT JOIN tickets t ON t.id=e.aggregate_id
            LEFT JOIN commands c ON c.id=e.aggregate_id
            LEFT JOIN command_agents ca ON ca.command_id=c.id
            LEFT JOIN streams s ON s.id=COALESCE(c.stream_id,e.aggregate_id)
            LEFT JOIN questions q ON q.id=e.aggregate_id
            LEFT JOIN commands qc ON qc.id=q.command_id
            LEFT JOIN command_agents qa ON qa.command_id=qc.id
            LEFT JOIN streams qs ON qs.id=qc.stream_id
            LEFT JOIN projects p ON p.id=e.aggregate_id
            LEFT JOIN directs d ON d.id=e.aggregate_id
            ORDER BY e.sequence")?;
        let rows = stmt.query_map(params![after, limit], |r| {
            let reference=r.get::<_,Option<u64>>(7)?;
            let status=r.get::<_,Option<String>>(8)?.map(|session_id|Ok::<_,pg::Error>(ArchiveStatus {
                session_id,revision:reference.ok_or(pg::Error::Conversion)?,
                captured_unix_ms:r.get::<_,String>(9)?.parse().map_err(|_|pg::Error::Conversion)?,
                final_scan_complete:r.get(10)?,
            })).transpose()?;
            Ok((FactoryEvent {
                sequence: r.get(0)?,
                kind: r.get(1)?,
                aggregate_id: r.get(2)?,
                created_unix_ms: r.get(3)?,
                payload: serde_json::json!({
                    "project_id":r.get::<_,Option<String>>(4)?,
                    "root_command_id":r.get::<_,Option<String>>(5)?,
                    "ticket_id":r.get::<_,Option<String>>(6)?,
                }),
            },reference,status))
        })?;
        let mut events=Vec::new();
        let mut references=std::collections::BTreeMap::new();
        let mut statuses=BTreeMap::new();
        for row in rows {
            let (event,reference,status)=row?;
            if let Some(value)=reference {references.insert(event.sequence,value);}
            if let Some(status)=status {statuses.insert(event.sequence,status);}
            events.push(event);
        }
        let next_cursor = events.last().map_or(after, |e| e.sequence);
        Ok((EventPage {
            events,
            next_cursor,
        },references,statuses))
    }
    pub fn desktop_events(&self, after: u64) -> Result<EventPage> {
        if after > i64::MAX as u64 {
            return Err(StoreError::Invalid("Invalid event cursor"));
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        let mut events = super::structured_storage::query_events(
            &db,
            "SELECT sequence,kind,aggregate_id,created_unix_ms,history_id FROM factory_event_feed WHERE sequence>$1 ORDER BY sequence NULLS FIRST LIMIT 100",
            [after],
        )?;
        for e in &mut events {
            defer_binary(&mut e.payload);
        }
        let next_cursor = events.last().map_or(after, |e| e.sequence);
        Ok(EventPage {
            events,
            next_cursor,
        })
    }
    pub fn task_payload(&self, id: TicketId) -> Result<Ticket> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        Self::task_payload_in(&db,id)
    }
    pub(super) fn task_payload_in(db:&Transaction<'_>,id:TicketId)->Result<Ticket> {
        let mut ticket = super::relational::load_visible_ticket(db,id)?;
        if super::routing::visible_note(&ticket.routing_note).is_none() {
            ticket.routing_note.clear();
        }
        Ok(ticket)
    }
    pub fn command_payload(&self, id: CommandId) -> Result<RunnerCommand> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        super::command_storage::load(&db,id)
    }
    pub fn question_payload(&self, id: QuestionId) -> Result<Question> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        super::structured_storage::load_question(&db, id)
    }
    pub fn question_payloads(&self, ids: &[QuestionId]) -> Result<Vec<Question>> {
        if ids.is_empty() || ids.len()>25 {return Err(StoreError::Invalid("Expected 1 to 25 selected questions"));}
        let keys=ids.iter().map(ToString::to_string).collect::<std::collections::BTreeSet<_>>();
        let mut db=self.0.read().map_err(|_|StoreError::Internal)?;
        let tx=db.read_transaction()?;
        let mut questions=super::structured_storage::query_questions(&tx,&format!(
            "SELECT {} FROM questions q WHERE q.id=ANY($1::text[]) ORDER BY q.rowid DESC,q.id DESC",
            super::structured_storage::QUESTION_HEADER_COLS),
            [keys.iter().cloned().collect::<Vec<_>>()])?;
        if questions.len()!=keys.len() {return Err(StoreError::NotFound);}
        super::structured_storage::attach_question_receipt_times(&tx, &mut questions)?;
        tx.commit()?;
        Ok(questions)
    }
    pub fn command_execution_context(&self, id: CommandId) -> Result<CommandExecutionContext> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let command = super::command_storage::load(&tx, id)?;
        let stream = super::relational::streams_for_ids(&tx, &[command.stream_id])?
            .pop()
            .ok_or(StoreError::NotFound)?;
        let ticket_ids: Vec<String> = stream.ticket_ids.iter().map(ToString::to_string).collect();
        let tickets = super::relational::select_tickets_without_blobs(
            &tx,
            "SELECT t.id FROM tickets t WHERE t.id=ANY($1::text[])
               AND NOT t.draft AND t.status<>'cancelled' AND t.execution_command=$2
               AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
             ORDER BY t.rowid NULLS FIRST",
            params![ticket_ids, id.to_string()],
        )?;
        let project_has_active_commands: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
             WHERE s.project_id=$1 AND c.state IN ('pending','accepted'))",
            [stream.project_id.to_string()],
            |r| r.get(0),
        )?;
        let latest_agent: Option<String> = tx.query_row(
            "SELECT id FROM commands WHERE stream_id=$1 AND kind='run_agent' ORDER BY rowid DESC NULLS LAST LIMIT 1",
            [stream.id.to_string()],
            |r| r.get(0),
        ).optional()?;
        let is_latest_stream_agent = latest_agent.as_deref() == Some(&id.to_string());
        let factory_managed = tx.query_row("SELECT p.repository='factory:managed' OR EXISTS(
            SELECT 1 FROM project_sync s WHERE s.project_id=p.id AND s.head IS NOT NULL)
            FROM projects p WHERE p.id=$1", [stream.project_id.to_string()], |r| r.get(0))?;
        tx.commit()?;
        Ok(CommandExecutionContext {
            command,
            stream,
            tickets,
            project_has_active_commands,
            is_latest_stream_agent,
            factory_managed,
        })
    }
    pub fn hosting_candidates(&self, project: ProjectId, runner: RunnerId) -> Result<Vec<CommandId>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        let mut stmt = db.prepare(
            "SELECT c.id FROM commands c
             JOIN streams s ON s.id=c.stream_id
             JOIN active_projects p ON p.id=s.project_id
             JOIN command_results r ON r.command_id=c.id AND r.kind='review'
             WHERE p.id=$1 AND NOT p.paused
               AND c.runner_id=$2 AND s.runner_id=$2 AND s.ownership_epoch=c.ownership_epoch
               AND c.kind='review_checkpoint' AND c.state='succeeded'
               AND r.test_exit_code=0
               AND NOT EXISTS(SELECT 1 FROM hosted_reviews h WHERE h.command_id=c.id)
             ORDER BY c.rowid DESC LIMIT 50"
        )?;
        let rows = stmt.query_map(params![project.to_string(), runner.to_string()], |r| r.get::<_, String>(0))?;
        rows.map(|r| r?.parse().map_err(|_| StoreError::Internal)).collect()
    }
    pub fn resource_page(&self, resource: &str, parent: Option<String>, before: Option<String>)
        -> Result<factory_protocol::desktop_reads::ResourceListPage>
    {
        use factory_protocol::desktop_reads::{ResourceListPage, ResourceListRow, PAGE_SIZE};
        if before.as_ref().is_some_and(|id| id.parse::<ProjectId>().is_err()) {
            return Err(StoreError::Invalid("Invalid list cursor"));
        }
        // Only these static fragments can become SQL; every request value is bound.
        let (columns, table, filter) = match resource {
            "projects" => ("id,left(name,160),CASE WHEN paused THEN 'paused' ELSE 'active' END,revision::text,NULL::text",
                "projects", "NOT deleted AND $1::text IS NULL"),
            "streams" => ("id,left(goal,160),status,revision::text,project_id",
                "streams", "($1::text IS NULL OR project_id=$1)"),
            "commands" => ("id,kind,state,NULL::text,stream_id",
                "commands", "($1::text IS NULL OR stream_id=$1)"),
            "questions" => ("id,left(COALESCE(
                (SELECT factory_native_text(header) FROM question_legacy_items WHERE question_id=questions.id AND question_position=0),
                (SELECT factory_native_text(title) FROM question_native WHERE question_id=questions.id),
                (SELECT factory_native_text(question_text) FROM question_legacy_items WHERE question_id=questions.id AND question_position=0),
                ''),160),state,revision::text,command_id",
                "questions", "($1::text IS NULL OR command_id=$1)"),
            "tickets" => ("id,left(title,160),status,revision::text,project_id",
                "tickets", "($1::text IS NULL OR project_id=$1) AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=tickets.id)"),
            _ => return Err(StoreError::Invalid("Invalid list resource")),
        };
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        let sql=format!("SELECT {columns} FROM {table} WHERE {filter}
            AND ($2::text IS NULL OR id<$2)
            ORDER BY id DESC LIMIT {}", PAGE_SIZE+1);
        let mut statement=db.prepare(&sql)?;
        let mut entries=statement.query_map(params![parent,before],|r|Ok(ResourceListRow {
            id:r.get(0)?,label:r.get(1)?,state:r.get(2)?,
            revision:r.get::<_,Option<String>>(3)?.map(|s|s.parse::<u64>()
                .map_err(|_|pg::Error::Conversion)).transpose()?,
            parent_id:r.get(4)?,
        }))?.collect::<pg::Result<Vec<_>>>()?;
        let next=if entries.len()>PAGE_SIZE {
            entries.pop();entries.last().map(|row|row.id.clone())
        } else {None};
        Ok(ResourceListPage {entries,next})
    }

    /// Current window first, then cursor-based history or live catch-up. Never truncate a message.
    pub fn archive_window(
        &self,
        id: CommandId,
        after: Option<u64>,
        before: Option<u64>,
    ) -> Result<ArchiveWindow> {
        if (after.is_some() && before.is_some())
            || after.into_iter().chain(before).any(|v| v > i64::MAX as u64)
        {
            return Err(StoreError::Invalid("Invalid archive window cursor"));
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE id=$1)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound);
        }
        let status = super::archive_state_storage::status(&tx, id)?;
        let sources=engineer_archive_sources(&tx,id)?;
        let latest_sequence = latest_archive_sequence(&tx,&sources,None)?;
        let (sql, cursor) = if let Some(after) = after {
            (ROOT_ARCHIVE_AFTER, after)
        } else {
            (ROOT_ARCHIVE_BEFORE, before.unwrap_or(i64::MAX as u64))
        };
        let mut stmt = tx.prepare(sql)?;
        let rows = stmt.query_map(params![sources, cursor], |r| {
            Ok((
                r.get::<_, u64>(0)?,
                r.get::<_, u64>(1)?,
                r.get::<_, u64>(2)?,
                r.get::<_, i32>(3)?.max(0) as usize,
                r.get::<_, Option<u64>>(4)?,
            ))
        })?.collect::<pg::Result<Vec<_>>>()?;
        let mut chosen = Vec::new();
        let mut bytes = 0;
        let mut more = false;
        let mut positions = std::collections::BTreeMap::new();
        for (sequence, sample_revision, captured_unix_ms, est_len, position) in rows {
            if chosen.len() >= 32 || (!chosen.is_empty() && bytes + est_len > 8 * 1024 * 1024)
            {
                more = true;
                break;
            }
            bytes += est_len;
            if let Some(position) = position {
                positions.insert(sequence, position);
            }
            chosen.push((sequence, sample_revision, captured_unix_ms));
        }
        let seqs: Vec<u64> = chosen.iter().map(|(s, _, _)| *s).collect();
        let mut bodies = super::structured_storage::archive_messages_by_sequences(&tx, &seqs)?;
        let mut entries = Vec::with_capacity(chosen.len());
        for (sequence, sample_revision, captured_unix_ms) in chosen {
            entries.push(ArchivedMessage {
                sequence,
                sample_revision,
                captured_unix_ms,
                message: bodies.remove(&sequence).ok_or(StoreError::Internal)?,
            });
        }
        if after.is_none() {
            entries.reverse();
        }
        let next_after = after.map_or(latest_sequence, |cursor| {
            entries.last().map_or(cursor, |e| e.sequence)
        });
        let next_before = if after.is_none() && more {
            entries.first().map(|e| e.sequence)
        } else {
            None
        };
        Ok(ArchiveWindow {
            status,
            entries,
            positions,
            next_after,
            next_before,
            latest_sequence,
            more_newer: after.is_some() && more,
        })
    }
    pub fn validate_instance_commands(&self, runner: RunnerId, ids: &[CommandId]) -> Result<()> {
        validate_instance_command_owners(runner,ids,|runner,ids| {
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            Ok(db.query_row(INSTANCE_COMMAND_OWNERS,params![runner.to_string(),ids],|r|r.get(0))?)
        })
    }
    pub fn event_history(&self, before: Option<u64>) -> Result<EventHistoryPage> {
        let mut timing = DbTiming::new("event_history");
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        timing.acquired();
        // The global log renders these scalar fields only. Do not fetch prompts,
        // results or event_nodes and then discard them after deserialization.
        let mut stmt = db.prepare(EVENT_HISTORY_SQL)?;
        let events = stmt.query_map(
            [before.unwrap_or(i64::MAX as u64).min(i64::MAX as u64)],
            |r| Ok(event_history_summary(
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?),
                r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?,
            )),
        )?.collect::<pg::Result<Vec<_>>>()?;
        event_history_page(events)
    }
    pub fn notifications(&self, owner: &str, before: Option<u64>) -> Result<NotificationPage> {
        self.notifications_filtered(owner, before, false)
    }
    pub fn notifications_filtered(&self, owner: &str, before: Option<u64>, unread_only: bool) -> Result<NotificationPage> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        let ceiling = before.unwrap_or(i64::MAX as u64).min(i64::MAX as u64);
        let mut entries = super::catalog_storage::notifications_filtered(&db, owner, ceiling, unread_only)?;
        let more = entries.len() > 100;
        entries.truncate(100);
        let unread = db.query_row("SELECT COUNT(*) FROM notifications n WHERE NOT EXISTS(SELECT 1 FROM notification_reads r WHERE r.owner=$1 AND r.notification_id=n.id)", [owner], |r| r.get(0))?;
        let next_before = if more {
            entries.last().map(|n| n.id)
        } else {
            None
        };
        Ok(NotificationPage {
            entries,
            unread,
            next_before,
        })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/desktop/event_history_tests.rs"]
mod event_history_tests;

#[cfg(test)]
#[path = "../../tests/unit/store/desktop/intent_problem_tests.rs"]
mod intent_problem_tests;

#[path = "desktop/conversation.rs"]
mod conversation;
mod answer_provenance;
#[path = "desktop/activity.rs"]
mod activity;
