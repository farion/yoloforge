//! Defer attachment bytes before they cross the DB connection, not after
//! allocating and deserializing every historical input in the HTTP worker.
//! Keep array order and routing metadata. Long execution prompts are explicit
//! previews; originals stay available through the command-payload endpoint.
use super::*;

type ArchiveSummaries = std::collections::BTreeMap<ProjectId, IntentArchiveSummary>;

const INTENT_ARCHIVE_SQL: &str = "
    WITH page AS MATERIALIZED (
        SELECT t.id,t.created_ms FROM tickets t
        JOIN archived_intents a ON a.id=t.id AND a.project_id=$1
        JOIN active_projects p ON p.id=t.project_id
        WHERE t.project_id=$1
            AND ($3::bigint IS NULL OR (t.created_ms,t.id)<($3::bigint,$4::text))
            AND ($2='' OR EXISTS (
                SELECT 1 FROM unnest(ARRAY[t.title,t.intent_title,t.key,t.description,t.prompt]) f(value)
                WHERE strpos(factory_archive_lower(f.value),factory_archive_lower($2))>0))
        ORDER BY t.created_ms DESC,t.id DESC LIMIT $5
    ), input_counts AS (
        SELECT a.ticket_id,count(*) AS attachment_count FROM ticket_attachments a
        JOIN page ON page.id=a.ticket_id GROUP BY a.ticket_id
    )
    SELECT t.id,t.key,
        CASE WHEN char_length(t.title)>160 THEN left(t.title,159)||'…' ELSE t.title END AS title,
        CASE WHEN char_length(t.intent_title)>160 THEN left(t.intent_title,159)||'…'
            ELSE t.intent_title END AS intent_title,
        t.prompt IS NOT NULL AS has_prompt,
        CASE WHEN char_length(text.preview)>320 THEN left(text.preview,319)||'…'
            ELSE text.preview END AS preview,
        t.status,t.state_changed_ms,t.execution_command,t.created_ms,COALESCE(inputs.attachment_count,0) AS attachment_count
    FROM page JOIN tickets t ON t.id=page.id
    LEFT JOIN input_counts inputs ON inputs.ticket_id=t.id
    CROSS JOIN LATERAL (
        SELECT regexp_replace(CASE WHEN t.prompt ~ '[^[:space:]]' THEN t.prompt ELSE t.description END,
            '^[[:space:]]*(\\n|$)', '', 'gn') AS preview
    ) text ORDER BY t.created_ms DESC,t.id DESC";

fn archive_row(row: &pg::Row) -> pg::Result<IntentArchiveRow> {
    Ok(IntentArchiveRow {
        id: row
            .get::<_, String>("id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        key: row.get("key")?,
        title: row.get("title")?,
        intent_title: row.get("intent_title")?,
        has_prompt: row.get("has_prompt")?,
        preview: row.get("preview")?,
        status: super::relational::read_status(&row.get::<_, String>("status")?)
            .map_err(|_| pg::Error::Conversion)?,
        state_changed_unix_ms: row.get("state_changed_ms")?,
        execution_command: row
            .get::<_, Option<String>>("execution_command")?
            .map(|id| id.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        created_unix_ms: row.get("created_ms")?,
        attachment_count: row.get("attachment_count")?,
    })
}

fn archive_excerpt(s: &str) -> String {
    if s.chars().count() > 480 {
        let mut out: String = s.chars().take(479).collect();
        out.push('…');
        out
    } else {
        s.to_owned()
    }
}

fn to_archive_context_ticket(mut t: Ticket) -> Ticket {
    t.images.clear();
    t.files.clear();
    t.depends_on.clear();
    t.acceptance_criteria.clear();
    t.title = archive_excerpt(&t.title);
    t.intent_title = t.intent_title.map(|s| archive_excerpt(&s));
    t.prompt = t.prompt.map(|s| archive_excerpt(&s));
    t.description = archive_excerpt(&t.description);
    t.routing_note = archive_excerpt(&t.routing_note);
    t
}

pub(super) fn paged_intent_tickets(
    tx: &Transaction<'_>,
) -> Result<(Vec<Ticket>, Vec<Ticket>, ArchiveSummaries)> {
    let mut summaries = ArchiveSummaries::new();
    {
        let mut stmt = tx.prepare(
            "SELECT project_id, count(*), COALESCE(bit_xor(hashtextextended(id,revision)),0)
             FROM archived_intents GROUP BY project_id",
        )?;
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, usize>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })? {
            let (project, count, version) = row?;
            summaries.insert(
                project.parse().map_err(|_| StoreError::Internal)?,
                IntentArchiveSummary { count, version },
            );
        }
    }
    let mut statement = tx.prepare(
        "WITH archived AS MATERIALIZED (SELECT * FROM archived_intents)
         SELECT t.id, a.id IS NOT NULL
         FROM tickets t LEFT JOIN archived a ON a.id=t.id
         WHERE (a.id IS NULL OR a.has_context)
           AND NOT EXISTS (SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
         ORDER BY t.rowid NULLS FIRST",
    )?;
    let selected = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?
                    .parse::<TicketId>()
                    .map_err(|_| pg::Error::Conversion)?,
                row.get::<_, bool>(1)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let all_ids: Vec<TicketId> = selected.iter().map(|(id, _)| *id).collect();
    let loaded = super::relational::tickets_without_blobs(tx, &all_ids)?;
    let mut tickets = Vec::new();
    let mut context = Vec::new();
    for ((_, is_archived), ticket) in selected.into_iter().zip(loaded) {
        if is_archived {
            context.push(to_archive_context_ticket(ticket));
        } else {
            tickets.push(ticket);
        }
    }
    Ok((tickets, context, summaries))
}

impl Store {
    pub fn intent_archive(
        &self,
        project: ProjectId,
        query: IntentArchiveQuery,
    ) -> Result<IntentArchivePage> {
        let before = match (query.before_time, query.before_id) {
            (None, None) => None,
            (Some(time), Some(id)) if time <= i64::MAX as u64 => Some((time, id.to_string())),
            _ => return Err(StoreError::Invalid("Invalid intent archive cursor")),
        };
        if query.q.chars().count() > 1024 || query.q.contains('\0') {
            return Err(StoreError::Invalid("Invalid intent archive search"));
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let rows = {
            let mut statement = tx.prepare(INTENT_ARCHIVE_SQL)?;
            let rows = statement.query_map(
                params![
                    project.to_string(),
                    query.q,
                    before.as_ref().map(|(time, _)| *time),
                    before.as_ref().map(|(_, id)| id),
                    INTENT_ARCHIVE_PAGE_SIZE + 1
                ],
                archive_row,
            )?;
            rows.collect::<pg::Result<Vec<_>>>()?
        };
        tx.commit()?;
        let mut rows = rows;
        let next_before = if rows.len() > INTENT_ARCHIVE_PAGE_SIZE {
            rows.pop();
            rows.last().map(|row| IntentArchiveCursor {
                created_unix_ms: row.created_unix_ms,
                id: row.id,
            })
        } else {
            None
        };
        Ok(IntentArchivePage { rows, next_before })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/snapshots/tests.rs"]
mod tests;
