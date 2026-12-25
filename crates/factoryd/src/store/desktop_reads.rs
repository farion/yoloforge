//! Indexed, bounded reads; never build a global snapshot and filter afterwards.
use super::*;
use factory_protocol::desktop_reads::*;
use factory_protocol::project_agents::DirectAssignment;
use std::collections::BTreeSet;
// These cannot change project metadata, ticket status/deadline, picker
// membership, runner names or observed validation scripts. Unknown kinds force
// a full shared refresh; navigation/context facts are always read afresh.
const SHARED_STABLE_EVENTS: &[&str]=&[
    "command.updated","question.created","question.updated","statistics.updated","direct.attention",
];
const SHARED_VALIDATION_SQL:&str="WITH recent AS MATERIALIZED (
    SELECT kind FROM events WHERE sequence>$1 AND sequence<=$2 ORDER BY sequence LIMIT 257)
    SELECT count(*)>256 OR COALESCE(bool_or(kind<>ALL($3::text[])),false) FROM recent";

/// Legacy Intents may only retain their delivery command as the execution pin.
/// Load its explicit source chain, never unrelated commands from the stream.
fn append_publication_sources(
    commands: &mut Vec<RunnerCommand>,
    mut load: impl FnMut(CommandId) -> Result<Option<RunnerCommand>>,
) -> Result<()> {
    let mut visited = BTreeSet::new();
    let mut index = 0;
    while index < commands.len() && visited.len() < 50 {
        let command = &commands[index];
        index += 1;
        if !visited.insert(command.id) { continue; }
        let Some(spec) = command.agent_spec.as_ref() else { continue; };
        let parent = match spec.role.as_str() {
            MERGER_ROLE => direct_merge_source(command).or_else(||
                spec.prompt.lines().next()?.strip_prefix(MERGE_PARENT_PREFIX)?.parse().ok()),
            APPROVED_PUBLICATION_ROLE => spec.prompt.parse().ok(),
            _ => None,
        };
        let Some(parent) = parent.filter(|id| !commands.iter().any(|c| c.id == *id)) else { continue; };
        let stream = command.stream_id;
        if let Some(source) = load(parent)?.filter(|c| c.id == parent && c.stream_id == stream
            && c.kind == CommandKind::RunAgent) {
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
const ROW_SQL: &str = "t.id,t.project_id,t.revision,t.key,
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

/// `selected` is an internally constructed, bounded ID query. Attachment
/// counts are fetched set-wise for that page only, without loading file bytes.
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

/// Page membership must not depend on whether this request also needs totals.
/// Otherwise context-only continuation pages walk hidden historical Intents.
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

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/stateless_overview_continuation_keeps_head_membership_without_recounting.rs"));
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
    

    pub fn desktop_view_with_online(&self, query: &ViewQuery, _online: &[String]) -> Result<DesktopRead> {
        let mut timing = DbTiming::new("desktop_view");
        if query.q.chars().count()>1024 || query.q.contains('\0')
            || query.page_size.is_some_and(|size|size==0 || size>PAGE_SIZE)
            || !matches!((query.before_key,query.before_id.as_ref()),(None,None)|(Some(0..=9223372036854775807),Some(_)))
             || query.before_sequence.is_some_and(|id|id>i64::MAX as u64)
             || query.overview_page_only && (query.view!="overview" || query.before_id.is_none())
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
        let mut overview_counts = if query.view=="overview" && !query.overview_page_only {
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
        if !query.overview_page_only {
            let _phase=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Shared);
            let db = self.0.read().map_err(|_| StoreError::Internal)?;
            timing.acquired();
            snapshot.cursor = db.query_row("SELECT COALESCE(MAX(sequence),0) FROM events",[],|row| row.get(0))?;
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
                logo_digest IS NOT NULL FROM projects WHERE NOT deleted AND (id=$1 OR id=$2 OR id IN
                    (SELECT id FROM projects WHERE NOT deleted ORDER BY rowid,id LIMIT 49))
                ORDER BY rowid,id")?;
            snapshot.projects=statement.query_map([
                query.navigation_project.or(query.project).map(|id|id.to_string()),
                query.direct.and(query.project).map(|id|id.to_string()),
            ],|r|Ok((Project {
                id:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                revision:Revision(r.get(1)?),name:r.get(2)?,key:r.get(3)?,
                created_unix_ms:r.get(4)?,paused:r.get(5)?,max_sessions:r.get(6)?,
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
                navigation_intent_counts=observed.as_ref().and_then(|value|value.aggregates.counts.get(&project)).cloned();
            }
        }
        let project = query.project.or_else(|| (!matches!(query.view.as_str(),"overview"|"infrastructure"))
            .then(||snapshot.projects.first().map(|p|p.id)).flatten());
        if query.view == "overview" && !query.overview_page_only {
            if let Some(project) = project {
                let head: Option<String> = {
                    let db = self.0.read().map_err(|_| StoreError::Internal)?;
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
                let db=self.0.read().map_err(|_|StoreError::Internal)?;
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
                if let Some(project)=project.filter(|_|!query.overview_page_only) {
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
                         AND q.state<>'answered' ORDER BY q.rowid DESC LIMIT 25"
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
            if let Some(project)=query.navigation_project.or(project).filter(|_|!query.overview_page_only) {
                snapshot.scheduler_policies=super::scheduler_policy::load(&tx,project)?.into_iter().collect();
                snapshot.token_budgets=super::token_budgets::query(&tx,"WHERE project_id=$1",[project.to_string()])?;
            }
            if !query.overview_page_only {snapshot.release_failures=releases::failure_notices(&tx)?;}
            tx.commit()?;
        }
        if counts.is_empty() && !query.overview_page_only {
            if let Some(project)=project {
                if let Some(value)=navigation_intent_counts.filter(|value|value.project_id==project)
                    .or_else(||observed.as_ref().and_then(|value|value.aggregates.counts.get(&project)).cloned()) {
                    counts.push(value);
                }
            }
        }
        snapshot.tickets.clear();
        Ok(DesktopRead {shared_unchanged,overview_counts,activity_counts,direct_counts,navigation,project_picker,snapshot,rows:list_rows,next,previous,next_sequence,counts,runner_offline})
    }

    pub fn desktop_project_detail(&self,id: ProjectId) -> Result<Project> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        super::relational::load_project(&db,id)
    }

    pub fn session_context(&self,root: CommandId,before: Option<u64>) -> Result<SessionContext> {
        if before.is_some_and(|id|id>i64::MAX as u64) { return Err(StoreError::Invalid("Invalid session cursor")); }
        let mut db=self.0.read().map_err(|_|StoreError::Internal)?;
        let tx=db.read_transaction()?;
        let mut statement=tx.prepare("SELECT c.rowid,c.id FROM commands c
            JOIN streams s ON s.id=c.stream_id JOIN active_projects p ON p.id=s.project_id
            WHERE c.id IN (SELECT root.id FROM commands root LEFT JOIN command_agents a ON a.command_id=root.id
                WHERE root.id=$1 AND (a.continuation_root IS NULL OR a.continuation_root=$1)
                UNION SELECT command_id FROM command_agents WHERE continuation_root=$1)
            AND c.rowid<$2 ORDER BY c.rowid DESC LIMIT 26")?;
        let mut rows=statement.query_map(params![root.to_string(),before.unwrap_or(i64::MAX as u64)],
            |row|Ok((row.get::<_,u64>(0)?,row.get::<_,String>(1)?)))?
            .collect::<std::result::Result<Vec<_>,_>>()?;
        let next_before=if rows.len()>PAGE_SIZE {rows.pop();rows.last().map(|(id,_)|*id)} else {None};
        let selected=rows.into_iter().rev().map(|(_,id)|id.parse().map_err(|_|StoreError::Internal))
            .collect::<Result<Vec<_>>>()?;
        let commands=super::command_storage::list_for_ids(&tx,&selected)?;
        let ids=commands.iter().map(|c|c.id.to_string()).collect::<Vec<_>>();
        let streams=super::relational::streams_for_ids(&tx,
            &commands.iter().map(|c|c.stream_id).collect::<Vec<_>>())?;
        let mut questions=super::structured_storage::query_questions(
            &tx,
            &format!("SELECT {} FROM questions q WHERE q.command_id=ANY($1::text[]) ORDER BY q.rowid DESC LIMIT 25",
                super::structured_storage::QUESTION_HEADER_COLS),
            [ids],
        )?;
        super::structured_storage::attach_question_receipt_times(&tx, &mut questions)?;
        tx.commit()?;
        Ok(SessionContext {commands,streams,questions,next_before})
    }

    pub fn intent_context(&self, ticket: TicketId, before: Option<u64>) -> Result<IntentContext> {
        if before.is_some_and(|id|id>i64::MAX as u64) { return Err(StoreError::Invalid("Invalid intent cursor")); }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let ticket=intent_rows(&tx,"SELECT t.id FROM tickets t
            JOIN active_projects p ON p.id=t.project_id
            WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
            [ticket.to_string()])?.pop().ok_or(StoreError::NotFound)?;
        // Controller runs belong to the reviewed Intent, not to the controller
        // stream's input ownership. UNION also deduplicates any owned review.
        let mut statement = tx.prepare("SELECT c.rowid,c.id FROM intent_input_commands own
            JOIN commands c ON c.id=own.command_id WHERE own.ticket_id=$1 AND c.rowid<$2
            UNION
            SELECT c.rowid,c.id FROM command_agents a JOIN commands c ON c.id=a.command_id
            WHERE a.review_of=$1 AND a.role='reviewer' AND c.kind='run_agent' AND c.rowid<$2
            ORDER BY rowid DESC LIMIT 26")?;
        let mut records = statement.query_map(params![ticket.id.to_string(),before.unwrap_or(i64::MAX as u64)],
            |row| Ok((row.get::<_,u64>(0)?,row.get::<_,String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let next_before = if records.len()>PAGE_SIZE {
            records.pop(); records.last().map(|(id,_)| *id)
        } else { None };
        let selected=records.into_iter().map(|(_,id)|id.parse().map_err(|_|StoreError::Internal))
            .collect::<Result<Vec<_>>>()?;
        let mut commands=super::command_storage::list_for_ids(&tx,&selected)?;
        // Legacy tasks may predate the durable ownership table. Fetch only
        // their pinned execution, never every command from the project.
        if before.is_none() {
            if let Some(id) = ticket.execution_command {
                if !commands.iter().any(|c| c.id==id) {
                    commands.extend(super::command_storage::list_for_ids(&tx,&[id])?);
                }
            }
        }
        append_publication_sources(&mut commands, |id|
            Ok(super::command_storage::list_for_ids(&tx, &[id])?.pop()))?;
        let integration = if before.is_none() { intent_integration(&tx, &ticket)? } else { None };
        if let Some(timeline)=integration.as_ref().and_then(|i|i.timeline.as_ref()) {
            let missing=timeline.tasks.iter().flat_map(|task|&task.commands)
                .filter(|id|!commands.iter().any(|c|c.id==**id)).copied().collect::<Vec<_>>();
            commands.extend(super::command_storage::list_for_ids(&tx,&missing)?);
        }
        commands.sort_by_key(|c| (c.created_unix_ms,c.id));
        // A successful OpenCode turn can still request rework. Read the actual
        // scheduler decision, not the (possibly truncated) Reviewer response.
        let reviewers = commands.iter().filter(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer"))
            .map(|c| c.id.to_string()).collect::<Vec<_>>();
        let review_outcomes = if reviewers.is_empty() { Default::default() } else {
            let mut statement = tx.prepare("SELECT DISTINCT ON (command_id) command_id,kind FROM events
                WHERE aggregate_id=$1 AND command_id=ANY($2::text[])
                  AND kind IN ('validation.approved','validation.rework_queued','validation.rework_exhausted',
                               'validation.retry_queued','validation.failed','validation.uncertain','validation.limit')
                ORDER BY command_id,sequence DESC")?;
            let rows = statement.query_map(params![ticket.id.to_string(),reviewers], |row| {
                let id = row.get::<_,String>(0)?.parse().map_err(|_| pg::Error::Conversion)?;
                let outcome = if row.get::<_,String>(1)? == "validation.approved" {
                    ReviewOutcome::Approved
                } else { ReviewOutcome::NotApproved };
                Ok((id,outcome))
            })?.collect::<pg::Result<_>>()?;
            rows
        };
        let ids = commands.iter().map(|c| c.id.to_string()).collect::<Vec<_>>();
        let streams=super::relational::streams_for_ids(&tx,
            &commands.iter().map(|c|c.stream_id).collect::<Vec<_>>())?;
        let mut questions = super::structured_storage::query_questions(
            &tx,
            &format!("SELECT {} FROM questions q WHERE q.command_id=ANY($1::text[]) ORDER BY q.rowid DESC LIMIT 50",
                super::structured_storage::QUESTION_HEADER_COLS),
            [ids],
        )?;
        for question in super::questions::pending_intent_clarifications(&tx, ticket.id, ticket.execution_command)? {
            questions.retain(|q| q.id != question.id);
            questions.push(question);
        }
        super::structured_storage::attach_question_receipt_times(&tx, &mut questions)?;
        let problem = super::desktop::intent_problems_for(&tx,Some(ticket.id))?.into_iter().next();
        let runner_offline = super::scheduler::offline_restart_available(&tx,&ticket)?;
        tx.commit()?;
        Ok(IntentContext { intent:ticket,streams,commands,questions,next_before,problem,runner_offline,integration,review_outcomes })
    }

    pub fn intent_list(&self, project: ProjectId, query: IntentQuery) -> Result<IntentPage> {
        self.intent_list_selected(Some(project),query,PAGE_SIZE,false,false,None)
    }

    fn intent_list_selected(&self, project: Option<ProjectId>, query: IntentQuery,limit: usize,reverse: bool,overview: bool,
        overview_counts: Option<&mut OverviewCounts>) -> Result<IntentPage> {
        validate_query(&query)?;
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        if let Some(project)=project {
            let exists: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
                [project.to_string()],|row|row.get(0))?;
            if !exists { return Err(StoreError::NotFound); }
        }
        // Separate query shapes keep the keyset index usable for the common
        // no-search case; there is no OFFSET and no optional-filter OR.
        use crate::database::ToValue;
        let (filter,mut values)=intent_list_membership(project,&query,overview);
        if let Some(counts) = overview_counts.filter(|_|!query.q.trim().is_empty() || query.bucket!=Bucket::Active) {
            use factory_core::IntentOverviewColumn::*;
            // Use the same membership predicate for the page and its totals.
            let mut statement = tx.prepare(&format!("SELECT t.status,count(*) {filter} GROUP BY t.status"))?;
            for row in statement.query_map(values.clone(), |row| Ok((row.get::<_, String>(0)?, row.get::<_, usize>(1)?)))? {
                let (status, count) = row?;
                match super::relational::read_status(&status)?.visible_overview_column() {
                    Some(Orchestrator) => counts.orchestrator += count,
                    Some(Implementer) => counts.implementer += count,
                    Some(Validation) => counts.validation += count,
                    Some(Completed) => counts.acceptance += count,
                    _ => return Err(StoreError::Internal),
                }
            }
        }
        let mut sql = format!("SELECT t.id {filter}");
        if let (Some(time), Some(id)) = (query.before_time, query.before_id) {
            let first=values.len()+1;
            values.push(time.to_value());
            values.push(id.to_string().to_value());
            let op=if reverse {">"} else {"<"};
            sql.push_str(&format!(" AND (t.created_ms,t.id){op}(${first}::bigint,${})",first+1));
        }
        let order=if reverse {"ASC"} else {"DESC"};
        sql.push_str(&format!(" ORDER BY t.created_ms {order},t.id {order} LIMIT {}",limit+1));
        let rows=intent_rows(&tx,&sql,values)?;
        tx.commit()?;
        Ok(intent_page(rows,limit,reverse))
    }

    pub fn intent_list_counts(&self, project: ProjectId) -> Result<IntentCounts> {
        if let Some(counts)=self.observed_desktop().and_then(|value|value.aggregates.counts.get(&project).cloned()) {
            return Ok(counts);
        }
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
            [project.to_string()],|r|r.get(0))?;
        Err(if exists {StoreError::ReadProjectionPending} else {StoreError::NotFound})
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/desktop_reads/support/impl_Store.rs"));

pub(super) fn aggregate_observations(db: &Connection, online: &[String],
    changed:&BTreeSet<ProjectId>,previous:Option<&super::desktop_observations::Aggregates>)
    -> Result<super::desktop_observations::Aggregates> {
    let mut result=super::desktop_observations::Aggregates::default();
    let mut statement=db.prepare(&project_picker_sql())?;
    let projects=statement.query_map([],|r|Ok((
        r.get::<_,String>(0)?,r.get::<_,bool>(7)?,r.get::<_,Option<i32>>(8)?,r.get::<_,Option<u64>>(9)?
    )))?.collect::<pg::Result<Vec<_>>>()?;
    let mut all_rank=None;
    let mut all_deadline=None;
    result.overview_counts.insert(None,OverviewCounts::default());
    for (id,has_logo,rank,deadline) in projects {
        let project=id.parse().map_err(|_|StoreError::Internal)?;
        all_rank=all_rank.into_iter().chain(rank).max();
        all_deadline=all_deadline.into_iter().chain(deadline).min();
        let (overview_attention,overview_waiting_acceptance)=overview_attention_from_rank(rank);
        let entry=ProjectPickerEntry {has_logo,overview_attention,overview_waiting_acceptance,
            overview_wait_yellow_at_ms:deadline,..Default::default()};
        let cached=previous.filter(|_|!changed.contains(&project))
            .and_then(|previous|Some((previous.counts.get(&project)?,previous.navigation.get(&project)?)));
        let (counts,mut navigation)=if let Some((counts,navigation))=cached {
            (counts.clone(),navigation.clone())
        } else {
            let counts=intent_counts(db,project)?;
            let navigation=navigation_counts(db,&counts,Some(project),Some(&entry),online)?;
            (counts,navigation)
        };
        navigation.overview_attention=entry.overview_attention;
        navigation.overview_waiting_acceptance=entry.overview_waiting_acceptance;
        navigation.overview_wait_yellow_at_ms=entry.overview_wait_yellow_at_ms;
        result.navigation.insert(project,navigation);
        result.counts.insert(project,counts);
        result.picker.insert(project,entry);
        result.overview_counts.insert(Some(project),OverviewCounts::default());
    }
    let (overview_attention,overview_waiting_acceptance)=overview_attention_from_rank(all_rank);
    result.all_attention=ProjectPickerEntry {overview_attention,overview_waiting_acceptance,
        overview_wait_yellow_at_ms:all_deadline,..Default::default()};
    // Exactly the same canonical membership as an unfiltered Overview page.
    let query=IntentQuery {bucket:Bucket::Active,q:String::new(),before_time:None,before_id:None};
    let (filter,values)=intent_list_membership(None,&query,true);
    let mut statement=db.prepare(&format!("SELECT t.project_id,t.status,count(*) {filter}
        GROUP BY t.project_id,t.status"))?;
    for row in statement.query_map(values,|r|Ok((
        r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,usize>(2)?
    )))? {
        let (project,status,count)=row?;
        let project=project.parse().map_err(|_|StoreError::Internal)?;
        for key in [None,Some(project)] {
            let counts=result.overview_counts.entry(key).or_default();
            use factory_core::IntentOverviewColumn::*;
            match super::relational::read_status(&status)?.visible_overview_column() {
                Some(Orchestrator)=>counts.orchestrator+=count,
                Some(Implementer)=>counts.implementer+=count,
                Some(Validation)=>counts.validation+=count,
                Some(Completed)=>counts.acceptance+=count,
                _=>return Err(StoreError::Internal),
            }
        }
    }
    Ok(result)
}

fn intent_counts(db: &Connection, project: ProjectId) -> Result<IntentCounts> {
    let (active,draft,archive,version) = db.query_row(INTENT_COUNTS_SQL,
        [project.to_string()], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)))?;
    Ok(IntentCounts { project_id: project,active,draft,archive,version })
}

fn navigation_counts(db: &Connection, counts: &IntentCounts, overview_project: Option<ProjectId>,
    picker_entry: Option<&ProjectPickerEntry>, online: &[String]) -> Result<NavigationCounts> {
    let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Navigation);
    let project=counts.project_id;
    let mut result=NavigationCounts {project_id:project,intents:counts.active,drafts:counts.draft,..Default::default()};
    let (working,activity_working,activity_open)=db.query_row(
        "WITH live AS (
            SELECT COALESCE(a.continuation_root,c.id) AS root,
                COALESCE(a.role,'') IN ('supervisor','memorizer','orchestrator-memory','orchestrator','orchestrator-question') AS activity,
                c.state='accepted' AND COALESCE(progress.phase IN ('starting','running','finalizing','succeeded'),false)
                    AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state<>'answered')
                    AND NOT EXISTS(SELECT 1 FROM controls control WHERE control.stream_id=c.stream_id
                        AND control.state<>'released')
                    AND NOT EXISTS(SELECT 1 FROM runtime_terminations rt WHERE rt.command_id=c.id) AS working
            FROM commands c JOIN streams s ON s.id=c.stream_id JOIN active_projects p ON p.id=s.project_id
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_progress progress ON progress.command_id=c.id
            WHERE s.project_id=$1 AND c.kind='run_agent' AND c.state IN ('pending','accepted')
                AND NOT EXISTS(SELECT 1 FROM session_closures sc WHERE sc.root_command_id=COALESCE(a.continuation_root,c.id))
                AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id AND (d.deleted OR d.release_agent OR d.state='archived'))
        ) SELECT count(DISTINCT root) FILTER(WHERE working),
            count(DISTINCT root) FILTER(WHERE activity AND working),
            count(DISTINCT root) FILTER(WHERE activity AND NOT working) FROM live",
        [project.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    result.working_sessions=working;
    result.activity_working=activity_working;
    result.activity_open=activity_open;
    let turns = direct_turns(db, project, online)?;
    result.directs_open=Some(turns.len());
    result.working_agents=Some(super::project_agents::working_count(db, project)?
        + working_directs(&turns).count());
    result.directs_attention=Some(DirectsAttention::summarize(turns.iter().map(|(_, attention)| *attention)));
    if let Some(entry) = picker_entry {
        result.overview_attention = entry.overview_attention;
        result.overview_waiting_acceptance = entry.overview_waiting_acceptance;
        result.overview_wait_yellow_at_ms = entry.overview_wait_yellow_at_ms;
        return Ok(result);
    }
    let ranks=overview_pill_rank_sql();
    let deadlines=overview_wait_deadline_sql();
    let (rank, deadline): (Option<i32>, Option<u64>) = db.query_row(
        &format!("SELECT max(CASE t.status {ranks} END), min(CASE t.status {deadlines} END)
          FROM tickets t JOIN active_projects p ON p.id=t.project_id
          WHERE ($1::text IS NULL OR t.project_id=$1)
             AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)"),
        [overview_project.map(|id| id.to_string())], |r| Ok((r.get(0)?, r.get(1)?)))?;
    (result.overview_attention, result.overview_waiting_acceptance) = overview_attention_from_rank(rank);
    result.overview_wait_yellow_at_ms = deadline;
    Ok(result)
}

pub(super) fn working_directs(turns: &[(DirectAssignment, DirectsAttention)]) -> impl Iterator<Item = &DirectAssignment> {
    turns.iter().filter_map(|(direct, attention)| (*attention == DirectsAttention::Working).then_some(direct))
}

pub(super) fn direct_turns(db: &Connection, project: ProjectId, online: &[String]) -> Result<Vec<(DirectAssignment, DirectsAttention)>> {
    // Read only the current turn of each open manual Direct. Historical turns,
    // releases and the current list page cannot affect project navigation.
    let mut stmt = db.prepare("SELECT c.state, progress.phase, d.current_command_id IS NULL,
        d.root_command_id IS NULL,
        d.preparation_failed OR (c.state='pending' AND p.paused) IS TRUE
            OR EXISTS (SELECT 1 FROM session_closures sc WHERE sc.root_command_id=d.root_command_id)
            OR EXISTS (SELECT 1 FROM runtime_terminations rt WHERE rt.command_id=c.id)
            OR EXISTS (SELECT 1 FROM controls control WHERE control.stream_id=c.stream_id
                AND control.state<>'released') AS blocked,
        COALESCE(c.runner_id=$3 OR c.runner_id=ANY($2::text[]),false) AS online,
        EXISTS (SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','rejected')
            AND NOT (q.state='pending' AND q.orchestration_note=$4)
            AND NOT EXISTS (SELECT 1 FROM question_native n WHERE n.question_id=q.id
                AND n.permission_action=convert_to($5,'UTF8'))) AS needs_input,
        d.id,d.root_command_id,d.reference,d.current_command_id
        FROM directs d JOIN active_projects p ON p.id=d.project_id
        LEFT JOIN commands c ON c.id=d.current_command_id
        LEFT JOIN command_progress progress ON progress.command_id=c.id
        WHERE d.project_id=$1 AND NOT d.deleted AND NOT d.release_agent AND d.state<>'archived'")?;
    let turns = stmt.query_map(params![project.to_string(), online.to_vec(), FACTORY_EXECUTOR_ID,
        QUESTION_AUTOMATION_PENDING, FACTORY_HANDOFF_ACTION], |row| {
        let turn = DirectTurn {
            state: row.get(0)?, phase: row.get(1)?, no_turn: row.get(2)?, preparing: row.get(3)?,
            blocked: row.get(4)?, online: row.get(5)?, needs_input: row.get(6)?,
        };
        let direct = DirectAssignment {
            id: row.get::<_, String>(7)?.parse().map_err(|_| pg::Error::Conversion)?,
            root: row.get::<_, Option<String>>(8)?.map(|root| root.parse()).transpose().map_err(|_| pg::Error::Conversion)?,
            reference: row.get(9)?,
            title: None,
        };
        Ok((direct, turn, row.get::<_, Option<String>>(10)?))
    })?.collect::<pg::Result<Vec<_>>>()?;
    let ids = turns.iter().filter_map(|(_,_,id)| id.clone()).collect::<Vec<_>>();
    let decisions = super::directs::completed_decisions(db, &ids)?;
    Ok(turns.into_iter().map(|(direct, mut turn, id)| {
        turn.needs_input |= id.is_some_and(|id| decisions.contains(&id));
        (direct, turn.attention())
    }).collect())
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

impl DirectTurn {
    fn attention(&self) -> DirectsAttention {
        use DirectsAttention::*;
        let state = self.state.as_deref();
        let phase = self.phase.as_deref();
        if self.no_turn { return Idle; }
        if self.blocked || state == Some("failed") {
            return Idle;
        }
        if self.needs_input
            || state == Some("accepted") && phase == Some("waiting_input") {
            return NeedsInput;
        }
        if self.online && (state == Some("pending") || self.preparing && state == Some("succeeded")
            || state == Some("accepted") && matches!(phase, None | Some("starting" | "running" | "finalizing" | "succeeded" | "failed" | "interrupted"))) {
            Working
        } else {
            Idle
        }
    }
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

fn overview_visible_states_sql() -> String {
    TicketState::ALL.iter().filter(|state|state.visible_overview_column().is_some())
        .map(|state|format!("'{}'",state.code())).collect::<Vec<_>>().join(",")
}

fn project_picker_sql() -> String {
    let ranks=overview_pill_rank_sql();
    let deadlines=overview_wait_deadline_sql();
    let visible=overview_visible_states_sql();
    // Background-only, one set-based pass for the active project catalogue.
    // Requests select their bounded metadata page without touching tickets.
    format!("WITH selected_projects AS MATERIALIZED (
        SELECT id,rowid,revision,name,key,created_ms,paused,max_sessions,logo_digest
        FROM projects WHERE NOT deleted
        ), attention AS MATERIALIZED (
        SELECT t.project_id,max(CASE t.status {ranks} END) AS rank,
            min(CASE t.status {deadlines} END) AS deadline
        FROM selected_projects selected JOIN tickets t ON t.project_id=selected.id
        WHERE t.status IN ({visible})
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
        GROUP BY t.project_id)
        SELECT p.id,p.revision,p.name,p.key,p.created_ms,p.paused,p.max_sessions,
            p.logo_digest IS NOT NULL,a.rank,a.deadline
        FROM selected_projects p LEFT JOIN attention a ON a.project_id=p.id
        ORDER BY p.rowid,p.id")
}

fn overview_attention_from_rank(rank: Option<i32>) -> (Option<OverviewAttention>, bool) {
    let attention = rank.map(|rank| match rank {
        6 => OverviewAttention::Blocked,
        5 | OVERVIEW_ACCEPTANCE_RANK => OverviewAttention::Questions,
        OVERVIEW_WORKING_RANK => OverviewAttention::Working,
        OVERVIEW_WAITING_RANK => OverviewAttention::Waiting,
        _ => OverviewAttention::Completed,
    });
    (attention, rank == Some(OVERVIEW_ACCEPTANCE_RANK))
}

fn overview_pill_rank_sql() -> String {
    TicketState::ALL.iter().filter(|state|state.visible_overview_column().is_some())
        .map(|state| {
            let rank=match state.pill_status() {
                "error"=>6,"user" if state.permits("accept")=>OVERVIEW_ACCEPTANCE_RANK,"user"=>5,
                "working"=>OVERVIEW_WORKING_RANK,"technical"=>OVERVIEW_WAITING_RANK,"ready"=>1,
                status=>unreachable!("Hidden overview pill status: {status}"),
            };
            format!("WHEN '{}' THEN {rank}",state.code())
        }).collect::<Vec<_>>().join(" ")
}

fn overview_wait_deadline_sql() -> String {
    TicketState::ALL.iter().filter(|state| state.visible_overview_column().is_some())
        .filter_map(|state| state.wait_yellow_after_ms().map(|limit|
            format!("WHEN '{}' THEN t.state_changed_ms + {limit}", state.code())))
        .collect::<Vec<_>>().join(" ")
}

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

fn session_page(tx: &Transaction<'_>,query: &ViewQuery,project: Option<ProjectId>) -> Result<SessionPage> {
    let mut scope=String::from("FROM (
        SELECT 'run' AS kind,c.id,c.created_ms AS created,
            (EXISTS(SELECT 1 FROM session_closures sc WHERE sc.root_command_id=
                COALESCE(a.continuation_root,c.id))
            OR EXISTS(SELECT 1 FROM runtime_terminations rt WHERE rt.command_id=c.id AND rt.state='stopped')
            OR ((COALESCE(a.read_only,false) OR a.role='merger')
                AND c.state IN ('succeeded','failed'))) AS archived
        FROM commands c JOIN streams s ON s.id=c.stream_id
        LEFT JOIN command_agents a ON a.command_id=c.id WHERE s.project_id=$1
        AND c.kind='run_agent' AND $2<>'directs'
        AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id)
        AND ($2='all'
            OR ($2='activity' AND a.role IN ('supervisor','memorizer','orchestrator-memory','orchestrator','orchestrator-question'))
            OR ($2='orchestrator' AND a.role IN ('orchestrator','orchestrator-question'))
            OR ($2='memorizer' AND a.role='orchestrator-memory')
            OR a.role=$2)
        AND NOT EXISTS(SELECT 1 FROM commands newer LEFT JOIN command_agents na ON na.command_id=newer.id
            WHERE COALESCE(na.continuation_root,newer.id)=COALESCE(a.continuation_root,c.id)
            AND newer.rowid>c.rowid)
        UNION ALL
        SELECT 'direct',d.id,d.created_ms,d.state='archived'
        FROM directs d WHERE NOT d.deleted AND d.project_id=$1 AND $2 IN ('all','directs')
            AND NOT d.release_agent
        ) page WHERE true");
    let mut values=params![project.map(|id|id.to_string()),query.role];
    // Session titles are list metadata in excerpts, not prompt bodies. Search
    // is applied in SQL before limiting the page.
    if !query.q.is_empty() {
        values.push(crate::database::ToValue::to_value(&query.q));
        let q = values.len();
        let title_join=super::directs::TITLE_JOIN;
        scope.push_str(&format!(" AND (EXISTS(SELECT 1 FROM directs d {title_join} WHERE page.kind='direct' AND d.id=page.id
            AND (strpos(factory_archive_lower(d.reference),factory_archive_lower(${q}))>0
                OR strpos(factory_archive_lower(direct_title.title),factory_archive_lower(${q}))>0))
            OR EXISTS(SELECT 1 FROM commands c JOIN excerpts e ON e.command_id=c.id
            WHERE page.kind='run' AND c.id=page.id
            AND strpos(factory_archive_lower(COALESCE(e.session_title,'')),
                factory_archive_lower(${q}))>0))"));
    }
    // Both tabs use the same project/role/search predicate as the rows, before
    // adding the selected bucket and cursor. The transaction shares one snapshot.
    let counts=if matches!(query.role.as_str(),"directs"|"activity"|"supervisor"|"memorizer"|"orchestrator") {
        Some(tx.query_row(&format!("SELECT count(*) FILTER (WHERE NOT archived),
            count(*) FILTER (WHERE archived) {scope}"),values.clone(),|row|Ok(ActivityCounts {
                active:row.get(0)?,archive:row.get(1)?,
            }))?)
    } else {None};
    values.push(crate::database::ToValue::to_value(&query.closed));
    let mut sql=format!("SELECT kind,id,created::text AS created_value {scope} AND archived=${}::boolean",values.len());
    if let (Some(time),Some(id))=(query.before_key,query.before_id.as_ref()) {
        let operator=if query.reverse {">"} else {"<"};
        sql.push_str(&format!(" AND (created,id){operator}(${}::bigint,${})",values.len()+1,values.len()+2));
        values.push(crate::database::ToValue::to_value(&time));
        values.push(crate::database::ToValue::to_value(id));
    }
    let limit=query.page_size.unwrap_or(PAGE_SIZE);
    let order=if query.reverse {"ASC"} else {"DESC"};
    sql.push_str(&format!(" ORDER BY created {order},id {order} LIMIT {}",limit+1));
    let mut statement=tx.prepare(&sql)?;
    let mut rows=statement.query_map(values,|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,
        row.get::<_,String>(2)?.parse::<u64>().map_err(|_|pg::Error::Conversion)?)))?
        .collect::<std::result::Result<Vec<_>,_>>()?;
    let more=rows.len()>limit;
    if more {rows.pop();}
    if query.reverse {rows.reverse();}
    let first=rows.first().map(|(_,id,time)|PageCursor {id:id.clone(),sort_key:*time});
    let last=rows.last().map(|(_,id,time)|PageCursor {id:id.clone(),sort_key:*time});
    let previous=first.filter(|_|if query.reverse {more} else {query.before_id.is_some()});
    let next=last.filter(|_|if query.reverse {query.before_id.is_some()} else {more});
    let direct_ids=rows.iter().filter(|(kind,_,_)|kind=="direct").map(|(_,id,_)|id.clone()).collect::<Vec<_>>();
    let directs=super::workflow_storage::directs_for_ids(tx,direct_ids)?;
    let ids=rows.iter().filter(|(kind,_,_)|kind=="run").map(|(_,id,_)|id.clone())
        .chain(directs.iter().filter_map(|d|d.current_command_id).map(|id|id.to_string())).collect::<Vec<_>>();
    let commands=super::command_storage::list_select(tx,"SELECT c.id FROM commands c
        WHERE c.id=ANY($1::text[]) ORDER BY c.rowid",[ids])?;
    Ok(SessionPage {commands,directs,next,previous,counts})
}

fn overview_integration_activity(db: &Connection, tickets: &[String])
    -> Result<std::collections::BTreeMap<TicketId,IntegrationPreview>> {
    // Same source identity as integration_transition; never borrow the project's
    // head-of-queue or another intent's Integrator. All data is already stored.
    let rows=db.prepare("SELECT t.id,
        CASE WHEN i.status='conflict' AND mc.state IN ('pending','accepted') THEN mc.id END,
        g.sequence,substring(string_agg(a.value,' ' ORDER BY a.position) FROM 1 FOR 321)
        FROM tickets t JOIN commands c ON c.id=t.execution_command
        LEFT JOIN command_agents owner ON owner.command_id=c.id
        LEFT JOIN command_agents parent ON parent.command_id=owner.merge_parent
        JOIN project_integrations i ON i.project_id=t.project_id
            AND i.command_id=COALESCE(owner.merge_source,parent.merge_source,owner.approved_publication_source,c.id)
        LEFT JOIN commands mc ON mc.id=COALESCE(i.merger_command,i.merger_prepare)
        LEFT JOIN LATERAL (SELECT sequence FROM project_merger_git_operations
            WHERE project_id=i.project_id AND integration_sequence=i.sequence AND integration_step IS NULL
            ORDER BY sequence DESC LIMIT 3) g ON true
        LEFT JOIN project_merger_git_arguments a ON a.operation_sequence=g.sequence AND a.position>=6
        WHERE t.id=ANY($1::text[]) AND i.status<>'integrated'
        GROUP BY t.id,i.status,mc.state,mc.id,g.sequence ORDER BY t.id,g.sequence")?
        .query_map([tickets.to_vec()],|row|Ok((row.get::<_,String>(0)?,
            row.get::<_,Option<String>>(1)?,row.get::<_,Option<String>>(3)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut result=std::collections::BTreeMap::<TicketId,IntegrationPreview>::new();
    for (ticket,command,line) in rows {
        let activity=result.entry(ticket.parse().map_err(|_|StoreError::Internal)?).or_default();
        activity.command=command.map(|id|id.parse().map_err(|_|StoreError::Internal)).transpose()?;
        if let Some(line)=line.filter(|line|!line.is_empty()) {
            activity.git_commands.push(format!("$ git {}",if line.chars().count()>320 {
                line.chars().take(320).chain(std::iter::once('…')).collect::<String>()
            } else {line}));
        }
    }
    Ok(result)
}

fn intent_integration(db: &crate::database::Transaction<'_>, ticket: &IntentRow) -> Result<Option<IntentIntegration>> {
    let Some(execution) = ticket.execution_command else { return Ok(None); };
    // Same reviewed-source relation used by integration_transition. Never
    // select the head of the project's queue for an individual Intent.
    let selected = db.query_row("SELECT i.sequence,p.paused
        FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
        JOIN project_integrations i ON i.command_id=COALESCE(a.merge_source,parent.merge_source,a.approved_publication_source,c.id)
        JOIN active_projects p ON p.id=i.project_id WHERE c.id=$1 AND i.project_id=$2",
        params![execution.to_string(),ticket.project_id.to_string()],
        |r| Ok((r.get::<_,u64>(0)?,r.get::<_,bool>(1)?))).optional()?;
    let Some((sequence,paused)) = selected else { return Ok(None); };
    let progress = super::project_integrations::integration_progress(db,ticket.project_id,paused,None,Some(sequence))?
        .ok_or(StoreError::Internal)?;
    // Keep logical merge steps, not repository setup or ancestry probes that
    // returned false. A successful ancestry check also covers fast-forwards.
    // commands.created_ms is NUMERIC(20,0), so UNION promotes every timestamp
    // to NUMERIC. Sort numerically but read the full unsigned value as text.
    let prefix = format!("{PERSONAL_MERGER_PREFIX}{sequence} ").into_bytes();
    let mut steps = db.prepare("WITH timeline AS (
        SELECT g.finished_ms AS at_ms, 0 AS rank, g.sequence AS serial, 'git' AS kind,
            arg.value AS detail, g.exit_code, g.spawn_failed,
            substring(o.stdout FROM 1 FOR 384) AS log, NULL::text AS validation_log_run,
            g.sequence AS git_log_sequence, substring(o.stderr FROM 1 FOR 384) AS stderr,
            COALESCE(o.truncated OR octet_length(o.stdout)>384 OR octet_length(o.stderr)>384,false) AS cut
        FROM project_merger_git_operations g JOIN project_merger_git_arguments arg
           ON arg.operation_sequence=g.sequence AND arg.position=6
        LEFT JOIN project_merger_git_output o ON o.operation_sequence=g.sequence
        WHERE g.project_id=$2 AND g.integration_sequence=$1 AND (arg.value IN ('merge-tree','commit-tree','log')
            OR (arg.value='merge-base' AND g.exit_code=0) OR g.spawn_failed)
        UNION ALL
        SELECT g.started_ms, CASE g.integration_step WHEN 'conflict' THEN 1 WHEN 'handoff' THEN 3 ELSE 5 END,
             g.sequence,g.integration_step,g.commit_oid,NULL,false,convert_to(g.blocker,'UTF8'),NULL,NULL,NULL,false
        FROM project_merger_git_operations g WHERE g.project_id=$2 AND g.integration_sequence=$1
            AND g.integration_step IN ('conflict','handoff','factory_merged')
        UNION ALL
        SELECT c.created_ms,2,c.rowid,'agent',
             CASE WHEN c.state='accepted' AND NOT e.prompt_admitted THEN 'pending' ELSE c.state END,NULL,false,NULL,NULL,NULL,NULL,false
        FROM factory_merger_executions e JOIN command_agents a ON a.command_id=e.command_id
            JOIN commands c ON c.id=e.command_id
        WHERE e.project_id=$2 AND a.role='merger'
            AND substring(a.prompt_utf8 from 1 for octet_length($3::bytea))=$3
        UNION ALL
         SELECT COALESCE(v.finished_ms,GREATEST(v.queued_ms,v.started_ms)),4,v.sequence,v.state,v.commit_oid,NULL,false,
             substring(v.log_utf8 FROM 1 FOR 4096),CASE WHEN octet_length(v.log_utf8)>4096 THEN v.id END,NULL,NULL,false
        FROM project_validation_runs v WHERE v.integration=$1
      ) SELECT at_ms::text AS at_ms_text,kind,detail,exit_code,spawn_failed,log,validation_log_run,git_log_sequence,stderr,cut FROM timeline
        ORDER BY at_ms DESC,rank DESC,serial DESC LIMIT 64")?
        .query_map(params![sequence,ticket.project_id.to_string(),prefix], |r| {
            use IntentIntegrationEvent::*;
            let kind:String = r.get(1)?;
            let detail:String = r.get(2)?;
            let event = match kind.as_str() {
                "git" => Git {operation:detail,exit_code:r.get(3)?,spawn_failed:r.get(4)?},
                "conflict" => Conflict,
                "agent" => Agent {state:super::command_storage::read_state(&detail)?},
                "handoff" => Candidate {commit:detail},
                "factory_merged" => Integrated {commit:detail},
                state => Validation {state:state.into(),commit:detail},
            };
            let at_ms = r.get::<_,String>(0)?.parse().map_err(|_| pg::Error::Conversion)?;
             let validation_log_run=r.get::<_,Option<String>>(6)?
                 .map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?;
             let log=r.get::<_,Option<Vec<u8>>>(5)?.map(|bytes| integration_log_preview(&bytes));
             let log=match (&event,log) {
                 (Git{..},Some(stdout))=>{
                     let stderr=integration_log_preview(&r.get::<_,Vec<u8>>(8)?);
                     let mut preview=super::git_journal::output_preview(&stdout,&stderr);
                     if r.get::<_,bool>(9)? && !preview.ends_with("\n…") {preview.push_str("\n…");}
                     Some(preview)
                 },
                 (Validation{commit,..},Some(log)) if !log.is_empty()=>Some(format!("{commit}\n\n{log}")),
                 (_,Some(log)) if log.is_empty()=>None,
                 (_,log)=>log,
             };
             Ok(IntentIntegrationStep {at_ms,event,log,validation_log_run,git_log_sequence:r.get(7)?})
        })?.collect::<pg::Result<Vec<_>>>()?;
    steps.reverse();
    let timeline=Some(super::project_merger::integration_view(db,ticket.project_id,sequence)?);
    Ok(Some(IntentIntegration {progress,steps,timeline}))
}

fn integration_log_preview(bytes: &[u8]) -> String {
    // The byte budget can end in the middle of a UTF-8 character.
    match std::str::from_utf8(bytes) {
        Ok(text)=>text.to_owned(),
        Err(error) if error.error_len().is_none()=>String::from_utf8_lossy(&bytes[..error.valid_up_to()]).into_owned(),
        Err(_)=>String::from_utf8_lossy(bytes).into_owned(),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/desktop_reads/tests.rs"]
mod tests;
