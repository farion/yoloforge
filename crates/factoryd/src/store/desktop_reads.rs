//! Indexed, bounded reads; never build a global snapshot and filter afterwards.
use super::*;
use factory_protocol::desktop_reads::*;

// Reuse the existing archive membership rule; do not introduce a second
// persisted classification or a synchronization mechanism.
const BUCKET_SQL: &str = "CASE
    WHEN EXISTS(SELECT 1 FROM archived_intents a WHERE a.id=t.id) THEN 'archive'
    WHEN t.status='draft' THEN 'draft'
    ELSE 'active' END";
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
     t.status,EXISTS(SELECT 1 FROM project_releases release
         WHERE release.project_id=t.project_id AND release.active=1) AS release_active,
     t.state_changed_ms,t.draft,t.execution_command,t.requested_session,t.requested_runner,
    CASE WHEN t.status='state_unresolved' THEN
        'Altzustand nicht eindeutig. Originalverlauf und gespeicherten Arbeitsstand öffnen und prüfen; anschließend ausdrücklich Zustand klären oder abbrechen. Originalnotiz bleibt in den Details erhalten.'
        WHEN char_length(t.routing_note)>320 THEN left(t.routing_note,319)||'…'
        ELSE t.routing_note END AS routing_note,
    t.priority,t.created_ms,t.updated_ms,COALESCE(inputs.attachment_count,0) AS attachment_count";

fn intent_row(row: &pg::Row) -> pg::Result<IntentRow> {
    Ok(IntentRow {
        id:row.get::<_,String>("id")?.parse().map_err(|_|pg::Error::Conversion)?,
        project_id:row.get::<_,String>("project_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        revision:Revision(row.get("revision")?),key:row.get("key")?,title:row.get("title")?,
        intent_title:row.get("intent_title")?,has_prompt:row.get("has_prompt")?,preview:row.get("preview")?,
        status:release_wait_status(
            super::relational::read_status(&row.get::<_,String>("status")?).map_err(|_|pg::Error::Conversion)?,
            row.get("release_active")?),
        state_changed_unix_ms:row.get("state_changed_ms")?,
        draft:row.get("draft")?,execution_command:row.get::<_,Option<String>>("execution_command")?
            .map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        requested_session:row.get::<_,Option<String>>("requested_session")?
            .map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        requested_runner:row.get::<_,Option<String>>("requested_runner")?
            .map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        routing_note:row.get("routing_note")?,priority:row.get("priority")?,
        created_unix_ms:row.get("created_ms")?,updated_unix_ms:row.get("updated_ms")?,
        attachment_count:row.get("attachment_count")?,
    })
}

// Project release ownership is already stored relationally. Project this
// temporary gate on public reads, never overwrite the queued business state:
// after release completion the original state and its actions return at once.
fn release_wait_status(status:TicketState,release_active:bool)->TicketState {
    if release_active && matches!(status,TicketState::Backlog|TicketState::Ready
        |TicketState::DispatchWaiting|TicketState::DispatchRetry
        |TicketState::WaitingRunner|TicketState::WaitingSource|TicketState::WaitingSession
        |TicketState::DiscussionQueued|TicketState::ImplementationQueued|TicketState::RecoveryQueued) {
        TicketState::WaitingRelease
    } else {status}
}

#[test]
fn stateless_release_wait_is_scoped_to_queued_work_and_automatically_clears() {
    for &state in TicketState::ALL {
        assert_eq!(release_wait_status(state,false),state);
        let projected=release_wait_status(state,true);
        if projected!=state {
            assert_eq!(projected,TicketState::WaitingRelease);
            assert_eq!(state.overview(),IntentOverviewColumn::Orchestrator);
        }
    }
    for state in [TicketState::Backlog,TicketState::Ready,TicketState::DiscussionQueued,
        TicketState::ImplementationQueued,TicketState::RecoveryQueued] {
        assert_eq!(release_wait_status(state,true),TicketState::WaitingRelease);
        assert_eq!(release_wait_status(state,false),state);
    }
    for state in [TicketState::Draft,TicketState::Dispatching,TicketState::InProgress,
        TicketState::Validating,TicketState::WaitingAcceptance,TicketState::Accepted,TicketState::Cancelled] {
        assert_eq!(release_wait_status(state,true),state);
    }
    assert!(ROW_SQL.contains("release.project_id=t.project_id AND release.active=1"));
}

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
const QUESTION_META_COLS: &str = "q.id,q.command_id,q.session_id,q.revision::text AS revision,
    q.state,q.answer_request,q.orchestration_note,q.external_id,q.kind,
    (SELECT factory_native_text(header) FROM question_legacy_items WHERE question_id=q.id AND question_position=0) AS first_header,
    COALESCE((SELECT factory_native_text(question_text) FROM question_legacy_items WHERE question_id=q.id AND question_position=0),
        (SELECT factory_native_text(title) FROM question_native WHERE question_id=q.id),
        (SELECT factory_native_text(title) FROM question_form_fields WHERE question_id=q.id AND field_position=0)) AS first_question";

pub struct DesktopRead {
    pub overview_counts: Option<OverviewCounts>,
    pub activity_counts: Option<ActivityCounts>,
    pub navigation: Option<NavigationCounts>,
    pub inbox_order: Vec<PageCursor>,
    pub previous: Option<PageCursor>,
    pub snapshot: DurableSnapshot,
    pub rows: Vec<IntentRow>,
    pub next: Option<PageCursor>,
    pub next_sequence: Option<u64>,
    pub counts: Vec<IntentCounts>,
    pub question_counts: std::collections::BTreeMap<CommandId,QuestionCounts>,
}

impl Store {
    pub fn desktop_view(&self, query: &ViewQuery) -> Result<DesktopRead> {
        let mut timing = DbTiming::new("desktop_view");
        if query.q.chars().count()>1024 || query.q.contains('\0')
            || query.page_size.is_some_and(|size|size==0 || size>PAGE_SIZE)
            || !matches!((query.before_key,query.before_id.as_ref()),(None,None)|(Some(0..=9223372036854775807),Some(_)))
             || query.before_sequence.is_some_and(|id|id>i64::MAX as u64)
             || (query.reverse && if query.view=="infrastructure" {query.before_sequence.is_none()} else {query.before_id.is_none()})
            || query.before_id.as_ref().is_some_and(|id|if query.view=="questions" {
                id.split_once('/').is_none_or(|(kind,id)|!matches!(kind,"question"|"problem"|"discussion"|"unresolved") || id.parse::<CommandId>().is_err())
            } else { id.parse::<CommandId>().is_err() })
            || !matches!(query.view.as_str(),""|"metadata"|"overview"|"tasks"|"sessions"|"questions"|"infrastructure"|"intent")
        {
            return Err(StoreError::Invalid("Invalid desktop query"));
        }
        let limit=query.page_size.unwrap_or(PAGE_SIZE);
        let mut next = None;
        let mut previous = None;
        let mut inbox_order=Vec::new();
        let mut next_sequence = None;
        let mut counts = Vec::new();
        let mut list_rows=Vec::new();
        let mut overview_counts = (query.view == "overview").then(OverviewCounts::default);
        let mut activity_counts = None;
        let mut question_counts=std::collections::BTreeMap::new();
        let mut snapshot = DurableSnapshot::default();
        let navigation;
        {
            let db = self.0.read().map_err(|_| StoreError::Internal)?;
            timing.acquired();
            snapshot.cursor = db.query_row("SELECT COALESCE(MAX(sequence),0) FROM events",[],|row| row.get(0))?;
            // Project selection metadata. Original project settings are fetched
            // only for the selected project, not for every project in the list.
            let mut statement=db.prepare("SELECT id,revision,name,key,created_ms,paused,max_sessions
                FROM projects WHERE NOT deleted AND (id=$1 OR id=$2 OR id IN
                    (SELECT id FROM projects WHERE NOT deleted ORDER BY rowid,id LIMIT 49))
                ORDER BY rowid,id")?;
            snapshot.projects=statement.query_map([
                query.navigation_project.or(query.project).map(|id|id.to_string()),
                query.direct.and(query.project).map(|id|id.to_string()),
            ],|r|Ok(Project {
                id:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                revision:Revision(r.get(1)?),name:r.get(2)?,key:r.get(3)?,
                created_unix_ms:r.get(4)?,paused:r.get(5)?,max_sessions:r.get(6)?,
                repository:String::new(),base_branch:String::new(),profile:Default::default(),
                deleted:false,logo:None,runner_mapping:None,setup:None,
                runner_bindings:Default::default(),mirrors:Default::default(),
             }))?.collect::<pg::Result<Vec<_>>>()?;
            navigation=query.navigation_project.or(query.project)
                .map(|project| navigation_counts(&db,project,query.overview_project)).transpose()?;
        }
        let project = query.project.or_else(|| (!matches!(query.view.as_str(),"overview"|"questions"|"infrastructure"))
            .then(||snapshot.projects.first().map(|p|p.id)).flatten());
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
            {
                let page = self.intent_list_selected(project,IntentQuery { bucket:query.bucket,q:query.q.clone(),
                    before_time:query.before_key,before_id:query.before_id.as_ref()
                         .map(|id|id.parse().map_err(|_|StoreError::Invalid("Invalid intent cursor"))).transpose()? },limit,query.reverse,overview_counts.as_mut())?;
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
                if let Some(project)=project { counts.push(self.intent_list_counts(project)?); }
            }
        }
        // Archived list rows need no live execution/profile/question/history
        // context. Opening an entry uses the explicit intent-context endpoint.
        if query.view=="tasks" && query.bucket==Bucket::Archive {
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            snapshot.token_totals.by_execution=usage::execution_totals(&db,
                &list_rows.iter().filter_map(|row|row.execution_command).collect::<Vec<_>>())?;
            snapshot.tickets.clear();
            return Ok(DesktopRead {overview_counts,activity_counts,navigation,snapshot,rows:list_rows,next,previous,next_sequence,counts,question_counts,inbox_order});
        }
        {
            let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
            let tx = db.read_transaction()?;
            let ids = snapshot.tickets.iter().filter_map(|t| t.execution_command)
                .map(|id| id.to_string()).collect::<Vec<_>>();
            if query.view=="questions" {
                let page=inbox_page(&tx,query,project)?;
                snapshot.questions=page.questions;
                snapshot.intent_problems=page.problems;
                snapshot.commands=page.commands;
                question_counts=page.counts;
                next=page.next;
                previous=page.previous;
                inbox_order=page.order;
                let command_ids=snapshot.commands.iter().map(|c|c.id.to_string()).collect::<Vec<_>>();
                list_rows=intent_rows(&tx,"SELECT t.id FROM tickets t
                    WHERE (t.execution_command=ANY($1::text[]) OR t.requested_session=ANY($1::text[])
                        OR t.id=ANY($2::text[]))
                    AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
                    ORDER BY t.rowid DESC,t.id DESC LIMIT 25",params![command_ids,page.tickets.iter().map(ToString::to_string).collect::<Vec<_>>()])?;
            } else if query.view=="sessions" {
                let page=session_page(&tx,query,project)?;
                snapshot.commands=page.commands;
                snapshot.directs=page.directs;
                next=page.next;
                previous=page.previous;
                activity_counts=page.activity_counts;
            } else if query.view=="infrastructure" {
                let mut sql = String::from("SELECT c.rowid,c.id FROM commands c
                    WHERE c.kind='run_agent' AND c.state IN ('pending','accepted')");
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
                let ids = ids.into_iter().chain(snapshot.intent_routing_commands.values().map(ToString::to_string))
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
                for command in super::command_storage::list_select(&tx,&format!("SELECT c.id FROM commands c
                    LEFT JOIN command_agents a ON a.command_id=c.id WHERE COALESCE(a.continuation_root,c.id)=$1
                    ORDER BY c.rowid DESC LIMIT {limit}"),[root.to_string()])? {
                    if !snapshot.commands.iter().any(|c| c.id==command.id) { snapshot.commands.push(command); }
                }
            }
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
            snapshot.compactions=super::compaction::latest_for_commands(&tx,
                &snapshot.commands.iter().map(|command|command.id).collect::<Vec<_>>())?;
            if query.view!="questions" {
                snapshot.questions = super::structured_storage::list_questions_metadata(
                    &tx,
                    &format!(
                        "SELECT {QUESTION_META_COLS} FROM questions q WHERE q.command_id=ANY($1::text[])
                         AND q.state<>'answered' ORDER BY q.rowid DESC LIMIT 25"
                    ),
                    [command_ids.clone()],
                )?;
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
            snapshot.token_totals=usage::observed_token_totals(&tx,&snapshot.commands)?;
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
            if let Some(project)=project { counts.push(self.intent_list_counts(project)?); }
        }
        snapshot.tickets.clear();
        Ok(DesktopRead {overview_counts,activity_counts,navigation,snapshot,rows:list_rows,next,previous,next_sequence,counts,question_counts,inbox_order})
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
            LEFT JOIN command_agents a ON a.command_id=c.id WHERE COALESCE(a.continuation_root,c.id)=$1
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
        commands.sort_by_key(|c| (c.created_unix_ms,c.id));
        let ids = commands.iter().map(|c| c.id.to_string()).collect::<Vec<_>>();
        let streams=super::relational::streams_for_ids(&tx,
            &commands.iter().map(|c|c.stream_id).collect::<Vec<_>>())?;
        let mut questions = super::structured_storage::query_questions(
            &tx,
            &format!("SELECT {} FROM questions q WHERE q.command_id=ANY($1::text[]) ORDER BY q.rowid DESC LIMIT 50",
                super::structured_storage::QUESTION_HEADER_COLS),
            [ids],
        )?;
        super::structured_storage::attach_question_receipt_times(&tx, &mut questions)?;
        tx.commit()?;
        Ok(IntentContext { intent:ticket,streams,commands,questions,next_before })
    }

    pub fn intent_list(&self, project: ProjectId, query: IntentQuery) -> Result<IntentPage> {
        self.intent_list_selected(Some(project),query,PAGE_SIZE,false,None)
    }

    fn intent_list_selected(&self, project: Option<ProjectId>, query: IntentQuery,limit: usize,reverse: bool,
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
        let mut filter = format!("FROM tickets t JOIN active_projects p ON p.id=t.project_id
             WHERE {} AND {BUCKET_SQL}=$2
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
             if project.is_some() {"t.project_id=$1"} else {"$1::text IS NULL"});
        use crate::database::ToValue;
        let mut values = vec![project.map(|id|id.to_string()).to_value(),query.bucket.as_str().to_value()];
        if query.bucket==Bucket::Draft {
            filter.push_str(" AND t.draft");
        }
        if !query.q.trim().is_empty() {
            values.push(query.q.to_value());
            filter.push_str(&format!(" AND ({SEARCH_SQL}) @@ websearch_to_tsquery('simple',${})", values.len()));
        }
        if let Some(counts) = overview_counts {
            use factory_core::IntentOverviewColumn::*;
            // Use the same membership predicate for the page and its totals.
            let hidden = TicketState::ALL.iter().filter(|state| state.visible_overview_column().is_none())
                .map(|state| state.code().to_owned()).collect::<Vec<_>>();
            values.push(hidden.to_value());
            filter.push_str(&format!(" AND t.status <> ALL(${}::text[])", values.len()));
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
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
            [project.to_string()], |row| row.get(0))?;
        if !exists { return Err(StoreError::NotFound); }
        let (active,draft,archive,version) = db.query_row(
            &format!("SELECT count(*) FILTER(WHERE bucket='active'),count(*) FILTER(WHERE bucket='draft'),
                count(*) FILTER(WHERE bucket='archive'),COALESCE(bit_xor(hashtextextended(id,revision)),0)
                FROM (SELECT t.id,t.revision,{BUCKET_SQL} AS bucket FROM tickets t WHERE t.project_id=$1
                    AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)) list"),
            [project.to_string()], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)))
            ?;
        Ok(IntentCounts { project_id: project,active,draft,archive,version })
    }
}

fn navigation_counts(db: &Connection, project: ProjectId, overview_project: Option<ProjectId>) -> Result<NavigationCounts> {
    let (intents,drafts)=db.query_row(&format!(
        "SELECT count(*) FILTER(WHERE bucket='active'),count(*) FILTER(WHERE bucket='draft')
         FROM (SELECT {BUCKET_SQL} AS bucket FROM tickets t
         JOIN active_projects p ON p.id=t.project_id WHERE t.project_id=$1
         AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)) list"),
        [project.to_string()],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let mut result=NavigationCounts {project_id:project,intents,drafts,..Default::default()};
    // Same membership as the unfiltered open inbox, without paging or loading
    // its forms, prompts, event bodies, or command records.
    let mut statement=db.prepare(&format!("{} SELECT kind,count(*) FROM candidates GROUP BY kind",inbox_candidates_sql()))?;
    for row in statement.query_map(params![project.to_string(),false,"all","",
        TicketState::SnapshotRetry.code(),TicketState::IntegrationRetry.code(),TicketState::DiscussionNeedsDecision.code()],
        |r|Ok((r.get::<_,String>(0)?,r.get::<_,usize>(1)?)))? {
        let (kind,count)=row?;
        match kind.as_str() {
            "question"=>result.questions=count,
            "problem"|"unresolved"=>result.problems+=count,
            "discussion"=>result.discussions=count,
            _=>return Err(StoreError::Internal),
        }
    }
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
                AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id AND (d.release_agent OR d.state='archived'))
        ) SELECT count(DISTINCT root) FILTER(WHERE working),
            count(DISTINCT root) FILTER(WHERE activity AND working),
            count(DISTINCT root) FILTER(WHERE activity AND NOT working) FROM live",
        [project.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    result.working_sessions=working;
    result.activity_working=activity_working;
    result.activity_open=activity_open;
    let ranks=overview_pill_rank_sql();
    let rank: Option<i32> = db.query_row(
        &format!("SELECT max(CASE t.status {ranks} END)
          FROM tickets t JOIN active_projects p ON p.id=t.project_id
          WHERE ($1::text IS NULL OR t.project_id=$1)
             AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)"),
        [overview_project.map(|id| id.to_string())], |r| r.get(0))?;
    result.overview_attention = rank.map(|rank| match rank {
        6 => OverviewAttention::Blocked, 4 | 5 => OverviewAttention::Questions,
        3 => OverviewAttention::Working, 2 => OverviewAttention::Waiting,
        _ => OverviewAttention::Completed,
    });
    result.overview_waiting_acceptance = rank == Some(4);
    Ok(result)
}

fn overview_pill_rank_sql() -> String {
    TicketState::ALL.iter().filter(|state|state.visible_overview_column().is_some())
        .map(|state| {
            let rank=match state.pill_status() {
                "error"=>6,"user" if state.permits("accept")=>4,"user"=>5,
                "working"=>3,"technical"=>2,"ready"=>1,
                status=>unreachable!("Hidden overview pill status: {status}"),
            };
            format!("WHEN '{}' THEN {rank}",state.code())
        }).collect::<Vec<_>>().join(" ")
}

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

struct InboxPage {
    tickets: Vec<TicketId>,
    order: Vec<PageCursor>,
    previous: Option<PageCursor>,
    commands: Vec<RunnerCommand>,
    questions: Vec<Question>,
    problems: Vec<IntentProblem>,
    counts: std::collections::BTreeMap<CommandId,QuestionCounts>,
    next: Option<PageCursor>,
}

fn inbox_candidates_sql() -> &'static str {
    // Page logical inbox entries, not individual form fields. Counts are SQL
    // aggregates; one real question is sufficient as the list's state anchor.
    // Forms/options are loaded only in the selected session context.
    "WITH candidates AS (
        SELECT 'question' AS kind,c.id,MAX(q.rowid) AS sort_key,
            (array_agg(q.id ORDER BY CASE WHEN q.state IN ('pending','rejected') THEN 0
                WHEN q.state='answer_queued' THEN 1 WHEN q.state='unknown' THEN 2 ELSE 3 END,
                q.rowid DESC))[1] AS source_id,c.id AS command_id,
            count(*) AS total,count(*) FILTER(WHERE q.state='answered') AS answered,
            count(*) FILTER(WHERE q.state='answer_queued') AS queued,
            count(*) FILTER(WHERE q.state IN ('pending','rejected')) AS needs_answer
        FROM questions q JOIN commands c ON c.id=q.command_id JOIN streams s ON s.id=c.stream_id
            JOIN question_native n ON n.question_id=q.id
            LEFT JOIN question_legacy_items l ON l.question_id=q.id AND l.question_position=0
            LEFT JOIN question_form_fields f ON f.question_id=q.id AND f.field_position=0
         WHERE ($1::text IS NULL OR s.project_id=$1) AND $3<>'problems'
            AND NOT (q.state='pending' AND q.orchestration_note='automation pending')
        GROUP BY c.id
        HAVING (NOT bool_or(q.state IN ('pending','rejected','answer_queued')))=$2::boolean
            AND ($4='' OR bool_or(strpos(factory_archive_lower(
                 COALESCE(factory_native_text(l.question_text),'')||' '||
                 COALESCE(factory_native_text(l.header),'')||' '||
                 COALESCE(factory_native_text(n.title),'')||' '||
                 COALESCE(factory_native_text(f.title),'')||' '||
                COALESCE(c.intent_key,'')),factory_archive_lower($4))>0))
        UNION ALL
        SELECT 'problem',t.id,e.sequence,e.sequence::text,e.command_id,0::bigint,0::bigint,0::bigint,0::bigint
        FROM events e JOIN tickets t ON t.id=e.aggregate_id
         WHERE ($1::text IS NULL OR t.project_id=$1) AND e.kind='intent.attention_required' AND $3<>'questions'
            AND t.status<>'state_unresolved'
            AND e.command_id IS NOT NULL
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
            AND NOT EXISTS(SELECT 1 FROM events newer WHERE newer.kind=e.kind AND newer.aggregate_id=e.aggregate_id
                AND newer.sequence>e.sequence AND newer.command_id=e.command_id)
            AND NOT COALESCE((NOT t.draft
                AND factory_intent_needs_attention(t.status)
                AND t.status NOT IN ($5,$6)
                AND NOT EXISTS(SELECT 1 FROM draft_resets r WHERE r.ticket_id=t.id
                    AND r.command_id=e.command_id AND r.completed=0)
                AND ((factory_intent_lifecycle(t.status) IN ('blocked','in_progress')
                    AND t.execution_command=e.command_id)
                    OR (e.solution='reassign_session' AND t.status='waiting_session'
                        AND t.execution_command IS NULL
                        AND t.requested_session=e.command_id))),false)=$2::boolean
            AND ($4='' OR strpos(factory_archive_lower(COALESCE(factory_native_text(e.reason),'')||' '||
                t.key||' '||t.title),
                factory_archive_lower($4))>0)
        UNION ALL
        SELECT 'unresolved',t.id,t.rowid,t.id,NULL::text,0::bigint,0::bigint,0::bigint,0::bigint
        FROM tickets t
         WHERE ($1::text IS NULL OR t.project_id=$1) AND $3<>'questions' AND NOT $2::boolean
            AND factory_intent_needs_attention(t.status) AND NOT t.draft
            AND t.status<>'discussion_needs_decision'
            AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=t.execution_command
                AND q.state IN ('pending','rejected','answer_queued'))
            AND (t.status='state_unresolved' OR NOT EXISTS(
                SELECT 1 FROM events e WHERE e.aggregate_id=t.id
                AND e.kind='intent.attention_required' AND e.command_id=t.execution_command))
            AND NOT EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=t.id
                AND e.kind='intent.attention_required' AND e.solution='reassign_session'
                AND e.command_id=t.requested_session AND t.status='waiting_session')
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
            AND ($4='' OR strpos(factory_archive_lower(t.key||' '||t.title),
                factory_archive_lower($4))>0)
        UNION
        SELECT 'discussion',c.id,c.rowid,c.id,c.id,0::bigint,0::bigint,0::bigint,0::bigint
        FROM tickets t JOIN commands c ON c.id=t.execution_command
        JOIN command_agents a ON a.command_id=c.id LEFT JOIN command_progress progress ON progress.command_id=c.id
         WHERE ($1::text IS NULL OR t.project_id=$1) AND $3<>'problems' AND $2::boolean=false
            AND t.status=$7
            AND a.discussion
            AND (c.state='succeeded' OR progress.phase='waiting_input')
            AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id)
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
            AND NOT EXISTS(SELECT 1 FROM session_closures sc WHERE sc.root_command_id=
                COALESCE(a.continuation_root,c.id))
            AND ($4='' OR strpos(factory_archive_lower(t.key||' '||
                t.title||' '||COALESCE(t.prompt,'')),
                factory_archive_lower($4))>0)
         ) "
}

fn inbox_page(tx: &Transaction<'_>,query: &ViewQuery,project: Option<ProjectId>) -> Result<InboxPage> {
    let mut sql=String::from(inbox_candidates_sql());
    sql.push_str("SELECT kind,kind||'/'||id AS list_id,sort_key,source_id,command_id,total,answered,queued,needs_answer
         FROM candidates WHERE true");
    let mut values=params![project.map(|id|id.to_string()),query.closed,query.inbox,query.q,
        TicketState::SnapshotRetry.code(),TicketState::IntegrationRetry.code(),TicketState::DiscussionNeedsDecision.code()];
    if let (Some(key),Some(id))=(query.before_key,query.before_id.as_ref()) {
        values.push(crate::database::ToValue::to_value(&key));
        values.push(crate::database::ToValue::to_value(id));
        sql.push_str(if query.reverse {" AND (sort_key,kind||'/'||id)>($8::bigint,$9)"} else {" AND (sort_key,kind||'/'||id)<($8::bigint,$9)"});
    }
    let limit=query.page_size.unwrap_or(PAGE_SIZE);
    let order=if query.reverse {"ASC"} else {"DESC"};
    sql.push_str(&format!(" ORDER BY sort_key {order},list_id {order} LIMIT {}",limit+1));
    let mut statement=tx.prepare(&sql)?;
    let mut rows=statement.query_map(values,|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,
        row.get::<_,u64>(2)?,row.get::<_,String>(3)?,row.get::<_,Option<String>>(4)?,
        QuestionCounts {total:row.get(5)?,answered:row.get(6)?,queued:row.get(7)?,needs_answer:row.get(8)?})))?
        .collect::<std::result::Result<Vec<_>,_>>()?;
    let more=rows.len()>limit;
    if more {rows.pop();}
    if query.reverse {rows.reverse();}
    let first=rows.first().map(|(_,id,key,_,_,_)|PageCursor {id:id.clone(),sort_key:*key});
    let last=rows.last().map(|(_,id,key,_,_,_)|PageCursor {id:id.clone(),sort_key:*key});
    let previous=first.filter(|_|if query.reverse {more} else {query.before_id.is_some()});
    let next=last.filter(|_|if query.reverse {query.before_id.is_some()} else {more});
    let order=rows.iter().map(|(_,id,key,_,_,_)|PageCursor {id:id.clone(),sort_key:*key}).collect();
    let mut counts=std::collections::BTreeMap::new();
    let mut question_ids=Vec::new();
    let mut sequences=Vec::new();
    let mut command_ids=std::collections::BTreeSet::new();
    let mut tickets=Vec::new();
    for (kind,_,_,source,command,count) in rows {
        if kind=="unresolved" {
            tickets.push(source.parse().map_err(|_|StoreError::Internal)?);
            continue;
        }
        let command=command.ok_or(StoreError::Internal)?;
        let id=command.parse::<CommandId>().map_err(|_|StoreError::Internal)?;
        command_ids.insert(id.to_string());
        match kind.as_str() {
            "question"=>{question_ids.push(source);counts.insert(id,count);},
            "problem"=>sequences.push(source),
            _=>{},
        }
    }
    let questions=super::structured_storage::list_questions_metadata(
        tx,
        &format!("SELECT {QUESTION_META_COLS} FROM questions q WHERE q.id=ANY($1::text[]) ORDER BY q.rowid"),
        [question_ids],
    )?;
    let mut statement=tx.prepare(
        "SELECT COALESCE(ticket_id,aggregate_id) AS ticket_id,command_id,reason,solution,mcp_blocker_id,mcp_blocker_optional
         FROM events WHERE sequence=ANY($1::bigint[]) ORDER BY sequence DESC"
    )?;
    let problems=statement.query_map([sequences],super::structured_storage::problem_from_event_row)?
        .collect::<pg::Result<Vec<_>>>()?;
    let commands=super::command_storage::list_select(tx,"WITH chosen AS MATERIALIZED(SELECT c.id,
            COALESCE(a.continuation_root,c.id) AS root FROM commands c
            LEFT JOIN command_agents a ON a.command_id=c.id WHERE c.id=ANY($1::text[])),
        ids AS(SELECT id FROM chosen UNION SELECT(SELECT c.id FROM commands c
            LEFT JOIN command_agents a ON a.command_id=c.id
            WHERE COALESCE(a.continuation_root,c.id)=chosen.root
            ORDER BY c.rowid DESC LIMIT 1) FROM chosen)
        SELECT c.id FROM commands c WHERE c.id IN(SELECT id FROM ids) ORDER BY c.rowid",
        [command_ids.into_iter().collect::<Vec<_>>()])?;
    Ok(InboxPage {tickets,commands,questions,problems,counts,next,previous,order})
}

struct SessionPage {
    commands: Vec<RunnerCommand>,
    directs: Vec<factory_protocol::directs::Direct>,
    next: Option<PageCursor>,
    previous: Option<PageCursor>,
    activity_counts: Option<ActivityCounts>,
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
        AND c.kind='run_agent'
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
        FROM directs d WHERE d.project_id=$1 AND $2 IN ('all','directs')
            AND NOT d.release_agent
        ) page WHERE true");
    let mut values=params![project.map(|id|id.to_string()),query.role];
    // Session titles are list metadata in excerpts, not prompt bodies. Search
    // is applied in SQL before limiting the page.
    if !query.q.is_empty() {
        values.push(crate::database::ToValue::to_value(&query.q));
        let q = values.len();
        scope.push_str(&format!(" AND (EXISTS(SELECT 1 FROM directs d WHERE d.id=page.id
            AND strpos(factory_archive_lower(d.reference),factory_archive_lower(${q}))>0)
            OR EXISTS(SELECT 1 FROM commands c JOIN excerpts e ON e.command_id=c.id
            WHERE (c.id=page.id OR c.id=(SELECT d.current_command_id FROM directs d WHERE d.id=page.id))
            AND strpos(factory_archive_lower(COALESCE(e.session_title,'')),
                factory_archive_lower(${q}))>0))"));
    }
    // Both tabs use the same project/role/search predicate as the rows, before
    // adding the selected bucket and cursor. The transaction shares one snapshot.
    let activity_counts=if matches!(query.role.as_str(),"activity"|"supervisor"|"memorizer"|"orchestrator") {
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
    Ok(SessionPage {commands,directs,next,previous,activity_counts})
}

#[cfg(test)]
mod tests {
    #[test]
    fn stateless_overview_pill_ranks_put_questions_before_acceptance() {
        let sql=super::overview_pill_rank_sql();
        for &state in factory_core::TicketState::ALL {
            let prefix=format!("WHEN '{}' THEN ",state.code());
            assert_eq!(sql.contains(&prefix),state.visible_overview_column().is_some(),"{}",state.code());
        }
        for (code,rank) in [("ready",1),("waiting_runner",2),("in_progress",3),
            ("waiting_acceptance",4),("target_main_confirmed",4),("merger_exhausted",5),("blocked",6)] {
            assert!(sql.contains(&format!("WHEN '{code}' THEN {rank}")));
        }
    }

    use super::*;

    #[test]
    fn project_activity_totals_follow_project_role_and_search_not_pagination() {
        let store=Store::open_test(std::path::Path::new(":memory:")).unwrap();
        let project=|name: &str|store.create_project(CreateProject {request_id:RequestId::new(),
            name:name.into(),key:None,logo:None,repository:"factory:managed".into(),
            base_branch:"main".into(),runner_mapping:None}).unwrap().id;
        let selected=project("Selected activity");
        let other=project("Foreign activity");
        let mut db=store.0.get().unwrap();
        let tx=db.transaction().unwrap();
        let runner=RunnerId::new();
        let add_stream=|project: ProjectId| {
            let stream=StreamId::new();
            tx.execute("INSERT INTO streams(id,project_id,revision,goal,runner_id,ownership_epoch,branch,status,created_ms)
                VALUES($1,$2,1,'Activity',$3,1,'factory/activity','completed',1)",
                params![stream.to_string(),project.to_string(),runner.to_string()]).unwrap();
            stream
        };
        let stream=add_stream(selected);
        let foreign=add_stream(other);
        let add=|stream: StreamId, role: &str, state: &str, time: u64, root: Option<CommandId>, title: &str| {
            let id=CommandId::new();
            let command: RunnerCommand=serde_json::from_value(serde_json::json!({
                "id":id,"stream_id":stream,"runner_id":runner,"ownership_epoch":1,
                "kind":"run_agent","state":state,"created_unix_ms":time,"result":null,
                "agent_spec":{"role":role,"read_only":true,"prompt":"",
                    "continuation":root.map(|id|serde_json::json!({"root_command_id":id,"previous_command_id":id})),
                    "profile":{"toolchain":"","start_command":"","test_command":"","provider_id":"p","model_id":"m"}}
            })).unwrap();
            super::super::command_storage::insert(&tx,&command).unwrap();
            tx.execute("INSERT INTO excerpts(command_id,session_title,activity,session_id,revision,captured_ms,older_omitted)
                VALUES($1,$2,'idle',$3,1,1,false)",params![id.to_string(),title,command.session_id()]).unwrap();
            id
        };
        let root=add(stream,"supervisor","succeeded",1,None,"Matching old turn");
        add(stream,"supervisor","pending",2,Some(root),"Matching continuation");
        add(add_stream(selected),"orchestrator-memory","pending",3,None,"Other title");
        add(add_stream(selected),"supervisor","failed",4,None,"Matching history");
        add(add_stream(selected),"reviewer","pending",5,None,"Matching reviewer");
        add(foreign,"supervisor","pending",6,None,"Matching foreign project");
        tx.commit().unwrap();
        drop(db);

        let query=ViewQuery {view:"sessions".into(),project:Some(selected),role:"activity".into(),
            page_size:Some(1),..Default::default()};
        let first=store.desktop_view(&query).unwrap();
        assert_eq!(first.snapshot.commands.len(),1);
        assert_eq!(first.activity_counts,Some(ActivityCounts {active:2,archive:1}));
        let cursor=first.next.unwrap();
        let older=store.desktop_view(&ViewQuery {before_key:Some(cursor.sort_key),before_id:Some(cursor.id),
            ..query.clone()}).unwrap();
        assert_eq!(older.activity_counts,first.activity_counts);
        let archive=store.desktop_view(&ViewQuery {closed:true,..query.clone()}).unwrap();
        assert_eq!(archive.snapshot.commands.len(),1);
        assert_eq!(archive.activity_counts,first.activity_counts);
        let filtered=store.desktop_view(&ViewQuery {role:"supervisor".into(),q:"MATCHING".into(),
            ..query.clone()}).unwrap();
        assert_eq!(filtered.activity_counts,Some(ActivityCounts {active:1,archive:1}));
        let empty=store.desktop_view(&ViewQuery {q:"no match".into(),..query}).unwrap();
        assert!(empty.snapshot.commands.is_empty());
        assert_eq!(empty.activity_counts,Some(ActivityCounts::default()));
    }

    #[test]
    #[ignore = "Requires explicit permission to start a test database"]
    fn overview_and_active_list_keep_old_results_until_durable_acceptance() {
        let directory=tempfile::tempdir().unwrap();
        let store=Store::open_test(&directory.path().join("overview.db")).unwrap();
        let project=store.create_project(CreateProject {request_id:RequestId::new(),
            name:"Completed flow".into(),key:None,logo:None,repository:"factory:managed".into(),
            base_branch:"main".into(),runner_mapping:None}).unwrap();
        let create=|title:&str|store.create_ticket(CreateTicket {request_id:RequestId::new(),
            project_id:project.id,title:title.into(),description:String::new(),
            acceptance_criteria:String::new(),priority:1}).unwrap();
        let active=create("Active");
        let historical=create("Historical completion");
        let waiting=create("Waiting for acceptance");
        let db=store.0.get().unwrap();
        for (ticket,time) in [(&active,1),(&historical,2),(&waiting,3)] {
            db.execute("UPDATE tickets SET created_ms=$1 WHERE id=$2",
                params![time,ticket.id.to_string()]).unwrap();
        }
        db.execute("UPDATE tickets SET status='done' WHERE id=$1",[historical.id.to_string()]).unwrap();
        db.execute("UPDATE tickets SET status='waiting_acceptance',state_changed_ms=1 WHERE id=$1",
            [waiting.id.to_string()]).unwrap();
        db.execute("UPDATE projects SET paused=true WHERE id=$1",[project.id.to_string()]).unwrap();
        drop(db);
        let query=ViewQuery {view:"overview".into(),project:Some(project.id),
            page_size:Some(1),..Default::default()};
        let first=store.desktop_view(&query).unwrap();
        assert_eq!(first.rows.len(),1);
        assert_eq!(first.rows[0].id,waiting.id);
        assert_eq!(first.rows[0].status,TicketState::WaitingAcceptance);
        assert_eq!(first.rows[0].state_changed_unix_ms,1);
        assert_eq!(first.overview_counts,Some(OverviewCounts {
            orchestrator:1,acceptance:1,..Default::default()
        }));
        let cursor=first.next.unwrap();
        let next=store.desktop_view(&ViewQuery {before_key:Some(cursor.sort_key),before_id:Some(cursor.id),
            ..query.clone()}).unwrap();
        assert_eq!(next.rows.len(),1);
        assert_eq!(next.rows[0].id,active.id);
        assert_eq!(next.overview_counts,first.overview_counts);
        assert!(next.next.is_none());
        let tasks=store.desktop_view(&ViewQuery {view:"tasks".into(),..query.clone()}).unwrap();
        assert_eq!(tasks.rows[0].id,waiting.id);
        let before=store.desktop_snapshot_with_intent_archive().unwrap();
        assert!(before.tickets.iter().any(|t|t.id==waiting.id));
        assert!(!before.tickets.iter().any(|t|t.id==historical.id));
        let action=RunIntentAction {request_id:RequestId::new(),expected_revision:waiting.revision,action:IntentAction::Accept};
        assert!(store.run_intent_action(active.id, RunIntentAction {request_id:RequestId::new(),..action.clone()},None).is_err());
        let accepted=store.run_intent_action(waiting.id,action.clone(),None).unwrap();
        assert_eq!(accepted.status,TicketState::Accepted);
        assert_eq!(store.run_intent_action(waiting.id,action.clone(),None).unwrap().revision,accepted.revision);
        assert!(store.run_intent_action(waiting.id,RunIntentAction {request_id:RequestId::new(),..action},None).is_err());
        let after=store.desktop_view(&query).unwrap();
        assert_eq!(after.rows[0].id,active.id);
        assert_eq!(after.overview_counts.unwrap().acceptance,0);
        let archived=store.intent_list(project.id,IntentQuery {bucket:Bucket::Archive,..Default::default()}).unwrap();
        assert_eq!(archived.rows[0].id,waiting.id);
        assert_eq!(archived.rows[0].status,TicketState::Accepted);
        assert!(!store.desktop_snapshot_with_intent_archive().unwrap().tickets.iter().any(|t|t.id==waiting.id));
        assert_eq!(store.intent_context(waiting.id,None).unwrap().intent.status,TicketState::Accepted);
    }

    #[test]
    fn stateless_inbox_uses_the_same_actionable_states_as_the_desktop() {
        let sql=inbox_candidates_sql();
        assert!(sql.contains("NOT bool_or(q.state IN ('pending','rejected','answer_queued'))"));
        assert!(!sql.contains("bool_and(q.state='answered')"));
    }
    // Compile-only unless database tests are explicitly authorized.
    #[test]
    fn navigation_totals_are_project_scoped_and_independent_of_pages_filters_and_search() {
        let store=Store::open_test(std::path::Path::new(":memory:")).unwrap();
        let project=|name: &str|store.create_project(CreateProject {
            request_id:RequestId::new(),name:name.into(),repository:"factory:managed".into(),
            base_branch:"main".into(),key:None,logo:None,runner_mapping:None,
        }).unwrap();
        let selected=project("Selected navigation project");
        let other=project("Other navigation project");
        for id in [selected.id,other.id] {
            for index in 0..31 {
                store.create_ticket(CreateTicket {
                    request_id:RequestId::new(),project_id:id,title:format!("Intent {index}"),
                    description:String::new(),acceptance_criteria:String::new(),priority:1,
                }).unwrap();
            }
        }
        store.submit_task(SubmitTask {
            runner_selection: None,
            include_project_knowledge: false,
            edit_token:None,draft:true,files:vec![],task:SaveTask {
                request_id:RequestId::new(),id:None,expected_revision:Revision(0),project_id:selected.id,
                requested_session:None,prompt:"Unsent draft".into(),images:vec![],
            },
        }).unwrap();
        let expected=NavigationCounts {project_id:selected.id,intents:31,drafts:1,
            overview_attention:Some(OverviewAttention::Waiting),..Default::default()};
        for (view,filter,search,bucket) in [
            ("overview",None,"",Bucket::Active),
            ("tasks",Some(selected.id),"",Bucket::Draft),
            ("tasks",Some(selected.id),"unmatched search",Bucket::Active),
            ("metadata",Some(other.id),"",Bucket::Active),
            ("sessions",Some(selected.id),"",Bucket::Active),
            ("questions",Some(selected.id),"",Bucket::Active),
        ] {
            let result=store.desktop_view(&ViewQuery {
                navigation_project:Some(selected.id),view:view.into(),project:filter,
                q:search.into(),bucket,page_size:Some(2),..Default::default()
            }).unwrap();
            assert_eq!(result.navigation,Some(expected.clone()),"{view}/{search}");
            assert!(result.rows.len()<=2);
            if view=="overview" {
                assert!(result.next.is_some());
                assert_eq!(result.overview_counts,Some(OverviewCounts {
                    orchestrator:62,..Default::default()
                }));
                let filtered=store.desktop_view(&ViewQuery {
                    view:view.into(),project:Some(selected.id),page_size:Some(2),..Default::default()
                }).unwrap();
                assert_eq!(filtered.overview_counts.unwrap().orchestrator,31);
            } else {
                assert!(result.overview_counts.is_none());
            }
        }
    }
    #[test]
    fn lazy_scroll_archive_returns_before_loading_execution_or_project_detail_context() {
        let source=include_str!("desktop_reads.rs");
        let start=source.find("// Archived list rows").unwrap();
        let end=source[start..].find("return Ok(DesktopRead").unwrap()+start;
        let branch=&source[start..end];
        assert!(branch.contains("query.view==\"tasks\" && query.bucket==Bucket::Archive"));
        for forbidden in ["list_select","list_questions","observed_token_totals","project_sync::"] {
            assert!(!branch.contains(forbidden));
        }
        assert!(end<source.find("snapshot.commands=super::command_storage::list_select").unwrap());
    }

    #[test]
    fn lazy_scroll_reverse_lookahead_keeps_the_nearest_page_and_equal_time_id_cursor() {
        let rows=(1..=26).rev().map(|n|IntentRow {
            id:format!("00000000-0000-0000-0000-{n:012x}").parse().unwrap(),
            project_id:ProjectId::new(),revision:Revision(1),key:format!("TEST-{n}"),title:"Title".into(),
            intent_title:None,has_prompt:false,preview:"Preview".into(),status:TicketState::Done,state_changed_unix_ms:1,draft:false,
             execution_command:None,requested_session:None,requested_runner:None,routing_note:String::new(),priority:1,
            created_unix_ms:42,updated_unix_ms:42,attachment_count:0,
        }).collect::<Vec<_>>();
        let newer=intent_page(rows.clone(),25,true);
        assert_eq!(newer.rows,rows[1..]);
        assert_eq!(newer.next.unwrap().id,rows[1].id);
        let older=intent_page(rows.clone(),25,false);
        assert_eq!(older.rows,rows[..25]);
        assert_eq!(older.next.unwrap().id,rows[24].id);
        assert!(intent_page(vec![],25,true).next.is_none());
    }
    #[test]
    fn scoped_reads_bind_native_arrays_without_json_parameter_shredding() {
        let runtime=include_str!("desktop_reads.rs").split("#[cfg(test)]").next().unwrap();
        assert!(!runtime.contains("jsonb_array_elements_text($"));
        assert!(!runtime.contains("serde_json::to_string("));
        assert!(runtime.contains("sequence=ANY($1::bigint[])"));
        assert!(runtime.contains("root_command_id=ANY($1::text[])"));
    }

    #[test]
    fn intent_page_queries_select_typed_metadata_and_page_local_attachment_counts_only() {
        let query=intent_rows_sql("SELECT t.id FROM tickets t WHERE t.project_id=$1
            AND (t.created_ms,t.id)<($2::bigint,$3) ORDER BY t.created_ms DESC,t.id DESC LIMIT 26");
        for forbidden in ["jsonb","archive_metadata","desktop_metadata","input_blobs",
            "content_utf8","acceptance_criteria","SELECT *","OFFSET"] {
            assert!(!query.contains(forbidden),"Intent list query must not load {forbidden}");
        }
        assert!(query.contains("JOIN selected page ON page.id=a.ticket_id"));
        assert!(query.contains("GROUP BY a.ticket_id"));
        assert!(query.contains("LIMIT 26)"));
        assert!(query.contains("regexp_replace(COALESCE(t.prompt,t.description)"));
        assert!(query.contains("left(text.preview,319)"));
        assert!(query.contains("ORDER BY t.created_ms DESC,t.id DESC"));
        assert!(!SEARCH_SQL.contains("jsonb"));
        assert!(!SEARCH_SQL.contains("metadata"));
    }
    #[test]
    fn list_cursor_requires_both_parts_and_rejects_out_of_range_values() {
        assert!(validate_query(&IntentQuery::default()).is_ok());
        let mut query = IntentQuery { before_time: Some(1), ..Default::default() };
        assert!(validate_query(&query).is_err());
        query.before_id = Some(TicketId::new());
        assert!(validate_query(&query).is_ok());
        query.before_time = Some(u64::MAX);
        assert!(validate_query(&query).is_err());
    }
}
    #[test]
    fn postgres_state_only_inbox_blockers_are_visible_and_really_paginated() {
        let store=Store::open_test(Path::new(":memory:")).unwrap();
        let project=store.create_project(CreateProject {
            request_id:RequestId::new(),name:"State-only inbox".into(),key:None,
            repository:"/repo".into(),base_branch:"main".into(),logo:None,runner_mapping:None,
        }).unwrap();
        for state in [TicketState::StateUnresolved,TicketState::DispatchBlocked,TicketState::WaitingRunner] {
            let ticket=store.create_ticket(CreateTicket {
                request_id:RequestId::new(),project_id:project.id,title:state.code().into(),
                description:"Original details are not loaded by the list.".into(),
                acceptance_criteria:String::new(),priority:1,
            }).unwrap();
            store.0.get().unwrap().execute("UPDATE tickets SET status=$1 WHERE id=$2",
                params![state.code(),ticket.id.to_string()]).unwrap();
        }
        let mut query=ViewQuery {view:"questions".into(),project:Some(project.id),
            inbox:"problems".into(),page_size:Some(1),..Default::default()};
        let mut ids=std::collections::BTreeSet::new();
        for page in 0..3 {
            let result=store.desktop_view(&query).unwrap_or_else(|error|
                panic!("State-only inbox page {page}: {error:?}; cursor {:?}",query.before_id));
            assert_eq!(result.inbox_order.len(),1);
            assert!(result.inbox_order[0].id.starts_with("unresolved/"));
            assert!(ids.insert(result.inbox_order[0].id.clone()));
            assert_eq!(result.rows.len(),1);
            assert!(result.snapshot.tickets.is_empty(),"Only bounded list metadata crosses this boundary");
            assert!(result.snapshot.commands.is_empty());
            assert!(result.snapshot.intent_problems.is_empty(),"No invented command or event");
            if page<2 {
                let cursor=result.next.expect("Actual SQL page boundary");
                query.before_id=Some(cursor.id);
                query.before_key=Some(cursor.sort_key);
            } else {assert!(result.next.is_none());}
        }
    }
