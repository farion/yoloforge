//! Relational record access. These routines bind individual values; they never
//! serialize a record into a database column or assemble JSON in SQL.
//!
//! The migration and all callers must switch together. Do not deploy a mixed
//! writer set: a legacy JSON writer cannot keep relational records consistent.
use super::*;
use base64::Engine;
use sha2::{Digest, Sha256};

/// Collect only explicitly released binary inputs, after checking every
/// relational input owner. This is not a historical/global blob sweep.
pub(super) fn collect_input_blobs(tx: &Transaction<'_>, digests: Vec<String>) -> Result<()> {
    if digests.is_empty() {
        return Ok(());
    }
    tx.execute("DELETE FROM input_blobs b WHERE b.digest=ANY($1::text[])
        AND NOT EXISTS(SELECT 1 FROM ticket_attachments a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM command_attachments a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM direct_pending_attachments a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM session_prompt_queue_attachments a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM question_answer_images a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM deferred_turn_attachments a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM projects p WHERE p.logo_digest=b.digest)",[digests])?;
    Ok(())
}

const TICKET_COLUMNS: &str = "id,project_id,revision,key,draft,status,title,
    intent_title,intent_title_requested_ms,prompt,description,acceptance_criteria,
    priority,execution_command,requested_session,session_prompt_request,routing_note,
    created_ms,updated_ms,state_changed_ms,requested_runner";

fn id<T: std::str::FromStr>(raw: String) -> Result<T> {
    raw.parse().map_err(|_| StoreError::Internal)
}

fn ticket_status(status: TicketState) -> &'static str {
    status.code()
}

pub(super) fn read_status(raw: &str) -> Result<TicketState> {
    TicketState::parse(raw).ok_or(StoreError::Internal)
}

fn ticket_row(row: &pg::Row) -> pg::Result<Ticket> {
    let parse = |raw: String| raw.parse().map_err(|_| pg::Error::Conversion);
    Ok(Ticket {
        state_changed_unix_ms: row.get("state_changed_ms")?,
        id: parse(row.get("id")?)?,
        project_id: row
            .get::<_, String>("project_id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        revision: Revision(row.get("revision")?),
        key: row.get("key")?,
        draft: row.get("draft")?,
        status: read_status(&row.get::<_, String>("status")?).map_err(|_| pg::Error::Conversion)?,
        title: row.get("title")?,
        intent_title: row.get("intent_title")?,
        intent_title_requested_unix_ms: row.get("intent_title_requested_ms")?,
        prompt: row.get("prompt")?,
        description: row.get("description")?,
        acceptance_criteria: row.get("acceptance_criteria")?,
        priority: row.get("priority")?,
        execution_command: row
            .get::<_, Option<String>>("execution_command")?
            .map(|v| v.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        requested_runner: row
            .get::<_, Option<String>>("requested_runner")?
            .map(|v| v.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        requested_session: row
            .get::<_, Option<String>>("requested_session")?
            .map(|v| v.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        session_prompt_request: row
            .get::<_, Option<String>>("session_prompt_request")?
            .map(|v| v.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        routing_note: row.get("routing_note")?,
        created_unix_ms: row.get("created_ms")?,
        updated_unix_ms: row.get("updated_ms")?,
        depends_on: vec![],
        images: vec![],
        files: vec![],
    })
}

/// Full input is loaded only for a selected detail or an actual execution.
/// Lists use their own explicit columns and never join attachment contents.
pub(super) fn load_visible_ticket(db: &Connection, ticket: TicketId) -> Result<Ticket> {
    let visible: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM tickets t WHERE t.id=$1
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))",
        [ticket.to_string()],
        |row| row.get(0),
    )?;
    if !visible {
        return Err(StoreError::NotFound);
    }
    load_ticket(db, ticket)
}

pub(super) fn load_ticket(db: &Connection, ticket: TicketId) -> Result<Ticket> {
    tickets_for_ids(db, &[ticket])?
        .pop()
        .ok_or(StoreError::NotFound)
}

/// Full records for a caller-selected execution/detail set, never for a normal
/// REST list. All relationships are fetched set-wise, not one query per ticket.
pub(super) fn tickets_for_ids(db: &Connection, ids: &[TicketId]) -> Result<Vec<Ticket>> {
    let requested = ids.to_vec();
    let ids = ids
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let values = params![ids.iter().map(ToString::to_string).collect::<Vec<_>>()];
    let columns = TICKET_COLUMNS
        .split(',')
        .map(|c| format!("t.{}", c.trim()))
        .collect::<Vec<_>>()
        .join(",");
    let fence = if db.workflow {
        " FOR NO KEY UPDATE OF t"
    } else {
        ""
    };
    let mut statement = db.prepare(&format!(
        "SELECT {columns} FROM tickets t
        WHERE t.id=ANY($1::text[]) ORDER BY t.id{fence}"
    ))?;
    let mut tickets = statement
        .query_map(values.clone(), ticket_row)?
        .collect::<pg::Result<Vec<_>>>()?;
    let positions = tickets
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.to_string(), i))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut statement = db.prepare(
        "SELECT ticket_id,dependency_id FROM ticket_dependencies
        WHERE ticket_id=ANY($1::text[]) ORDER BY ticket_id,position",
    )?;
    for row in statement.query_map(values.clone(), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (ticket, dependency) = row?;
        tickets[*positions.get(&ticket).ok_or(StoreError::Internal)?]
            .depends_on
            .push(id(dependency)?);
    }
    let mut statement = db.prepare(
        "SELECT a.ticket_id,a.kind,a.name,a.mime,b.content
        FROM ticket_attachments a JOIN input_blobs b ON b.digest=a.blob_digest
        WHERE a.ticket_id=ANY($1::text[]) ORDER BY a.ticket_id,a.kind,a.position",
    )?;
    for row in statement.query_map(values, |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Vec<u8>>(4)?,
        ))
    })? {
        let (ticket, kind, name, mime, bytes) = row?;
        let value = &mut tickets[*positions.get(&ticket).ok_or(StoreError::Internal)?];
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        match kind.as_str() {
            "image" => value.images.push(PromptImage { name, mime, data }),
            "file" => value.files.push(PromptFile { name, mime, data }),
            _ => return Err(StoreError::Internal),
        }
    }
    ordered_tickets(tickets, &requested)
}

/// Ticket records with ordered attachment metadata (`name`, `mime`, `data=""`)
/// without detoasting or decoding binary `input_blobs` content.
pub(super) fn tickets_without_blobs(db: &Connection, ids: &[TicketId]) -> Result<Vec<Ticket>> {
    let requested = ids.to_vec();
    let ids = ids
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let values = params![ids.iter().map(ToString::to_string).collect::<Vec<_>>()];
    let columns = TICKET_COLUMNS
        .split(',')
        .map(|c| format!("t.{}", c.trim()))
        .collect::<Vec<_>>()
        .join(",");
    let mut statement = db.prepare(&format!(
        "SELECT {columns} FROM tickets t
        WHERE t.id=ANY($1::text[]) ORDER BY t.rowid,t.id"
    ))?;
    let mut tickets = statement
        .query_map(values.clone(), ticket_row)?
        .collect::<pg::Result<Vec<_>>>()?;
    let positions = tickets
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.to_string(), i))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut statement = db.prepare(
        "SELECT ticket_id,dependency_id FROM ticket_dependencies
        WHERE ticket_id=ANY($1::text[]) ORDER BY ticket_id,position",
    )?;
    for row in statement.query_map(values.clone(), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (ticket, dependency) = row?;
        tickets[*positions.get(&ticket).ok_or(StoreError::Internal)?]
            .depends_on
            .push(id(dependency)?);
    }
    let mut statement = db.prepare(
        "SELECT a.ticket_id,a.kind,a.name,a.mime
        FROM ticket_attachments a WHERE a.ticket_id=ANY($1::text[])
        ORDER BY a.ticket_id,a.kind,a.position",
    )?;
    for row in statement.query_map(values, |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })? {
        let (ticket, kind, name, mime) = row?;
        let value = &mut tickets[*positions.get(&ticket).ok_or(StoreError::Internal)?];
        match kind.as_str() {
            "image" => value.images.push(PromptImage {
                name,
                mime,
                data: String::new(),
            }),
            "file" => value.files.push(PromptFile {
                name,
                mime,
                data: String::new(),
            }),
            _ => return Err(StoreError::Internal),
        }
    }
    ordered_tickets(tickets, &requested)
}

pub(super) fn select_tickets_without_blobs(
    db: &Connection,
    sql: &str,
    values: impl pg::Params,
) -> Result<Vec<Ticket>> {
    let mut statement = db.prepare(sql)?;
    let ids = statement
        .query_map(values, |row| row.get::<_, String>(0))?
        .map(|raw| id(raw?))
        .collect::<Result<Vec<TicketId>>>()?;
    tickets_without_blobs(db, &ids)
}

fn ordered_tickets(tickets: Vec<Ticket>, requested: &[TicketId]) -> Result<Vec<Ticket>> {
    let tickets = tickets
        .into_iter()
        .map(|ticket| (ticket.id, ticket))
        .collect::<std::collections::BTreeMap<_, _>>();
    requested
        .iter()
        .map(|id| tickets.get(id).cloned().ok_or(StoreError::NotFound))
        .collect()
}

/// The ID query owns filtering, ordering and any required page limit. Preserve
/// its order (including duplicate associations), while batching record reads.
pub(super) fn select_tickets(
    db: &Connection,
    sql: &str,
    values: impl pg::Params,
) -> Result<Vec<Ticket>> {
    let mut statement = db.prepare(sql)?;
    let ids = statement
        .query_map(values, |row| row.get::<_, String>(0))?
        .map(|raw| id(raw?))
        .collect::<Result<Vec<TicketId>>>()?;
    tickets_for_ids(db, &ids)
}

/// Restrict an already-owned, ordered execution set with a static SQL
/// predicate. Neither file bytes nor unrelated intents participate in filtering.
pub(super) fn related_tickets(
    db: &Connection,
    ids: &[TicketId],
    predicate: &str,
    mut values: Vec<pg::Value>,
) -> Result<Vec<Ticket>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let slot = values.len() + 1;
    values.push(pg::ToValue::to_value(
        &ids.iter().map(ToString::to_string).collect::<Vec<_>>(),
    ));
    select_tickets(
        db,
        &format!(
            "SELECT t.id FROM unnest(${slot}::text[]) WITH ORDINALITY AS wanted(id,ordinal)
        JOIN tickets t ON t.id=wanted.id WHERE {predicate} ORDER BY wanted.ordinal"
        ),
        values,
    )
}

/// One transaction owns the record and all its ordered relationships.
pub(super) fn save_ticket(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    save_ticket_header(tx, ticket)?;
    replace_ticket_dependencies(tx, ticket)?;
    replace_ticket_attachments(tx, ticket)?;
    Ok(())
}

/// State/title/routing updates must never replace deferred or unloaded inputs.
pub(super) fn save_ticket_header(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    ticket.draft = ticket.status == TicketState::Draft;
    upsert_ticket_header(tx, ticket)?;
    super::directs::feedback::record(tx, ticket)
}

fn upsert_ticket_header(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    ticket.state_changed_unix_ms=tx.query_row("INSERT INTO tickets(id,project_id,revision,key,draft,status,title,
        intent_title,intent_title_requested_ms,prompt,description,acceptance_criteria,
         priority,execution_command,requested_session,session_prompt_request,routing_note,created_ms,updated_ms,requested_runner,state_changed_ms)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)
        ON CONFLICT(id) DO UPDATE SET project_id=EXCLUDED.project_id,revision=EXCLUDED.revision,
            key=EXCLUDED.key,draft=EXCLUDED.draft,status=EXCLUDED.status,title=EXCLUDED.title,
            intent_title=EXCLUDED.intent_title,intent_title_requested_ms=EXCLUDED.intent_title_requested_ms,
            prompt=EXCLUDED.prompt,description=EXCLUDED.description,
            acceptance_criteria=EXCLUDED.acceptance_criteria,priority=EXCLUDED.priority,
            execution_command=EXCLUDED.execution_command,requested_session=EXCLUDED.requested_session,
            session_prompt_request=EXCLUDED.session_prompt_request,routing_note=EXCLUDED.routing_note,
             created_ms=EXCLUDED.created_ms,updated_ms=EXCLUDED.updated_ms,requested_runner=EXCLUDED.requested_runner,
            keep_active=tickets.keep_active AND tickets.status=EXCLUDED.status,
            state_changed_ms=CASE WHEN tickets.status IS DISTINCT FROM EXCLUDED.status
                THEN EXCLUDED.updated_ms ELSE tickets.state_changed_ms END
        WHERE tickets.revision=EXCLUDED.revision-1 RETURNING state_changed_ms",
        ticket_header_values(ticket),|r|r.get(0)).optional()?.ok_or(StoreError::WorkConflict)?;
    Ok(())
}

fn ticket_header_values(ticket: &Ticket) -> Vec<pg::Value> {
    params![
        ticket.id.to_string(),
        ticket.project_id.to_string(),
        ticket.revision.0,
        ticket.key,
        ticket.draft,
        ticket_status(ticket.status),
        ticket.title,
        ticket.intent_title,
        ticket.intent_title_requested_unix_ms,
        ticket.prompt,
        ticket.description,
        ticket.acceptance_criteria,
        ticket.priority,
        ticket.execution_command.map(|v| v.to_string()),
        ticket.requested_session.map(|v| v.to_string()),
        ticket.session_prompt_request.map(|v| v.to_string()),
        ticket.routing_note,
        ticket.created_unix_ms,
        ticket.updated_unix_ms,
        ticket.requested_runner.map(|v| v.to_string()),
        ticket.state_changed_unix_ms
    ]
}

/// Keep optimistic revision fencing in the SQL write, not just in the caller's
/// earlier read. This deliberately does not touch dependency or input rows.
pub(super) fn update_ticket_header(
    tx: &Transaction<'_>,
    ticket: &mut Ticket,
    expected: Revision,
) -> Result<usize> {
    ticket.draft = ticket.status == TicketState::Draft;
    let mut values = ticket_header_values(ticket);
    values.pop(); // state time is derived atomically, never client-supplied
    values.push(pg::ToValue::to_value(&expected.0));
    let updated=tx.query_row("UPDATE tickets SET project_id=$2,revision=$3,key=$4,draft=$5,status=$6,title=$7,
        intent_title=$8,intent_title_requested_ms=$9,prompt=$10,description=$11,acceptance_criteria=$12,
        priority=$13,execution_command=$14,requested_session=$15,session_prompt_request=$16,routing_note=$17,
         created_ms=$18,updated_ms=$19,requested_runner=$20,state_changed_ms=CASE WHEN status IS DISTINCT FROM $6
            THEN $19 ELSE state_changed_ms END
         WHERE id=$1 AND revision=$21 RETURNING state_changed_ms",values,|r|r.get::<_,u64>(0)).optional()?;
    if let Some(changed) = updated {
        ticket.state_changed_unix_ms = changed;
        super::directs::feedback::record(tx, ticket)?;
        Ok(1)
    } else {
        Ok(0)
    }
}

pub(super) fn replace_ticket_dependencies(tx: &Transaction<'_>, ticket: &Ticket) -> Result<()> {
    tx.execute(
        "DELETE FROM ticket_dependencies WHERE ticket_id=$1",
        [ticket.id.to_string()],
    )?;
    for (position, dependency) in ticket.depends_on.iter().enumerate() {
        tx.execute(
            "INSERT INTO ticket_dependencies(ticket_id,position,dependency_id) VALUES($1,$2,$3)",
            params![ticket.id.to_string(), position, dependency.to_string()],
        )?;
    }
    Ok(())
}

fn replace_ticket_attachments(tx: &Transaction<'_>, ticket: &Ticket) -> Result<()> {
    tx.execute(
        "DELETE FROM ticket_attachments WHERE ticket_id=$1",
        [ticket.id.to_string()],
    )?;
    for (position, image) in ticket.images.iter().enumerate() {
        save_attachment(
            tx,
            ticket.id,
            "image",
            position,
            &image.name,
            &image.mime,
            &image.data,
        )?;
    }
    for (position, file) in ticket.files.iter().enumerate() {
        save_attachment(
            tx, ticket.id, "file", position, &file.name, &file.mime, &file.data,
        )?;
    }
    Ok(())
}

fn save_attachment(
    tx: &Transaction<'_>,
    ticket: TicketId,
    kind: &str,
    position: usize,
    name: &str,
    mime: &str,
    data: &str,
) -> Result<()> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| StoreError::Invalid("Invalid attachment encoding"))?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let encoded_sha256 = format!("{:x}", Sha256::digest(data.as_bytes()));
    tx.execute(
        "INSERT INTO input_blobs(digest,content) VALUES($1,$2) ON CONFLICT(digest) DO NOTHING",
        params![digest, bytes],
    )?;
    tx.execute(
        "INSERT INTO ticket_attachments(ticket_id,kind,position,name,mime,blob_digest,encoded_sha256)
        VALUES($1,$2,$3,$4,$5,$6,$7)",
        params![ticket.to_string(), kind, position, name, mime, digest,encoded_sha256],
    )?;
    Ok(())
}

pub(super) fn tokenizer(value: ContextTokenizer) -> &'static str {
    match value {
        ContextTokenizer::Cl100kBase => "cl100k_base",
        ContextTokenizer::O200kBase => "o200k_base",
        ContextTokenizer::P50kBase => "p50k_base",
    }
}
pub(super) fn read_tokenizer(value: &str) -> pg::Result<ContextTokenizer> {
    match value {
        "cl100k_base" => Ok(ContextTokenizer::Cl100kBase),
        "o200k_base" => Ok(ContextTokenizer::O200kBase),
        "p50k_base" => Ok(ContextTokenizer::P50kBase),
        _ => Err(pg::Error::Conversion),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/relational/tests.rs"]
mod tests;

#[path = "relational/projects.rs"]
mod projects;
#[path = "relational/streams.rs"]
mod streams;
pub(super) use projects::load_project;
pub(super) use projects::query_projects;
pub(super) use projects::save_project;
pub(super) use streams::load_stream;
pub(super) use streams::query_streams;
pub(super) use streams::read_stream_status;
pub(super) use streams::save_stream;
pub(super) use streams::stream_status;
pub(super) use streams::streams_for_ids;

/// Text projections preserve the full unsigned range of IDs, revisions and counters.
pub(super) fn parsed<T: std::str::FromStr>(
    row: &pg::Row,
    column: impl pg::ColumnIndex,
) -> pg::Result<T> {
    row.get::<_, String>(column)?
        .parse()
        .map_err(|_| pg::Error::Conversion)
}
pub(super) fn opt_id<T: std::str::FromStr>(
    row: &pg::Row,
    column: impl pg::ColumnIndex,
) -> pg::Result<Option<T>> {
    row.get::<_, Option<String>>(column)?
        .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
        .transpose()
}
pub(super) fn integer(row: &pg::Row, column: impl pg::ColumnIndex) -> pg::Result<u64> {
    parsed(row, column)
}
pub(super) fn text(row: &pg::Row, column: &str) -> pg::Result<String> {
    String::from_utf8(row.get(column)?).map_err(|_| pg::Error::Conversion)
}
