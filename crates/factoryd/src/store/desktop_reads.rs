//! Indexed, scoped reads; never build a global snapshot and filter afterwards.
use super::*;
use factory_protocol::desktop_reads::*;
use factory_protocol::project_agents::DirectAssignment;
use std::collections::BTreeSet;
// These cannot change project metadata, ticket status/deadline, picker
// membership, runner names or observed validation scripts. Unknown kinds force
// a full shared refresh; navigation/context facts are always read afresh.
const SHARED_STABLE_EVENTS: &[&str]=&[
    "archive.updated","archive.subagents","stream.updated","direct.state",
    "command.updated","question.created","question.updated","statistics.updated","direct.attention",
];
const SHARED_VALIDATION_SQL:&str="WITH recent AS MATERIALIZED (
    SELECT kind FROM factory_event_feed WHERE sequence>$1 AND sequence<=$2 ORDER BY sequence LIMIT 257)
    SELECT count(*)>256 OR COALESCE(bool_or(kind<>ALL($3::text[])),false) FROM recent";

/// Legacy Intents may only retain their delivery command as the execution pin.
/// Load its explicit source chain, never unrelated commands from the stream.
fn extend_command_selection(selected:&mut Vec<CommandId>,additional:impl Iterator<Item=CommandId>) {
    let mut seen=selected.iter().copied().collect::<BTreeSet<_>>();
    selected.extend(additional.filter(|id|seen.insert(*id)));
}

fn append_publication_sources(
    commands: &mut Vec<RunnerCommand>,
    mut load: impl FnMut(CommandId) -> Result<Option<RunnerCommand>>,
) -> Result<()> {
    let mut known=commands.iter().map(|command|command.id).collect::<BTreeSet<_>>();
    let mut index = 0;
    while index < commands.len() {
        let command = &commands[index];
        index += 1;
        let Some(spec) = command.agent_spec.as_ref() else { continue; };
        let parent = match spec.role.as_str() {
            MERGER_ROLE => direct_merge_source(command).or_else(||
                spec.prompt.lines().next()?.strip_prefix(MERGE_PARENT_PREFIX)?.parse().ok()),
            APPROVED_PUBLICATION_ROLE => spec.prompt.parse().ok(),
            _ => None,
        };
        let Some(parent) = parent.filter(|id| !known.contains(id)) else { continue; };
        let stream = command.stream_id;
        if let Some(source) = load(parent)?.filter(|c| c.id == parent && c.stream_id == stream
            && c.kind == CommandKind::RunAgent) {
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
const BUCKET_SQL: &str = "CASE
    WHEN EXISTS(SELECT 1 FROM archived_intents a WHERE a.id=t.id) THEN 'archive'
    WHEN t.status='draft' THEN 'draft'
    ELSE 'active' END";
// Join the canonical archive membership once. An inline bucket CASE used by
// three aggregate FILTERs can otherwise evaluate its correlated EXISTS three
// times per ticket after PostgreSQL flattens the subquery.
const INTENT_COUNTS_SQL: &str = "SELECT
    count(*) FILTER(WHERE a.id IS NULL AND t.status<>'draft'),
    count(*) FILTER(WHERE a.id IS NULL AND t.status='draft'),
    count(*) FILTER(WHERE a.id IS NOT NULL),
    COALESCE(bit_xor(hashtextextended(t.id,t.revision)),0)
    FROM tickets t JOIN active_projects p ON p.id=t.project_id
    LEFT JOIN archived_intents a ON a.id=t.id
    WHERE t.project_id=$1
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)";
const SEARCH_SQL: &str = "to_tsvector('simple',
    t.key||' '||t.title||' '||COALESCE(t.intent_title,'')||' '||
    COALESCE(t.prompt,'')||' '||t.description)";
const ROW_SQL: &str = "t.id,t.project_id,t.revision,t.key,t.keep_active,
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

fn intent_row(row: &pg::Row) -> pg::Result<IntentRow> {
    let routing_note: String = row.get("routing_note")?;
    Ok(IntentRow {
        keep_active:row.get("keep_active")?,
        id:row.get::<_,String>("id")?.parse().map_err(|_|pg::Error::Conversion)?,
        project_id:row.get::<_,String>("project_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        revision:Revision(row.get("revision")?),key:row.get("key")?,title:row.get("title")?,
        intent_title:row.get("intent_title")?,has_prompt:row.get("has_prompt")?,preview:row.get("preview")?,
        status:super::relational::read_status(&row.get::<_,String>("status")?).map_err(|_|pg::Error::Conversion)?,
        state_changed_unix_ms:row.get("state_changed_ms")?,
        draft:row.get("draft")?,execution_command:row.get::<_,Option<String>>("execution_command")?
            .map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        requested_session:row.get::<_,Option<String>>("requested_session")?
            .map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        requested_runner:row.get::<_,Option<String>>("requested_runner")?
            .map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        routing_note:super::routing::visible_note(&routing_note).unwrap_or_default().into(),priority:row.get("priority")?,
        created_unix_ms:row.get("created_ms")?,updated_unix_ms:row.get("updated_ms")?,
        attachment_count:row.get("attachment_count")?,
    })
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_release_does_not_override_intent_status.rs"));

/// `selected` is an internally constructed, scoped ID query. Attachment
/// counts are fetched set-wise for those tickets only, without loading file bytes.
fn intent_rows(db: &Connection,selected: &str,values: impl pg::Params) -> Result<Vec<IntentRow>> {
    let mut statement=db.prepare(&intent_rows_sql(selected))?;
    Ok(statement.query_map(values,intent_row)?.collect::<pg::Result<Vec<_>>>()?)
}

fn intent_rows_sql(selected: &str) -> String {
    format!("WITH selected AS ({selected}),
        input_counts AS (SELECT a.ticket_id,count(*) AS attachment_count FROM ticket_attachments a
            JOIN selected page ON page.id=a.ticket_id GROUP BY a.ticket_id)
        SELECT {ROW_SQL} FROM selected page JOIN tickets t ON t.id=page.id
        LEFT JOIN input_counts inputs ON inputs.ticket_id=t.id
        CROSS JOIN LATERAL (
            SELECT regexp_replace(COALESCE(t.prompt,t.description), '^[[:space:]]*(\\n|$)', '', 'gn') AS preview
        ) text ORDER BY t.created_ms DESC,t.id DESC")
}

/// Board and list membership share filtering, but only the board hides states
/// without an Overview column.
fn intent_list_membership(project: Option<ProjectId>, query: &IntentQuery, overview: bool)
    -> (String, Vec<pg::Value>) {
    use crate::database::ToValue;
    let mut filter = format!("FROM tickets t JOIN active_projects p ON p.id=t.project_id
        WHERE {} AND {BUCKET_SQL}=$2
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        if project.is_some() {"t.project_id=$1"} else {"$1::text IS NULL"});
    let mut values = vec![project.map(|id|id.to_string()).to_value(),query.bucket.as_str().to_value()];
    if query.bucket==Bucket::Draft { filter.push_str(" AND t.draft"); }
    if !query.q.trim().is_empty() {
        values.push(query.q.to_value());
        filter.push_str(&format!(" AND ({SEARCH_SQL}) @@ websearch_to_tsquery('simple',${})",values.len()));
    }
    if overview {
        let hidden = TicketState::ALL.iter().filter(|state| state.visible_overview_column().is_none())
            .map(|state| state.code().to_owned()).collect::<Vec<_>>();
        values.push(hidden.to_value());
        filter.push_str(&format!(" AND t.status <> ALL(${}::text[])",values.len()));
    }
    (filter, values)
}

fn intent_selection_sql(filter: &str, query: &IntentQuery, values: &mut Vec<pg::Value>,
    limit: usize, reverse: bool, overview: bool) -> String {
    let mut sql=format!("SELECT t.id {filter}");
    if overview {
        sql.push_str(" ORDER BY t.created_ms DESC,t.id DESC");
        return sql;
    }
    use crate::database::ToValue;
    if let (Some(time),Some(id))=(query.before_time,query.before_id) {
        let first=values.len()+1;
        values.push(time.to_value());
        values.push(id.to_string().to_value());
        let op=if reverse {">"} else {"<"};
        sql.push_str(&format!(" AND (t.created_ms,t.id){op}(${first}::bigint,${})",first+1));
    }
    let order=if reverse {"ASC"} else {"DESC"};
    sql.push_str(&format!(" ORDER BY t.created_ms {order},t.id {order} LIMIT {}",limit+1));
    sql
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_overview_selection.rs"));
const QUESTION_META_COLS: &str = "q.id,q.command_id,q.session_id,q.revision::text AS revision,
    q.state,q.answer_request,left(q.orchestration_note,161) AS orchestration_note,q.external_id,q.kind,
    (SELECT left(factory_native_text(header),161) FROM question_legacy_items WHERE question_id=q.id AND question_position=0) AS first_header,
    left(COALESCE((SELECT factory_native_text(question_text) FROM question_legacy_items WHERE question_id=q.id AND question_position=0),
        (SELECT factory_native_text(title) FROM question_native WHERE question_id=q.id),
        (SELECT factory_native_text(title) FROM question_form_fields WHERE question_id=q.id AND field_position=0)),321) AS first_question";

pub struct DesktopRead {
    pub shared_unchanged: bool,
    pub runner_offline: bool,
    pub overview_counts: Option<OverviewCounts>,
    pub activity_counts: Option<ActivityCounts>,
    pub direct_counts: Option<ActivityCounts>,
    pub navigation: Option<NavigationCounts>,
    pub project_picker: std::collections::BTreeMap<ProjectId, ProjectPickerEntry>,
    pub previous: Option<PageCursor>,
    pub snapshot: DurableSnapshot,
    pub rows: Vec<IntentRow>,
    pub next: Option<PageCursor>,
    pub next_sequence: Option<u64>,
    pub counts: Vec<IntentCounts>,
}

impl Store {

    pub fn desktop_view(&self, query: &ViewQuery) -> Result<DesktopRead> {
        let mut timing = DbTiming::new("desktop_view");
        if query.q.chars().count()>1024 || query.q.contains('\0')
             || query.view!="overview" && query.page_size.is_some_and(|size|size==0 || size>PAGE_SIZE)
            || !matches!((query.before_key,query.before_id.as_ref()),(None,None)|(Some(0..=9223372036854775807),Some(_)))
             || query.before_sequence.is_some_and(|id|id>i64::MAX as u64)
             || query.view=="overview" && (query.before_key.is_some() || query.before_sequence.is_some() || query.reverse)
             || (query.reverse && if query.view=="infrastructure" {query.before_sequence.is_none()} else {query.before_id.is_none()})
            || query.before_id.as_ref().is_some_and(|id|id.parse::<CommandId>().is_err())
            || !matches!(query.view.as_str(),""|"metadata"|"overview"|"tasks"|"sessions"|"infrastructure"|"intent")
        {
            return Err(StoreError::Invalid("Invalid desktop query"));
        }
        let limit=query.page_size.unwrap_or(PAGE_SIZE);
        let mut next = None;
        let mut previous = None;
        let mut next_sequence = None;
        let mut counts = Vec::new();
        let mut list_rows=Vec::new();
        let mut runner_offline = false;
        let observed=self.observed_desktop();
        let mut overview_counts = if query.view=="overview" {
            if query.q.trim().is_empty() && query.bucket==Bucket::Active {
                observed.as_ref().and_then(|value|value.aggregates.overview_counts.get(&query.project)).copied()
            } else {Some(OverviewCounts::default())}
        } else {None};
        let mut activity_counts = None;
        let mut direct_counts = None;
        let mut snapshot = DurableSnapshot::default();
        let mut navigation=None;
        let mut navigation_intent_counts=None;
        let mut project_picker = std::collections::BTreeMap::new();
        let mut shared_unchanged=false;
        {
            let _phase=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Shared);
            let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
            timing.acquired();
            let (cursor,sync_revision)=db.query_row("SELECT value,
                (SELECT revision::text FROM project_sync WHERE project_id=$1)
                FROM factory_event_cursor WHERE singleton",
                [query.navigation_project.or(query.project).map(|id|id.to_string())],
                |row|Ok((row.get(0)?,row.get::<_,Option<String>>(1)?)))?;
            snapshot.cursor=cursor;
            if let Some(after)=query.shared_since.filter(|after|*after<=snapshot.cursor
                && (query.project.is_some() || matches!(query.view.as_str(),"overview"|"infrastructure"))) {
                let changed:bool=db.query_row(SHARED_VALIDATION_SQL,
                    params![after,snapshot.cursor,SHARED_STABLE_EVENTS.iter().map(|kind|(*kind).to_owned()).collect::<Vec<_>>()],
                    |row|row.get(0))?;
                shared_unchanged=!changed;
            }
            if !shared_unchanged {
            snapshot.runner_names = super::runner_identities::names(&db)?;
            // Project selection metadata. Original project settings are fetched
            // only for the selected project, not for every project in the list.
            let mut statement=db.prepare("SELECT id,revision,name,key,created_ms,paused,max_sessions,
                logo_digest IS NOT NULL,cross_project_logs FROM projects WHERE NOT deleted AND (id=$1 OR id=$2 OR id IN
                    (SELECT id FROM projects WHERE NOT deleted ORDER BY rowid,id LIMIT 49))
                ORDER BY rowid,id")?;
            snapshot.projects=statement.query_map([
                query.navigation_project.or(query.project).map(|id|id.to_string()),
                query.direct.and(query.project).map(|id|id.to_string()),
            ],|r|Ok((Project {
                id:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                revision:Revision(r.get(1)?),name:r.get(2)?,key:r.get(3)?,
                created_unix_ms:r.get(4)?,paused:r.get(5)?,max_sessions:r.get(6)?,
                cross_project_logs:r.get(8)?,
                repository:String::new(),base_branch:String::new(),profile:Default::default(),
                deleted:false,logo:None,runner_mapping:None,setup:None,
                runner_bindings:Default::default(),mirrors:Default::default(),
              }, r.get::<_, bool>(7)?)))?
                .map(|row| {
                    let (project, has_logo) = row?;
                    let mut entry=observed.as_ref().and_then(|value|value.aggregates.picker.get(&project.id))
                        .copied().unwrap_or_default();
                    entry.has_logo=has_logo;
                    project_picker.insert(project.id,entry);
                    Ok(project)
                }).collect::<pg::Result<Vec<_>>>()?;
            }
            if let Some(project)=query.navigation_project.or(query.project) {
                navigation=observed.as_ref().and_then(|value|value.aggregates.navigation(project,query.overview_project));
                if let Some(counts)=&mut navigation {
                    counts.sync_revision=sync_revision.map(|v|v.parse().map_err(|_|StoreError::Internal)).transpose()?;
                }
                navigation_intent_counts=observed.as_ref().and_then(|value|value.aggregates.counts.get(&project)).cloned();
            }
        }
        let project = query.project.or_else(|| (!matches!(query.view.as_str(),"overview"|"infrastructure"))
            .then(||snapshot.projects.first().map(|p|p.id)).flatten());
        if query.view == "overview" {
            if let Some(project) = project {
                let head: Option<String> = {
                    let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
                    let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
                    db.query_row("SELECT head FROM project_sync WHERE project_id=$1",
                        [project.to_string()], |row| row.get::<_,Option<String>>(0)).optional()?.flatten()
                };
                if shared_unchanged {project_picker.entry(project).or_default();}
                if let Some(entry) = project_picker.get_mut(&project) {
                    entry.validation_script = head.as_deref().and_then(|head|
                        self.observed_script(project, head));
                    entry.validation_script_observation = head.as_deref().map(|head|
                        self.script_observation(project, head));
                }
            }
        }
        if query.view=="intent" {
            if let Some(id)=query.intent {
                let mut db_lease=self.0.read().map_err(|_|StoreError::Internal)?;
                let db=db_lease.read_transaction().map_err(|_|StoreError::Internal)?;
                let row=intent_rows(&db,"SELECT t.id FROM tickets t
                    JOIN active_projects p ON p.id=t.project_id WHERE t.id=$1
                    AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                    [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
                snapshot.tickets.push(row.list_ticket());
                list_rows.push(row);
            }
        }
        if matches!(query.view.as_str(),""|"overview"|"tasks") {
            let _phase=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Page);
            {
                let page = self.intent_list_selected(project,IntentQuery { bucket:query.bucket,q:query.q.clone(),
                    before_time:query.before_key,before_id:query.before_id.as_ref()
                          .map(|id|id.parse().map_err(|_|StoreError::Invalid("Invalid intent cursor"))).transpose()? },limit,query.reverse,
                          query.view=="overview",overview_counts.as_mut())?;
                let edge = page.next.map(|c|PageCursor {sort_key:c.created_unix_ms,id:c.id.to_string()});
                let anchor = |row: &IntentRow| PageCursor {sort_key:row.created_unix_ms,id:row.id.to_string()};
                if query.reverse {
                    previous=edge;
                    next=page.rows.last().map(anchor);
                } else {
                    next=edge;
                    previous=query.before_id.as_ref().and_then(|_|page.rows.first().map(anchor));
                }
                snapshot.tickets = page.rows.iter().map(IntentRow::list_ticket).collect();
                list_rows=page.rows;
                if let Some(project)=project {
                    if let Some(value)=navigation_intent_counts.take().filter(|value|value.project_id==project)
                        .or_else(||observed.as_ref().and_then(|value|value.aggregates.counts.get(&project)).cloned()) {
                        counts.push(value);
                    }
                }
            }
        }
        // Archived list rows need no live execution/profile/question/history
        // context. Opening an entry uses the explicit intent-context endpoint.
        if query.view=="tasks" && query.bucket==Bucket::Archive {
            snapshot.token_totals=self.list_token_totals(
                &list_rows.iter().map(|row|row.id).collect::<Vec<_>>(),&[])?;
            snapshot.tickets.clear();
            return Ok(DesktopRead {shared_unchanged,overview_counts,activity_counts,direct_counts,navigation,project_picker,snapshot,rows:list_rows,next,previous,next_sequence,counts,runner_offline});
        }
        {
            let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
            let _phase=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Context);
            let tx = db.read_transaction()?;
            let ids = snapshot.tickets.iter().filter_map(|t| t.execution_command)
                .map(|id| id.to_string()).collect::<Vec<_>>();
            if query.view=="sessions" {
                let page=session_page(&tx,query,project)?;
                snapshot.commands=page.commands;
                snapshot.directs=page.directs;
                next=page.next;
                previous=page.previous;
                if query.role == "directs" {
                    direct_counts = page.counts;
                } else {
                    activity_counts = page.counts;
                }
            } else if query.view=="infrastructure" {
                let mut sql = format!("SELECT c.rowid,c.id FROM commands c
                    JOIN streams s ON s.id=c.stream_id JOIN active_projects p ON p.id=s.project_id
                    LEFT JOIN command_agents a ON a.command_id=c.id
                    WHERE c.kind='run_agent' AND {}", super::desktop::CURRENT_RUNNER_WORK_SQL);
                let mut values = Vec::new();
                if let Some(before) = query.before_sequence {
                    values.push(before.to_string());
                    sql.push_str(&format!(" AND c.rowid{}${}::bigint",if query.reverse {">"} else {"<"},values.len()));
                }
                if !query.q.is_empty() {
                    values.push(query.q.clone());
                    sql.push_str(&format!(" AND strpos(factory_archive_lower(COALESCE(c.intent_key,'')),factory_archive_lower(${}))>0",
                        values.len()));
                }
                sql.push_str(&format!(" ORDER BY c.rowid {} LIMIT {}",if query.reverse {"ASC"} else {"DESC"},limit+1));
                let mut statement = tx.prepare(&sql)?;
                let mut rows = statement.query_map(values.iter().map(crate::database::ToValue::to_value).collect::<Vec<_>>(),
                    |row| Ok((row.get::<_,u64>(0)?,row.get::<_,String>(1)?)))?
                    .collect::<std::result::Result<Vec<_>,_>>()?;
                let more=rows.len()>limit;
                if more { rows.pop(); }
                if query.reverse { rows.reverse(); }
                let first=rows.first().map(|(key,id)|PageCursor {sort_key:*key,id:id.clone()});
                if query.reverse {
                    previous=first.filter(|_|more);
                    next_sequence=rows.last().map(|(key,_)|*key);
                } else {
                    previous=first.filter(|_|query.before_sequence.is_some());
                    next_sequence=rows.last().filter(|_|more).map(|(key,_)|*key);
                }
                let ids=rows.into_iter().rev().map(|(_,id)|id.parse().map_err(|_|StoreError::Internal))
                    .collect::<Result<Vec<_>>>()?;
                snapshot.commands=super::command_storage::list_for_ids(&tx,&ids)?;
            } else if query.view == "overview" {
                let ticket_ids = snapshot.tickets.iter().map(|t| t.id.to_string()).collect::<Vec<_>>();
                let mut routes = tx.prepare("SELECT r.ticket_id,r.command_id
                    FROM task_routing r JOIN tickets t ON t.id=r.ticket_id
                    WHERE t.id=ANY($1::text[]) AND NOT r.resolved AND r.input NOT LIKE 'title-only:%'
                    AND t.status IN ('backlog','ready') AND t.execution_command IS NULL")?;
                snapshot.intent_routing_commands = routes.query_map([ticket_ids.clone()], |row|
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?.map(|row| {
                    let (ticket, command) = row?;
                    Ok((ticket.parse().map_err(|_| StoreError::Internal)?,
                        command.parse().map_err(|_| StoreError::Internal)?))
                }).collect::<Result<_>>()?;
                snapshot.intent_integration_activity=overview_integration_activity(&tx,&ticket_ids)?;
                let ids = ids.into_iter().chain(snapshot.intent_routing_commands.values().map(ToString::to_string))
                    .chain(snapshot.intent_integration_activity.values().filter_map(|activity|activity.command).map(|id|id.to_string()))
                    .chain(snapshot.tickets.iter().filter_map(|t| t.requested_session).map(|id| id.to_string()))
                    .collect::<Vec<_>>();
                // Include the current agent even when it runs on a separate controller,
                // plus the preceding turn for continuations that have not written output yet.
                snapshot.commands = super::command_storage::list_select(&tx,"WITH selected AS (
                        SELECT unnest($1::text[]) AS id UNION
                        SELECT v.reviewer_id FROM validations v JOIN tickets t ON t.id=v.ticket_id
                        WHERE t.id=ANY($2::text[]) AND v.retired=0 AND v.source_id=t.execution_command
                        AND factory_intent_lifecycle(t.status)='validating')
                    SELECT c.id FROM commands c WHERE c.id IN (SELECT id FROM selected)
                        OR c.id IN (SELECT a.continuation_previous FROM command_agents a
                            JOIN selected s ON s.id=a.command_id) ORDER BY c.rowid",params![ids,ticket_ids])?;
            } else if let Some(intent) = query.intent.filter(|_| query.view == "intent") {
                // Reviews run on a separate controller even while the selected
                // transcript is still the Implementer's. Poll only the latest
                // review of the open Intent; older rounds come from its context.
                snapshot.commands=super::command_storage::list_select(&tx,"SELECT id FROM (
                    SELECT c.id,c.rowid FROM commands c WHERE c.id=ANY($1::text[])
                    UNION
                    (SELECT c.id,c.rowid FROM command_agents a JOIN commands c ON c.id=a.command_id
                     WHERE a.review_of=$2 AND a.role='reviewer' AND c.kind='run_agent'
                     ORDER BY c.rowid DESC LIMIT 1)
                    ) runs ORDER BY rowid",params![ids,intent.to_string()])?;
            } else {
                snapshot.commands=super::command_storage::list_select(&tx,"SELECT c.id FROM commands c
                    WHERE c.id=ANY($1::text[]) ORDER BY c.rowid",[ids])?;
            }
            let mut selected_root=query.session;
            if let Some(id)=query.direct {
                snapshot.directs=super::workflow_storage::directs_for_ids(&tx,vec![id.to_string()])?;
                let direct=snapshot.directs.first().ok_or(StoreError::NotFound)?;
                if let Some(command)=direct.current_command_id {
                    let selected=super::command_storage::list_for_ids(&tx,&[command])?;
                    selected_root=direct.root_command_id.or_else(||selected.first().map(|command|command.session_root()));
                    for current in selected {
                        if !snapshot.commands.iter().any(|c|c.id==current.id) { snapshot.commands.push(current); }
                    }
                }
            }
            if let Some(root) = selected_root {
                // Session links (for example from a question or agent history)
                // must retain the composer of the Direct that owns this root.
                if query.session == Some(root) && query.direct.is_none() {
                    let ids = tx.query_row("SELECT d.id FROM directs d JOIN active_projects p ON p.id=d.project_id
                        WHERE d.root_command_id=$1 AND NOT d.deleted", [root.to_string()], |r| r.get::<_, String>(0))
                        .optional()?.into_iter().collect();
                    snapshot.directs = super::workflow_storage::directs_for_ids(&tx, ids)?;
                }
                for command in super::command_storage::list_select(&tx,&format!("SELECT c.id FROM commands c
                    WHERE c.id IN (SELECT root.id FROM commands root LEFT JOIN command_agents a ON a.command_id=root.id
                        WHERE root.id=$1 AND (a.continuation_root IS NULL OR a.continuation_root=$1)
                        UNION SELECT command_id FROM command_agents WHERE continuation_root=$1)
                    ORDER BY c.rowid DESC LIMIT {limit}"),[root.to_string()])? {
                    if !snapshot.commands.iter().any(|c| c.id==command.id) { snapshot.commands.push(command); }
                }
            }
            let direct_ids=snapshot.directs.iter().map(|direct|direct.id.to_string()).collect::<Vec<_>>();
            snapshot.session_titles=super::directs::session_titles(&tx,Some(&direct_ids))?;
            snapshot.streams=super::relational::streams_for_ids(&tx,
                &snapshot.commands.iter().map(|c|c.stream_id).collect::<Vec<_>>())?;
            let command_ids = snapshot.commands.iter().map(|c| c.id.to_string()).collect::<Vec<_>>();
            if query.view=="intent" && query.intent.is_none() && selected_root.is_some() {
                // A session opened directly still needs its owning Intent's action rules.
                list_rows=intent_rows(&tx,"SELECT t.id FROM tickets t
                    JOIN active_projects p ON p.id=t.project_id
                    WHERE t.execution_command=ANY($1::text[])
                    AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
                    ORDER BY t.rowid DESC,t.id DESC LIMIT 1",[command_ids.clone()])?;
                snapshot.tickets.extend(list_rows.iter().map(IntentRow::list_ticket));
            }
            if let Some(row) = list_rows.first().filter(|_| query.view == "intent") {
                snapshot.intent_problems = super::desktop::intent_problems_for(&tx, Some(row.id))?;
                runner_offline = super::scheduler::offline_restart_available(&tx, row)?;
            }
            snapshot.compactions=super::compaction::latest_for_commands(&tx,
                &snapshot.commands.iter().map(|command|command.id).collect::<Vec<_>>())?;
            {
                snapshot.questions = super::structured_storage::list_questions_metadata(
                    &tx,
                    &format!(
                        "SELECT {QUESTION_META_COLS} FROM questions q WHERE q.command_id=ANY($1::text[])
                         AND q.state<>'answered' ORDER BY q.rowid DESC {}",
                         if query.view=="overview" {""} else {"LIMIT 25"}
                    ),
                    [command_ids.clone()],
                )?;
            }
            if let Some(row) = list_rows.first().filter(|_| query.view == "intent") {
                for question in super::questions::pending_intent_clarifications(&tx, row.id, row.execution_command)? {
                    snapshot.questions.retain(|q| q.id != question.id);
                    snapshot.questions.push(question);
                }
            }
            let closure_roots=snapshot.commands.iter().map(|c|c.session_root().to_string())
                .collect::<std::collections::BTreeSet<_>>();
            let roots=closure_roots.iter().cloned().collect::<Vec<_>>();
            snapshot.session_models=super::session_options::models(&tx,Some(roots.clone()))?;
            if query.view=="intent" || query.session.is_some() || query.direct.is_some() {
                snapshot.execution_workspaces=contexts::execution_workspaces(&tx,&snapshot.commands)?;
            }
            snapshot.session_reasoning=super::session_options::reasonings(&tx,Some(roots.clone()))?;
            if !closure_roots.is_empty() {
                let mut statement=tx.prepare(&format!("SELECT {} FROM session_closures
                    WHERE root_command_id=ANY($1::text[]) ORDER BY root_command_id",
                    super::sessions::CLOSURE_COLUMNS))?;
                snapshot.session_closures=statement.query_map([roots.clone()],super::sessions::closure_row)?
                    .collect::<pg::Result<Vec<_>>>()?;
            }
            snapshot.runtime_terminations=super::termination_storage::metadata(&tx,command_ids.clone())?;
            snapshot.prompt_deliveries=if query.view=="intent" {
                super::session_prompt_queue::delivery_states(&tx,Some(&command_ids))?
            } else {
                super::session_prompt_queue::delivery_metadata(&tx,&command_ids)?
            };
            snapshot.controls=super::controls::query(&tx,"WHERE stream_id=ANY($1::text[])",
                [snapshot.streams.iter().map(|stream|stream.id.to_string()).collect::<Vec<_>>()])?;
            let mut statement=tx.prepare("SELECT root_id FROM manual_sessions WHERE held=1 AND root_id=ANY($1::text[])")?;
            snapshot.manual_sessions=statement.query_map([roots],|row|row.get::<_,String>(0))?
                .map(|raw|raw?.parse().map_err(|_|StoreError::Internal)).collect::<Result<_>>()?;
            let mut statement=tx.prepare("SELECT c.id,MIN(e.created_unix_ms) FROM commands c JOIN events e
                ON e.aggregate_id=c.id AND e.kind='command.updated' AND e.entity_state='failed'
                WHERE c.id=ANY($1::text[]) AND c.state='failed' GROUP BY c.id")?;
            snapshot.command_failed_unix_ms=statement.query_map([command_ids],|row|Ok((row.get::<_,String>(0)?,row.get::<_,u64>(1)?)))?
                .map(|row|{let(id,time)=row?;Ok((id.parse().map_err(|_|StoreError::Internal)?,time))}).collect::<Result<_>>()?;
            snapshot.token_totals=self.list_token_totals(
                &list_rows.iter().map(|row|row.id).collect::<Vec<_>>(),&snapshot.commands)?;
            let ticket_ids=snapshot.tickets.iter().map(|t|t.id).collect::<Vec<_>>();
            snapshot.intent_session_activity=excerpts::intent_activity(&tx,Some(&ticket_ids))?;
            if let Some(project)=query.navigation_project.or(project) {
                snapshot.scheduler_policies=super::scheduler_policy::load(&tx,project)?.into_iter().collect();
                snapshot.token_budgets=super::token_budgets::query(&tx,"WHERE project_id=$1",[project.to_string()])?;
            }
            snapshot.release_failures=releases::failure_notices(&tx)?;
            tx.commit()?;
        }
        if counts.is_empty() {
            if let Some(project)=project {
                if let Some(value)=navigation_intent_counts.filter(|value|value.project_id==project)
                    .or_else(||observed.as_ref().and_then(|value|value.aggregates.counts.get(&project)).cloned()) {
                    counts.push(value);
                }
            }
        }
        if query.view=="overview" {
            snapshot.commands.sort_by_key(|command|(command.created_unix_ms,command.id));
        }
        snapshot.tickets.clear();
        Ok(DesktopRead {shared_unchanged,overview_counts,activity_counts,direct_counts,navigation,project_picker,snapshot,rows:list_rows,next,previous,next_sequence,counts,runner_offline})
    }

    pub fn desktop_project_detail(&self,id: ProjectId) -> Result<Project> {
        let mut db_lease=self.0.read().map_err(|_|StoreError::Internal)?;
        let db=db_lease.read_transaction().map_err(|_|StoreError::Internal)?;
        super::relational::load_project(&db,id)
    }
}

#[derive(Default)]
struct DirectTurn {
    state: Option<String>,
    phase: Option<String>,
    no_turn: bool,
    preparing: bool,
    blocked: bool,
    online: bool,
    needs_input: bool,
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_chat_count_includes_executor_finalization_until_the_command_settles.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_directs_navigation_attention.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_chat_attention_transitions_and_open_approvals.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_working_directs_are_selected_individually_even_when_others_need_input.rs"));

const OVERVIEW_ACCEPTANCE_RANK: i32 = 2;
const OVERVIEW_WAITING_RANK: i32 = 3;
const OVERVIEW_WORKING_RANK: i32 = 4;

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_overview_menu_deadlines_follow_the_shared_contract.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_background_project_picker_aggregates_visible_states_once.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_navigation_and_page_reuse_the_same_intent_counts.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_intent_counts_join_canonical_archive_membership_once.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_shared_metadata_is_bounded_and_unknown_events_invalidate.rs"));

fn intent_page(mut rows: Vec<IntentRow>,limit: usize,reverse: bool) -> IntentPage {
    // The outer metadata SELECT is always newest-first. With an ascending
    // inner seek, its first row is the lookahead, not the last row.
    let next=if rows.len()>limit {
        if reverse {rows.remove(0);} else {rows.pop();}
        (if reverse {rows.first()} else {rows.last()})
            .map(|r|IntentArchiveCursor {created_unix_ms:r.created_unix_ms,id:r.id})
    } else {None};
    IntentPage {rows,next}
}

fn validate_query(query: &IntentQuery) -> Result<()> {
    if query.q.chars().count()>1024 || query.q.contains('\0')
        || !matches!((query.before_time,query.before_id),(None,None)|(Some(0..=9223372036854775807),Some(_)))
    { return Err(StoreError::Invalid("Invalid intent list query")); }
    Ok(())
}

struct SessionPage {
    commands: Vec<RunnerCommand>,
    directs: Vec<factory_protocol::directs::Direct>,
    next: Option<PageCursor>,
    previous: Option<PageCursor>,
    counts: Option<ActivityCounts>,
}

#[cfg(test)]
#[path = "../../tests/unit/store/desktop_reads/tests.rs"]
mod tests;

#[path = "desktop_reads/contexts.rs"]
mod contexts;
#[path = "desktop_reads/counts.rs"]
mod counts;
#[path = "desktop_reads/pages.rs"]
mod pages;
pub(super) use counts::aggregate_observations;
pub(super) use counts::working_directs;
pub(super) use counts::direct_turns;
#[cfg(test)]
use counts::overview_visible_states_sql;
#[cfg(test)]
use counts::project_picker_sql;
#[cfg(test)]
use counts::overview_attention_from_rank;
#[cfg(test)]
use counts::overview_pill_rank_sql;
#[cfg(test)]
use counts::overview_wait_deadline_sql;
use pages::session_page;
use pages::overview_integration_activity;
use pages::{intent_integration_source,integration_detail};
#[cfg(test)]
use pages::integration_log_preview;
