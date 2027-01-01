use super::*;

// These cannot change project metadata, ticket status/deadline, picker
// membership, runner names or observed validation scripts. Unknown kinds force
// a full shared refresh; navigation/context facts are always read afresh.
pub(super) const SHARED_STABLE_EVENTS: &[&str] = &[
    "archive.updated",
    "archive.subagents",
    "stream.updated",
    "direct.state",
    "command.updated",
    "question.created",
    "question.updated",
    "statistics.updated",
    "direct.attention",
];
pub(super) const SHARED_VALIDATION_SQL:&str="WITH recent AS MATERIALIZED (
    SELECT kind FROM factory_event_feed WHERE sequence>$1 AND sequence<=$2 ORDER BY sequence LIMIT 257)
    SELECT count(*)>256 OR COALESCE(bool_or(kind<>ALL($3::text[])),false) FROM recent";

pub(super) enum ContextSelection {
    Session,
    Intent,
    Document,
}

impl ContextSelection {
    pub(super) fn select(
        self,
        mut rows: Vec<(u64, String)>,
    ) -> Result<(Vec<CommandId>, Option<u64>)> {
        let next_before = if !matches!(self, Self::Document) && rows.len() > PAGE_SIZE {
            rows.pop();
            rows.last().map(|(id, _)| *id)
        } else {
            None
        };
        let ids = rows
            .into_iter()
            .map(|(_, id)| id.parse().map_err(|_| StoreError::Internal));
        let selected = match self {
            Self::Session => ids.rev().collect::<Result<_>>()?,
            Self::Intent | Self::Document => ids.collect::<Result<_>>()?,
        };
        Ok((selected, next_before))
    }
}

/// Legacy Intents may only retain their delivery command as the execution pin.
/// Load its explicit source chain, never unrelated commands from the stream.
pub(super) fn extend_command_selection(
    selected: &mut Vec<CommandId>,
    additional: impl Iterator<Item = CommandId>,
) {
    let mut seen = selected.iter().copied().collect::<BTreeSet<_>>();
    selected.extend(additional.filter(|id| seen.insert(*id)));
}

pub(super) fn append_publication_sources(
    commands: &mut Vec<RunnerCommand>,
    mut load: impl FnMut(CommandId) -> Result<Option<RunnerCommand>>,
) -> Result<()> {
    let mut known = commands
        .iter()
        .map(|command| command.id)
        .collect::<BTreeSet<_>>();
    let mut index = 0;
    while index < commands.len() {
        let command = &commands[index];
        index += 1;
        let Some(spec) = command.agent_spec.as_ref() else {
            continue;
        };
        let parent = match spec.role.as_str() {
            MERGER_ROLE => direct_merge_source(command).or_else(|| {
                spec.prompt
                    .lines()
                    .next()?
                    .strip_prefix(MERGE_PARENT_PREFIX)?
                    .parse()
                    .ok()
            }),
            APPROVED_PUBLICATION_ROLE => spec.prompt.parse().ok(),
            _ => None,
        };
        let Some(parent) = parent.filter(|id| !known.contains(id)) else {
            continue;
        };
        let stream = command.stream_id;
        if let Some(source) = load(parent)?
            .filter(|c| c.id == parent && c.stream_id == stream && c.kind == CommandKind::RunAgent)
        {
            known.insert(parent);
            commands.push(source);
        }
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_intent_context_restores_implementer_from_delivery_ancestry.rs"));

// Reuse the existing archive membership rule; do not introduce a second
// persisted classification or a synchronization mechanism.
pub(super) const BUCKET_SQL: &str = "CASE
    WHEN EXISTS(SELECT 1 FROM archived_intents a WHERE a.id=t.id) THEN 'archive'
    WHEN t.status='draft' THEN 'draft'
    ELSE 'active' END";
// Join the canonical archive membership once. An inline bucket CASE used by
// three aggregate FILTERs can otherwise evaluate its correlated EXISTS three
// times per ticket after PostgreSQL flattens the subquery.
pub(super) const INTENT_COUNTS_SQL: &str = "SELECT
    count(*) FILTER(WHERE a.id IS NULL AND t.status<>'draft'),
    count(*) FILTER(WHERE a.id IS NULL AND t.status='draft'),
    count(*) FILTER(WHERE a.id IS NOT NULL),
    COALESCE(bit_xor(hashtextextended(t.id,t.revision)),0)
    FROM tickets t JOIN active_projects p ON p.id=t.project_id
    LEFT JOIN archived_intents a ON a.id=t.id
    WHERE t.project_id=$1
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)";
pub(super) const SEARCH_SQL: &str = "to_tsvector('simple',
    t.key||' '||t.title||' '||COALESCE(t.intent_title,'')||' '||
    COALESCE(t.prompt,'')||' '||t.description)";
pub(super) const ROW_SQL: &str = "t.id,t.project_id,t.revision,t.key,t.keep_active,
    CASE WHEN char_length(t.title)>160 THEN left(t.title,159)||'…' ELSE t.title END AS title,
    CASE WHEN char_length(t.intent_title)>160 THEN left(t.intent_title,159)||'…'
        ELSE t.intent_title END AS intent_title,
    t.prompt IS NOT NULL AS has_prompt,
    CASE WHEN char_length(text.preview)>320 THEN left(text.preview,319)||'…'
        ELSE text.preview END AS preview,
     t.status,
     t.state_changed_ms,t.draft,t.execution_command,t.requested_session,t.requested_runner,
    CASE WHEN t.status='state_unresolved' THEN
        'Altzustand nicht eindeutig. Originalverlauf und gespeicherten Arbeitsstand öffnen und prüfen; anschließend ausdrücklich Zustand klären oder abbrechen. Originalnotiz bleibt in den Details erhalten.'
        WHEN char_length(t.routing_note)>320 THEN left(t.routing_note,319)||'…'
        ELSE t.routing_note END AS routing_note,
    t.priority,t.created_ms,t.updated_ms,COALESCE(inputs.attachment_count,0) AS attachment_count";

pub(super) fn intent_row(row: &pg::Row) -> pg::Result<IntentRow> {
    let routing_note: String = row.get("routing_note")?;
    Ok(IntentRow {
        keep_active: row.get("keep_active")?,
        id: relational::parsed(row, "id")?,
        project_id: relational::parsed(row, "project_id")?,
        revision: Revision(row.get("revision")?),
        key: row.get("key")?,
        title: row.get("title")?,
        intent_title: row.get("intent_title")?,
        has_prompt: row.get("has_prompt")?,
        preview: row.get("preview")?,
        status: super::super::relational::read_status(&row.get::<_, String>("status")?)
            .map_err(|_| pg::Error::Conversion)?,
        state_changed_unix_ms: row.get("state_changed_ms")?,
        draft: row.get("draft")?,
        execution_command: relational::opt_id(row, "execution_command")?,
        requested_session: relational::opt_id(row, "requested_session")?,
        requested_runner: relational::opt_id(row, "requested_runner")?,
        routing_note: super::super::routing::visible_note(&routing_note)
            .unwrap_or_default()
            .into(),
        priority: row.get("priority")?,
        depends_on: row
            .get::<_, Vec<String>>("depends_on")?
            .into_iter()
            .map(|id| id.parse().map_err(|_| pg::Error::Conversion))
            .collect::<pg::Result<Vec<_>>>()?,
        created_unix_ms: row.get("created_ms")?,
        updated_unix_ms: row.get("updated_ms")?,
        attachment_count: row.get("attachment_count")?,
    })
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/desktop_reads/support/stateless_release_does_not_override_intent_status.rs"
));

/// `selected` is an internally constructed, scoped ID query. Attachment
/// counts are fetched set-wise for those tickets only, without loading file bytes.
pub(super) fn intent_rows(
    db: &Connection,
    selected: &str,
    values: impl pg::Params,
) -> Result<Vec<IntentRow>> {
    let mut statement = db.prepare(&intent_rows_sql(selected))?;
    Ok(statement
        .query_map(values, intent_row)?
        .collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn intent_rows_sql(selected: &str) -> String {
    format!("WITH selected AS ({selected}),
        input_counts AS (SELECT a.ticket_id,count(*) AS attachment_count FROM ticket_attachments a
            JOIN selected page ON page.id=a.ticket_id GROUP BY a.ticket_id),
        dependencies AS (
            SELECT d.ticket_id,array_agg(d.dependency_id ORDER BY d.position) AS depends_on
            FROM ticket_dependencies d JOIN selected page ON page.id=d.ticket_id
            GROUP BY d.ticket_id)
        SELECT {ROW_SQL},COALESCE(dependencies.depends_on,ARRAY[]::text[]) AS depends_on
        FROM selected page JOIN tickets t ON t.id=page.id
        LEFT JOIN input_counts inputs ON inputs.ticket_id=t.id
        LEFT JOIN dependencies ON dependencies.ticket_id=t.id
        CROSS JOIN LATERAL (
            SELECT regexp_replace(COALESCE(t.prompt,t.description), '^[[:space:]]*(\\n|$)', '', 'gn') AS preview
        ) text ORDER BY t.created_ms DESC,t.id DESC")
}

/// Board and list membership share filtering, but only the board hides states
/// without an Overview column.
pub(super) fn intent_list_membership(
    project: Option<ProjectId>,
    query: &IntentQuery,
    overview: bool,
) -> (String, Vec<pg::Value>) {
    use crate::database::ToValue;
    let mut filter = format!(
        "FROM tickets t JOIN active_projects p ON p.id=t.project_id
        WHERE {} AND {BUCKET_SQL}=$2
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        if project.is_some() {
            "t.project_id=$1"
        } else {
            "$1::text IS NULL"
        }
    );
    let mut values = vec![
        project.map(|id| id.to_string()).to_value(),
        query.bucket.as_str().to_value(),
    ];
    if query.bucket == Bucket::Draft {
        filter.push_str(" AND t.draft");
    }
    if !query.q.trim().is_empty() {
        values.push(query.q.to_value());
        filter.push_str(&format!(
            " AND ({SEARCH_SQL}) @@ websearch_to_tsquery('simple',${})",
            values.len()
        ));
    }
    if overview {
        let hidden = TicketState::ALL
            .iter()
            .filter(|state| state.visible_overview_column().is_none())
            .map(|state| state.code().to_owned())
            .collect::<Vec<_>>();
        values.push(hidden.to_value());
        filter.push_str(&format!(" AND t.status <> ALL(${}::text[])", values.len()));
    }
    (filter, values)
}

pub(super) fn intent_selection_sql(
    filter: &str,
    query: &IntentQuery,
    values: &mut Vec<pg::Value>,
    limit: usize,
    reverse: bool,
    overview: bool,
) -> String {
    let mut sql = format!("SELECT t.id {filter}");
    if overview {
        sql.push_str(" ORDER BY t.created_ms DESC,t.id DESC");
        return sql;
    }
    use crate::database::ToValue;
    if let (Some(time), Some(id)) = (query.before_time, query.before_id) {
        let first = values.len() + 1;
        values.push(time.to_value());
        values.push(id.to_string().to_value());
        let op = if reverse { ">" } else { "<" };
        sql.push_str(&format!(
            " AND (t.created_ms,t.id){op}(${first}::bigint,${})",
            first + 1
        ));
    }
    let order = if reverse { "ASC" } else { "DESC" };
    sql.push_str(&format!(
        " ORDER BY t.created_ms {order},t.id {order} LIMIT {}",
        limit + 1
    ));
    sql
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/desktop_reads/support/stateless_overview_selection.rs"
));
pub(super) const QUESTION_META_COLS: &str = "q.id,q.command_id,q.session_id,q.revision::text AS revision,
    q.state,q.answer_request,left(q.orchestration_note,161) AS orchestration_note,q.external_id,q.kind,
    (SELECT left(factory_native_text(header),161) FROM question_legacy_items WHERE question_id=q.id AND question_position=0) AS first_header,
    left(COALESCE((SELECT factory_native_text(question_text) FROM question_legacy_items WHERE question_id=q.id AND question_position=0),
        (SELECT factory_native_text(title) FROM question_native WHERE question_id=q.id),
        (SELECT factory_native_text(title) FROM question_form_fields WHERE question_id=q.id AND field_position=0)),321) AS first_question";

pub(super) fn intent_page(mut rows: Vec<IntentRow>, limit: usize, reverse: bool) -> IntentPage {
    // The outer metadata SELECT is always newest-first. With an ascending
    // inner seek, its first row is the lookahead, not the last row.
    let next = if rows.len() > limit {
        if reverse {
            rows.remove(0);
        } else {
            rows.pop();
        }
        (if reverse { rows.first() } else { rows.last() }).map(|r| IntentArchiveCursor {
            created_unix_ms: r.created_unix_ms,
            id: r.id,
        })
    } else {
        None
    };
    IntentPage { rows, next }
}

pub(super) fn validate_query(query: &IntentQuery) -> Result<()> {
    if query.q.chars().count() > 1024
        || query.q.contains('\0')
        || !matches!(
            (query.before_time, query.before_id),
            (None, None) | (Some(0..=9223372036854775807), Some(_))
        )
    {
        return Err(StoreError::Invalid("Invalid intent list query"));
    }
    Ok(())
}

pub(super) fn archive_list_only(query: &ViewQuery) -> bool {
    query.view == "tasks" && query.bucket == Bucket::Archive
}

pub(super) fn overview_parameters(
    ids: Vec<String>,
    snapshot: &DurableSnapshot,
    ticket_ids: Vec<String>,
) -> Vec<pg::Value> {
    let ids = ids
        .into_iter()
        .chain(
            snapshot
                .intent_routing_commands
                .values()
                .map(ToString::to_string),
        )
        .chain(
            snapshot
                .intent_integration_activity
                .values()
                .filter_map(|activity| activity.command)
                .map(|id| id.to_string()),
        )
        .chain(
            snapshot
                .tickets
                .iter()
                .filter_map(|t| t.requested_session)
                .map(|id| id.to_string()),
        )
        .collect::<Vec<_>>();
    params![ids, ticket_ids]
}
