use super::*;
use factory_protocol::{RunnerActivity, RunnerWork};
use std::collections::BTreeMap;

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
    (SELECT MIN(m.sequence) FROM archive_messages m
        WHERE m.command_id=a.command_id AND m.message_id=a.message_id AND m.child_session_id IS NULL)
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
const CHILD_ARCHIVE_BEFORE: &str = "SELECT a.sequence,a.sample_revision,a.captured_unix_ms,a.estimated_bytes,a.sequence
    FROM unnest($1::text[]) AS source(command_id)
    CROSS JOIN LATERAL (SELECT sequence,sample_revision,captured_unix_ms,estimated_bytes
        FROM archive_messages WHERE command_id=source.command_id AND child_session_id=$3 AND sequence<$2
        ORDER BY sequence DESC LIMIT 33) a
    ORDER BY a.sequence DESC LIMIT 33";

fn latest_archive_sequence(tx:&Transaction<'_>,sources:&[String],child:Option<&str>)->Result<u64> {
    Ok(if let Some(child)=child {
        tx.query_row(CHILD_ARCHIVE_LATEST,params![sources.to_vec(),child],|r|r.get(0))?
    } else {
        tx.query_row(ROOT_ARCHIVE_LATEST,[sources.to_vec()],|r|r.get(0))?
    })
}

#[test]
fn stateless_archive_cursor_uses_command_scoped_index_probes_including_empty_sessions() {
    for sql in [ROOT_ARCHIVE_LATEST,CHILD_ARCHIVE_LATEST] {
        assert!(sql.contains("FROM unnest($1::text[])"));
        assert!(sql.contains("CROSS JOIN LATERAL"));
        assert!(sql.contains("WHERE command_id=source.command_id"));
        assert!(sql.contains("ORDER BY sequence DESC LIMIT 1"));
        assert!(sql.contains("COALESCE(MAX(latest.sequence),0)"));
        assert!(!sql.contains("command_id=ANY"));
    }
    assert!(ROOT_ARCHIVE_LATEST.contains("child_session_id IS NULL"));
    assert!(CHILD_ARCHIVE_LATEST.contains("child_session_id=$2"));
    for sql in [ROOT_ARCHIVE_AFTER,ROOT_ARCHIVE_BEFORE,CHILD_ARCHIVE_BEFORE] {
        assert!(sql.contains("FROM unnest($1::text[])"));
        assert!(sql.contains("WHERE command_id=source.command_id"));
        assert!(sql.contains("CROSS JOIN LATERAL"));
        assert_eq!(sql.matches("LIMIT 33").count(),2,"bound both each source and the combined page");
        assert!(!sql.contains("command_id=ANY"));
    }
    let index=include_str!("../../postgres/160_archive_root_sequence.sql");
    assert!(index.contains("ON archive_messages(command_id,sequence) WHERE child_session_id IS NULL"));
}

#[test]
fn stateless_engineer_history_is_project_scoped_without_copying_or_discarding_legacy_messages() {
    assert!(ENGINEER_ARCHIVE_SOURCES.contains("owner.project_id=s.project_id"));
    assert!(ENGINEER_ARCHIVE_SOURCES.contains("requested.command_id=$1"));
    assert!(ENGINEER_ARCHIVE_SOURCES.contains("=d.root_command_id"));
    assert!(ENGINEER_ARCHIVE_SOURCES.contains("a.role='release-agent'"));
    assert!(ENGINEER_ARCHIVE_SOURCES.contains("project_agent_session_deletions"));
    assert!(ENGINEER_ARCHIVE_SOURCES.ends_with("UNION SELECT $1"));
    for destructive in ["INSERT","DELETE","UPDATE"] {
        assert!(!ENGINEER_ARCHIVE_SOURCES.contains(destructive));
    }
}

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
    entity_state,command_kind,agent_phase,runner_id FROM events WHERE sequence<$1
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
        params![INTENT_ATTENTION_EVENT, ticket.id.to_string(), command_id.to_string(), solution_str,reason],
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
    /// One current version per message, ordered by first appearance. Revision
    /// churn from a single streaming tool must not evict the conversation.
    pub fn conversation_window(
        &self,
        id: CommandId,
        after: Option<u64>,
        before: Option<u64>,
    ) -> Result<ArchiveWindow> {
        Ok(self.scoped_conversation_window(id, after, before, None)?.history)
    }

    pub fn subagent_window(&self, id: CommandId, child: &str, before: Option<u64>) -> Result<factory_protocol::subagents::SubagentWindow> {
        if !super::archive::valid_child_session_id(child) { return Err(StoreError::Invalid("Invalid subagent identity")); }
        self.scoped_conversation_window(id, None, before, Some(child))
    }

    fn scoped_conversation_window(&self, id: CommandId, after: Option<u64>, before: Option<u64>, child: Option<&str>) -> Result<factory_protocol::subagents::SubagentWindow> {
        use factory_protocol::subagents::SubagentWindow;
        if after.is_some() {
            return Ok(SubagentWindow { history:self.archive_window(id, after, before)?, files:vec![] });
        }
        if before.is_some_and(|v| v > i64::MAX as u64) {
            return Err(StoreError::Invalid("Invalid conversation cursor"));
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
        if let Some(child) = child {
            let complete: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_subagents WHERE command_id=$1 AND session_id=$2 AND complete)",
                params![id.to_string(),child], |r|r.get(0))?;
            if !complete { return Err(StoreError::NotFound); }
        }
        let status = if child.is_none() { super::archive_state_storage::status(&tx, id)? } else { None };
        let sources=if child.is_none() {engineer_archive_sources(&tx,id)?} else {vec![id.to_string()]};
        let latest_sequence = latest_archive_sequence(&tx,&sources,child)?;
        let mut stmt = if child.is_some() {
            tx.prepare(CHILD_ARCHIVE_BEFORE)?
        } else {
            tx.prepare("SELECT a.sequence,a.sample_revision,a.captured_unix_ms,a.estimated_bytes,m.position FROM archive_messages a
                JOIN (SELECT message_id,MIN(sequence) position,MAX(sequence) latest FROM archive_messages WHERE command_id=ANY($1::text[])
                    AND child_session_id IS NULL AND $3::text IS NULL GROUP BY message_id) m ON a.sequence=m.latest
                WHERE m.position<$2 ORDER BY m.position DESC NULLS LAST LIMIT 33")?
        };
        let rows = stmt.query_map(
            params![sources, before.unwrap_or(i64::MAX as u64),child],
            |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, u64>(1)?,
                    r.get::<_, u64>(2)?,
                    r.get::<_, i32>(3)?.max(0) as usize,
                    r.get::<_, u64>(4)?,
                ))
            },
        )?.collect::<pg::Result<Vec<_>>>()?;
        let mut chosen = Vec::new();
        let mut bytes = 0;
        let mut more = false;
        let mut oldest = None;
        let mut positions = std::collections::BTreeMap::new();
        for (sequence, sample_revision, captured_unix_ms, est_len, position) in rows {
            if chosen.len() >= 32 || (!chosen.is_empty() && bytes + est_len > 8 * 1024 * 1024)
            {
                more = true;
                break;
            }
            bytes += est_len;
            oldest = Some(position);
            positions.insert(sequence, position);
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
        entries.reverse();
        let files=if child.is_some() {
            let root:Option<String>=tx.query_row("SELECT continuation_root FROM command_agents WHERE command_id=$1",
                [id.to_string()],|r|r.get(0)).optional()?.flatten();
            let root=root.map(|s|s.parse::<CommandId>().map_err(|_|StoreError::Internal)).transpose()?.unwrap_or(id);
            super::subagent_assets::page_files(&tx,root,&seqs)?
        } else { vec![] };
        Ok(SubagentWindow { files, history:ArchiveWindow {
            status,
            entries,
            positions,
            next_after: latest_sequence,
            next_before: if more { oldest } else { None },
            latest_sequence,
            more_newer: child.is_some() && before.is_some_and(|cursor| cursor <= latest_sequence),
        }})
    }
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
        if after > i64::MAX as u64 || !(1..=500).contains(&limit) {
            return Err(StoreError::Invalid("Invalid event cursor or limit"));
        }
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut stmt = db.prepare("SELECT e.sequence,e.kind,e.aggregate_id,e.created_unix_ms,
            COALESCE(e.project_id,t.project_id,s.project_id,qs.project_id,p.id,d.project_id),
            COALESCE(ca.continuation_root,c.id,qa.continuation_root,qc.id),
            t.id
            FROM (SELECT sequence,kind,aggregate_id,created_unix_ms,project_id FROM events
                WHERE sequence>$1 ORDER BY sequence LIMIT $2) e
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
            Ok(FactoryEvent {
                sequence: r.get(0)?,
                kind: r.get(1)?,
                aggregate_id: r.get(2)?,
                created_unix_ms: r.get(3)?,
                payload: serde_json::json!({
                    "project_id":r.get::<_,Option<String>>(4)?,
                    "root_command_id":r.get::<_,Option<String>>(5)?,
                    "ticket_id":r.get::<_,Option<String>>(6)?,
                }),
            })
        })?;
        let events = rows.collect::<std::result::Result<Vec<_>, _>>()?;
        let next_cursor = events.last().map_or(after, |e| e.sequence);
        Ok(EventPage {
            events,
            next_cursor,
        })
    }
    pub fn desktop_events(&self, after: u64) -> Result<EventPage> {
        if after > i64::MAX as u64 {
            return Err(StoreError::Invalid("Invalid event cursor"));
        }
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut events = super::structured_storage::query_events(
            &db,
            "SELECT sequence,kind,aggregate_id,created_unix_ms FROM events WHERE sequence>$1 ORDER BY sequence NULLS FIRST LIMIT 100",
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
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut ticket = super::relational::load_visible_ticket(&db,id)?;
        if super::routing::visible_note(&ticket.routing_note).is_none() {
            ticket.routing_note.clear();
        }
        Ok(ticket)
    }
    pub fn command_payload(&self, id: CommandId) -> Result<RunnerCommand> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        super::command_storage::load(&db,id)
    }
    pub fn question_payload(&self, id: QuestionId) -> Result<Question> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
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
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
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
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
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
    pub(crate) fn runner_activity(&self, runner_ids: Vec<String>) -> Result<RunnerObservation> {
        if runner_ids.is_empty() { return Ok(Default::default()); }
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut stmt = db.prepare(&format!("SELECT c.runner_id,c.state,progress.phase,
            EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','rejected')
                AND NOT (q.state='pending' AND q.orchestration_note IS NOT DISTINCT FROM $1)
                AND NOT EXISTS(SELECT 1 FROM question_native n WHERE n.question_id=q.id
                    AND n.permission_action=convert_to($2,'UTF8'))) AS question,
            c.kind,a.role,p.name,COALESCE(intent.key,routing.key,c.intent_key),COALESCE(intent.title,routing.title)
            FROM commands c JOIN streams s ON s.id=c.stream_id JOIN active_projects p ON p.id=s.project_id
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_progress progress ON progress.command_id=c.id
            LEFT JOIN LATERAL (SELECT t.id,t.key,COALESCE(NULLIF(t.intent_title,''),t.title) AS title
                FROM tickets t WHERE NOT t.draft
                    AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
                    AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
                    AND (t.execution_command=c.id OR (t.id=a.review_of AND t.execution_command=a.review_source))
                ORDER BY t.id LIMIT 1) intent ON true
            LEFT JOIN LATERAL (SELECT t.id,t.key,COALESCE(NULLIF(t.intent_title,''),t.title) AS title
                FROM task_routing r JOIN tickets t ON t.id=r.ticket_id
                WHERE r.command_id=c.id AND NOT r.resolved AND r.input NOT LIKE 'title-only:%'
                    AND t.status IN ('backlog','ready') AND t.execution_command IS NULL AND NOT t.draft
                    AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
                ORDER BY t.id LIMIT 1) routing ON true
            WHERE c.runner_id=ANY($3::text[]) AND {CURRENT_RUNNER_WORK_SQL}
            ORDER BY c.rowid"))?;
        let mut activity = RunnerObservation::default();
        for row in stmt.query_map(params![QUESTION_AUTOMATION_PENDING, FACTORY_HANDOFF_ACTION, runner_ids], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, Option<String>>(2)?, row.get::<_, bool>(3)?,
                RunnerWork { kind: row.get(4)?, role: row.get(5)?, project: row.get(6)?, intent_key: row.get(7)?, title: row.get(8)? }))
        })? {
            let (runner, state, phase, question, work) = row?;
            activity.record(runner.parse().map_err(|_| StoreError::Internal)?, &state, phase.as_deref(), question, work);
        }
        Ok(activity)
    }

    pub(crate) fn tab_activity(&self, roots: &[CommandId], online: &[String]) -> Result<std::collections::BTreeMap<CommandId, bool>> {
        if roots.len() > factory_protocol::desktop_reads::PAGE_SIZE {
            return Err(StoreError::Invalid("Too many tab activity roots"));
        }
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut statement = db.prepare(&format!("SELECT requested.root, EXISTS (
            SELECT 1 FROM (
                SELECT c.id FROM commands c WHERE c.id=requested.root
                UNION ALL SELECT a.command_id FROM command_agents a WHERE a.continuation_root=requested.root
            ) candidates JOIN commands c ON c.id=candidates.id
            JOIN streams s ON s.id=c.stream_id JOIN active_projects p ON p.id=s.project_id
            LEFT JOIN command_progress progress ON progress.command_id=c.id
            WHERE c.runner_id=ANY($2::text[]) AND {LIVE_AGENT_SQL}
        ) FROM unnest($1::text[]) AS requested(root)
        WHERE NOT EXISTS(SELECT 1 FROM session_closures closed WHERE closed.root_command_id=requested.root)"))?;
        let keys = roots.iter().map(ToString::to_string).collect::<Vec<_>>();
        let mut activity = roots.iter().copied().map(|root| (root, false)).collect::<std::collections::BTreeMap<_,_>>();
        for result in statement.query_map(params![keys, online.to_vec()], |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)))? {
            let (root, working) = result?;
            activity.insert(root.parse().map_err(|_| StoreError::Internal)?, working);
        }
        Ok(activity)
    }

    pub(crate) fn tab_status(
        &self, tabs: &[factory_protocol::desktop_reads::TabStatusTarget], online: &[String],
    ) -> Result<Vec<factory_protocol::desktop_reads::TabStatus>> {
        use factory_protocol::desktop_reads::TabStatus;
        if tabs.len() > factory_protocol::desktop_reads::PAGE_SIZE {
            return Err(StoreError::Invalid("Too many tab status targets"));
        }
        let projects = tabs.iter().map(|tab| tab.project.to_string()).collect::<Vec<_>>();
        let roots = tabs.iter().map(|tab| tab.root.to_string()).collect::<Vec<_>>();
        let intents = tabs.iter().map(|tab| tab.intent.map(|id| id.to_string())).collect::<Vec<_>>();
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        // The current turn belongs to the session, not to whichever historical phase is displayed.
        // Resolve the explicit Intent even before a RunAgent command has been assigned to it.
        let mut stmt = db.prepare(&format!("SELECT intent.status,intent.awaiting_title,
            CASE
                WHEN d.state='archived' THEN 'closed'
                WHEN closed.root_command_id IS NOT NULL THEN 'closed'
                WHEN d.preparation_failed THEN 'failed'
                WHEN turn.status IS NOT NULL THEN turn.status
                ELSE 'idle'
            END,intent.state_changed_ms
            FROM unnest($1::text[],$2::text[],$3::text[]) WITH ORDINALITY AS tab(project,root,intent,position)
            LEFT JOIN directs d ON d.id=tab.root AND d.project_id=tab.project
            LEFT JOIN tickets requested_intent ON requested_intent.id=tab.intent AND requested_intent.project_id=tab.project
            LEFT JOIN command_agents assigned_agent ON assigned_agent.command_id=requested_intent.execution_command
            LEFT JOIN commands root ON root.id=COALESCE(d.root_command_id,d.current_command_id,
                assigned_agent.continuation_root,requested_intent.execution_command,
                (SELECT COALESCE(a.continuation_root,c.id) FROM commands c
                    LEFT JOIN command_agents a ON a.command_id=c.id
                    WHERE c.state IN ('pending','accepted') AND c.id IN (
                        SELECT command_id FROM task_routing WHERE ticket_id=requested_intent.id AND NOT resolved
                        UNION ALL SELECT command_id FROM task_title_runs WHERE ticket_id=requested_intent.id)
                    ORDER BY c.rowid DESC LIMIT 1),tab.root)
            LEFT JOIN streams stream ON stream.id=root.stream_id AND stream.project_id=tab.project
            LEFT JOIN command_agents agent ON agent.command_id=root.id
            LEFT JOIN session_closures closed ON closed.root_command_id=root.id AND stream.id IS NOT NULL
            LEFT JOIN LATERAL (
                SELECT CASE
                    WHEN termination.state='stopped' THEN 'stopped'
                    WHEN termination.state IS NOT NULL THEN 'stopping'
                    WHEN control.state<>'released' THEN 'paused'
                    WHEN d.id IS NOT NULL AND c.runner_id<>$5 AND c.state IN ('pending','accepted')
                        AND NOT (c.runner_id=ANY($4::text[])) THEN 'waiting_runner'
                    WHEN c.state='pending' THEN 'queued'
                    WHEN c.state='failed' OR progress.phase IN ('failed','interrupted') THEN 'failed'
                    WHEN progress.phase IS DISTINCT FROM 'finalizing' AND EXISTS (
                        SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','rejected')
                        AND NOT (q.state='pending' AND q.orchestration_note=$6)
                        AND NOT EXISTS (SELECT 1 FROM question_native n WHERE n.question_id=q.id
                            AND n.permission_action=convert_to($7,'UTF8'))) THEN 'needs_answer'
                    WHEN (c.state='succeeded' OR progress.phase='succeeded') AND d.id IS NOT NULL THEN 'idle'
                    WHEN c.state='succeeded' OR progress.phase='succeeded' THEN 'done'
                    WHEN c.runner_id<>$5 AND NOT (c.runner_id=ANY($4::text[])) THEN 'waiting_runner'
                    WHEN c.kind='prepare_workspace' THEN 'queued'
                    WHEN (c.runner_id=$5 OR c.runner_id=ANY($4::text[])) AND {LIVE_AGENT_SQL} THEN 'working'
                    WHEN progress.phase='waiting_input' THEN 'needs_answer'
                    WHEN progress.phase='unknown' THEN 'waiting_runner'
                    ELSE 'idle'
                END AS status
                FROM (
                    SELECT root.id AS id,agent.discussion UNION ALL
                    SELECT command_id,discussion FROM command_agents WHERE continuation_root=root.id
                ) candidates
                JOIN commands c ON c.id=candidates.id
                JOIN streams s ON s.id=c.stream_id AND s.project_id=tab.project
                LEFT JOIN controls control ON control.stream_id=c.stream_id
                LEFT JOIN runtime_terminations termination ON termination.command_id=c.id
                LEFT JOIN command_progress progress ON progress.command_id=c.id
                WHERE stream.id IS NOT NULL AND (CASE WHEN d.id IS NOT NULL THEN d.current_command_id=c.id
                    ELSE c.kind='run_agent' END)
                ORDER BY c.rowid DESC NULLS LAST LIMIT 1
            ) turn ON true
            LEFT JOIN LATERAL (
                SELECT t.status,t.state_changed_ms, (t.prompt IS NOT NULL AND t.intent_title IS NULL) AS awaiting_title
                FROM (
                    SELECT tab.intent AS id, 0 AS priority, NULL::numeric AS turn_time WHERE tab.intent IS NOT NULL
                    UNION ALL SELECT agent.review_of, 1, NULL WHERE tab.intent IS NULL
                    UNION ALL SELECT r.ticket_id, 2, NULL FROM task_routing r
                        JOIN tickets pending ON pending.id=r.ticket_id
                        WHERE tab.intent IS NULL AND stream.id IS NOT NULL AND r.command_id=root.id
                        AND NOT r.resolved AND r.input NOT LIKE 'title-only:%'
                        AND pending.status IN ('backlog','ready') AND pending.execution_command IS NULL
                    UNION ALL SELECT assigned.id, 3, c.created_ms FROM (
                        SELECT root.id AS id UNION ALL
                        SELECT command_id FROM command_agents WHERE continuation_root=root.id
                    ) candidates JOIN commands c ON c.id=candidates.id
                    JOIN tickets assigned ON assigned.execution_command=c.id
                    WHERE tab.intent IS NULL AND stream.id IS NOT NULL
                    UNION ALL SELECT unassigned.id, 3, root.created_ms FROM stream_tickets st
                        JOIN tickets unassigned ON unassigned.id=st.ticket_id
                        WHERE tab.intent IS NULL AND st.stream_id=stream.id AND unassigned.execution_command IS NULL
                ) candidates JOIN tickets t ON t.id=candidates.id AND t.project_id=tab.project
                WHERE NOT EXISTS (SELECT 1 FROM deleted_intents deleted WHERE deleted.ticket_id=t.id)
                ORDER BY candidates.priority,candidates.turn_time DESC NULLS LAST,t.created_ms DESC,t.id DESC LIMIT 1
            ) intent ON true
            ORDER BY tab.position"))?;
        stmt.query_map(params![projects, roots, intents, online.to_vec(), FACTORY_EXECUTOR_ID,
            QUESTION_AUTOMATION_PENDING, FACTORY_HANDOFF_ACTION], |row| {
            Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<bool>>(1)?, row.get::<_, String>(2)?, row.get::<_, Option<u64>>(3)?))
        })?.map(|row| {
            let (intent, awaiting_title, session, since) = row?;
            Ok(TabStatus {
                intent_status: intent.as_deref().map(super::relational::read_status).transpose()?,
                intent_state_changed_unix_ms: since.unwrap_or_default(),
                awaiting_title: awaiting_title.unwrap_or_default(),
                session: serde_json::from_value(serde_json::Value::String(session))?,
                direct: None,
            })
        }).collect::<Result<Vec<_>>>().and_then(|mut statuses| {
            // Read only persisted facts. Never fetch native status or transcript
            // data from a view request, and do not infer activity from archives.
            let directs=super::workflow_storage::directs_for_ids(&db,roots)?;
            let ids=directs.iter().filter_map(|d|d.current_command_id).collect::<Vec<_>>();
            let commands=super::command_storage::for_ids(&db,&ids)?;
            let keys=ids.iter().map(ToString::to_string).collect::<Vec<_>>();
            let deliveries=super::session_prompt_queue::delivery_metadata(&db,&keys)?;
            let questions=db.prepare("SELECT DISTINCT q.command_id FROM questions q
                WHERE q.command_id=ANY($1::text[]) AND q.state IN ('pending','rejected')
                AND NOT EXISTS(SELECT 1 FROM question_native n WHERE n.question_id=q.id
                    AND n.permission_action=convert_to($2,'UTF8'))")?
                .query_map(params![keys,FACTORY_HANDOFF_ACTION],|r|r.get::<_,String>(0))?
                .collect::<pg::Result<Vec<_>>>()?;
            for (tab,status) in tabs.iter().zip(&mut statuses) {
                let Some(direct)=directs.iter().find(|d|d.id==tab.root && d.project_id==tab.project) else {continue;};
                let command=commands.iter().find(|c|Some(c.id)==direct.current_command_id);
                let queued=deliveries.iter().any(|d|Some(d.command_id)==direct.current_command_id
                    && !matches!(d.actual.as_str(),"delivered"|"cancelled"));
                let state=factory_protocol::interactive::direct_state(direct,command,queued,
                    command.is_some_and(|c|questions.contains(&c.id.to_string())));
                use factory_protocol::{desktop_reads::TabSessionStatus as S,interactive::InteractiveState as I};
                if !matches!(status.session,S::Closed|S::Stopped|S::Stopping|S::Paused|S::WaitingRunner) {
                    status.session=match &state {
                        I::Idle=>S::Idle,I::NeedsInput=>S::NeedsAnswer,I::Failed|I::Retry(_)=>S::Failed,
                        I::Paused=>S::Paused,I::Preparing|I::Delivering|I::WaitingTurn=>S::Queued,
                        I::Working|I::Finalizing|I::Recovering=>S::Working,
                    };
                }
                status.direct=Some(factory_protocol::desktop_reads::DirectTabActivity {command_id:direct.current_command_id,state});
            }
            Ok(statuses)
        })
    }

    pub fn running_agent_count(&self, online: Vec<String>) -> Result<u64> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        Ok(db.query_row(&format!("SELECT count(*) FROM commands c
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_progress progress ON progress.command_id=c.id
            WHERE c.runner_id=ANY($1::text[]) AND {LIVE_AGENT_SQL}
            AND NOT EXISTS(SELECT 1 FROM session_closures closed
                WHERE closed.root_command_id=COALESCE(a.continuation_root,c.id))"),
            [online],|row|row.get(0))?)
    }
    pub fn notification_states(
        &self,
        owner: &str,
        ids: &[u64],
    ) -> Result<Vec<NotificationReadState>> {
        if ids.len() > 1000 || ids.iter().any(|id| *id > i64::MAX as u64) {
            return Err(StoreError::Invalid("Too many or invalid notification IDs"));
        }
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let id_strs: Vec<String> = ids.iter().map(ToString::to_string).collect();
        let mut stmt = db.prepare(
            "SELECT notification_id FROM notification_reads WHERE owner=$1 AND notification_id=ANY($2::bigint[])",
        )?;
        let read_set = stmt
            .query_map(params![owner, id_strs], |r| r.get::<_, u64>(0))?
            .collect::<pg::Result<std::collections::BTreeSet<_>>>()?;
        Ok(ids
            .iter()
            .map(|id| NotificationReadState {
                id: *id,
                read: read_set.contains(id),
            })
            .collect())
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
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        for id in ids {
            let owner: Option<String> = db
                .query_row(
                    "SELECT runner_id FROM commands WHERE id=$1",
                    [id.to_string()],
                    |r| r.get(0),
                )
                .optional()?;
            if owner.as_deref() != Some(&runner.to_string()) {
                return Err(StoreError::WorkConflict);
            }
        }
        Ok(())
    }
    pub fn event_history(&self, before: Option<u64>) -> Result<EventHistoryPage> {
        let mut timing = DbTiming::new("event_history");
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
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
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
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
    pub fn mark_notifications(&self, owner: &str, body: MarkNotifications) -> Result<()> {
        if body.ids.len() > 1000 {
            return Err(StoreError::Invalid("Too many notification IDs"));
        }
        self.mutate(body.request_id, &format!("notifications.read/{owner}"), &body, |tx| {
            for id in &body.ids {
                if body.read { tx.execute("INSERT INTO notification_reads(owner,notification_id) SELECT $1,id FROM notifications WHERE id=$2 ON CONFLICT DO NOTHING", params![owner, id])?; }
                else { tx.execute("DELETE FROM notification_reads WHERE owner=$1 AND notification_id=$2", params![owner, id])?; }
            }
            Ok(())
        })
    }
    pub fn mark_all_notifications(&self, owner: &str, body: MarkAllNotifications) -> Result<NotificationReadReceipt> {
        self.mutate(body.request_id, &format!("notifications.read_all/{owner}"), &body, |tx| {
            let through: u64 = tx.query_row("SELECT COALESCE(max(id),0) FROM notifications",[],|r|r.get(0))?;
            tx.execute("INSERT INTO notification_reads(owner,notification_id)
                SELECT $1,n.id FROM notifications n WHERE n.id<=$2
                ON CONFLICT DO NOTHING", params![owner,through])?;
            Ok(())
        })?;
        // The durable receipt is Unit (an existing typed relational receipt),
        // so replay cannot mark notifications created after the original click.
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let unread=db.query_row("SELECT count(*) FROM notifications n WHERE NOT EXISTS(
            SELECT 1 FROM notification_reads r WHERE r.owner=$1 AND r.notification_id=n.id)",
            [owner],|r|r.get(0))?;
        Ok(NotificationReadReceipt {unread})
    }
}

#[cfg(test)]
mod event_history_tests {
    use super::*;

    #[test]
    fn stateless_tab_activity_resolves_logical_owners_without_live_or_archive_reads() {
        let source=include_str!("desktop.rs");
        let status=source.split("pub(crate) fn tab_status(").nth(1).unwrap()
            .split("pub fn running_agent_count").next().unwrap();
        assert!(status.contains("requested_intent.execution_command"),
            "Intent activity must resolve the assignment on the server, not from a viewed phase");
        assert!(status.contains("d.id IS NOT NULL AND c.runner_id<>$5 AND c.state"),
            "A Factory-owned Engineer is not an offline external Runner");
        assert!(status.contains("interactive::direct_state"),
            "Background and view projections share one business decision");
        for forbidden in ["archive_status","archive_messages","OpenCodeClient","reqwest","conversation_window"] {
            assert!(!status.contains(forbidden),"Status reads must not load or inspect native history: {forbidden}");
        }
    }

    #[test]
    fn stateless_runner_activity_distinguishes_work_waiting_and_queue() {
        use factory_protocol::RunnerActivity;
        for (state, phase, question, expected) in [
            ("pending", None, false, RunnerActivity { queued: 1, ..Default::default() }),
            ("accepted", None, false, RunnerActivity { running: 1, ..Default::default() }),
            ("accepted", Some("running"), true, RunnerActivity { waiting: 1, ..Default::default() }),
            ("accepted", Some("waiting_input"), true, RunnerActivity { waiting: 1, ..Default::default() }),
            ("accepted", Some("waiting_input"), false, RunnerActivity::default()),
            ("accepted", Some("finalizing"), true, RunnerActivity { running: 1, ..Default::default() }),
            ("accepted", Some("succeeded"), true, RunnerActivity::default()),
            ("accepted", Some("unknown"), true, RunnerActivity::default()),
            ("succeeded", Some("running"), false, RunnerActivity::default()),
        ] {
            let mut actual = RunnerActivity::default();
            let shown_in_work_list = count_runner_command(&mut actual, state, phase, question);
            assert_eq!(actual, expected, "{state}, {phase:?}, question={question}");
            assert_eq!(shown_in_work_list, expected.running == 1);
        }
    }

    #[test]
    fn stateless_runner_work_includes_commands_without_intent_metadata() {
        let mut observation = RunnerObservation::default();
        let runner = RunnerId::new();
        for (kind, role, state, phase) in [
            ("checkpoint", None, "accepted", None),
            ("run_agent", Some("merger"), "accepted", Some("running")),
            ("target_git", None, "pending", None),
        ] {
            observation.record(runner, state, phase, false, RunnerWork {
                kind: kind.into(), role: role.map(str::to_owned), project: "Project".into(),
                intent_key: None, title: None,
            });
        }
        assert_eq!(observation.counts[&runner], RunnerActivity { running: 2, waiting: 0, queued: 1 });
        let kinds = observation.work[&runner].iter().map(|work| work.kind.as_str()).collect::<Vec<_>>();
        assert_eq!(kinds, ["checkpoint", "run_agent"]);
    }


    fn summary(sequence: u64) -> FactoryEvent {
        event_history_summary((sequence, "command.updated".into(), CommandId::new().to_string(), u64::MAX),
            Some("succeeded".into()), Some("run_agent".into()), Some("completed".into()),
            Some(RunnerId::new().to_string()))
    }

    #[test]
    fn stateless_request_latency_history_is_one_metadata_query_without_payload_hydration() {
        for forbidden in ["event_nodes", "payload", "SELECT *", "JOIN", "OFFSET"] {
            assert!(!EVENT_HISTORY_SQL.contains(forbidden));
        }
        assert!(EVENT_HISTORY_SQL.contains("sequence<$1"));
        assert!(EVENT_HISTORY_SQL.contains("ORDER BY sequence DESC NULLS LAST LIMIT 101"));
        let event = summary(1);
        assert_eq!(event.payload["state"], "succeeded");
        assert_eq!(event.payload["kind"], "run_agent");
        assert_eq!(event.payload["agent_progress"]["phase"], "completed");
        assert!(event.payload.get("runner_id").is_some());
        assert!(event.payload.get("prompt").is_none());
        assert!(event.payload.get("result").is_none());
    }

    #[test]
    fn stateless_request_latency_history_size_and_cursor_keep_complete_pages_without_gaps() {
        let first = event_history_page((22..=122).rev().map(summary).collect()).unwrap();
        assert_eq!(first.events.len(), 100);
        assert_eq!(first.events.first().unwrap().sequence, 23);
        assert_eq!(first.events.last().unwrap().sequence, 122);
        assert_eq!(first.next_before, Some(23));
        let bytes = serde_json::to_vec(&first).unwrap().len();
        println!("100 event summaries: {bytes} uncompressed JSON bytes");
        assert!(bytes < 200_000);
        let older = event_history_page((1..23).rev().map(summary).collect()).unwrap();
        assert_eq!(older.next_before, None);
        assert_eq!(older.events.last().unwrap().sequence + 1, first.events[0].sequence);
        let empty = event_history_page(Vec::new()).unwrap();
        assert!(empty.events.is_empty());
        assert!(empty.next_before.is_none());
    }

    #[test]
    fn stateless_request_latency_history_rejects_oversize_metadata_without_altering_it() {
        let mut event = summary(1);
        event.aggregate_id = "x".repeat(200_000);
        assert!(matches!(event_history_page(vec![event]), Err(StoreError::Internal)));
    }
}
