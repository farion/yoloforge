use super::*;
use factory_protocol::inbox::{Badge, Entry, Kind, Page, Query};

const PAGE_SIZE: usize = 24;

#[cfg(test)]
mod schema_tests {
    use super::*;

    #[test]
    fn target_main_blocker_routes_to_sync_but_checkout_recovery_stays_with_intent() {
        assert_eq!(ticket_kind(TicketState::TargetMainBlocked), Some(Kind::Sync));
        assert_eq!(ticket_kind(TicketState::IntegrationCheckoutBlocked), Some(Kind::Blocker));
        assert_eq!(ticket_kind(TicketState::TargetMainPending), None);
    }

    #[test]
    #[ignore = "Requires explicit permission to start a test database"]
    fn opening_an_existing_target_main_blocker_returns_a_sync_receipt() {
        let store = Store::open_test(Path::new(":memory:")).unwrap();
        let project = store.create_project(CreateProject {
            request_id: RequestId::new(), name: "Sync project".into(), key: None,
            repository: "/repo".into(), base_branch: "main".into(), logo: None, runner_mapping: None,
        }).unwrap();
        let intent = store.create_ticket(CreateTicket {
            request_id: RequestId::new(), project_id: project.id, title: "Deliver".into(),
            description: String::new(), acceptance_criteria: String::new(), priority: 1,
        }).unwrap();
        {
            let db = store.0.get().unwrap();
            db.execute("UPDATE tickets SET status=$1,draft=false WHERE id=$2",
                params![TicketState::TargetMainBlocked.code(), intent.id.to_string()]).unwrap();
            open_case(&db, &format!("intent/{}", intent.id), Kind::Blocker, project.id,
                Some(intent.id), None, None, "Original reason").unwrap();
        }
        let read = || store.inbox_page(Query::default()).unwrap().entries.remove(0);
        let row = read();
        assert_eq!(row.kind, Kind::Blocker);
        let receipt = store.open_inbox_entry(row.id).unwrap();
        assert_eq!(receipt.kind, Kind::Sync);
        assert_eq!(receipt.project_id, project.id);
        assert_eq!(receipt.ticket_id, Some(intent.id));
        assert_eq!(receipt.summary, "Original reason");
        assert!(receipt.seen && receipt.open);
        assert_eq!(read().kind, Kind::Sync);
    }

    #[test]
    fn inbox_foreign_keys_reference_existing_catalog_tables_without_database() {
        let initial=include_str!("../../postgres/001_initial.sql");
        let inbox=include_str!("../../postgres/087_inbox.sql");
        for reference in inbox.split("REFERENCES ").skip(1) {
            let table=reference.split('(').next().unwrap();
            assert!(initial.contains(&format!("CREATE TABLE {table} (")),
                "Inbox foreign key points to missing catalog table {table}");
        }
        assert!(inbox.contains("release_id TEXT REFERENCES project_releases(id)"));
    }
}
const COLUMNS: &str = "i.id,i.project_id,p.name,i.ticket_id,i.question_id,i.root_id,
    i.kind,i.summary,i.created_ms,i.seen,i.is_open,i.release_id";

fn row(r: &pg::Row) -> pg::Result<Entry> {
    let kind = match r.get::<_, String>(6)?.as_str() {
        "question" => Kind::Question,
        "answer_delivery" => Kind::AnswerDelivery,
        "blocker" => Kind::Blocker,
        "discussion" => Kind::Discussion,
        "sync" => Kind::Sync,
        "error" => Kind::Error,
        "runner_offline" => Kind::RunnerOffline,
        _ => return Err(pg::Error::Conversion),
    };
    Ok(Entry {
        id: r.get(0)?, project_id: r.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
        project_name: r.get(2)?, ticket_id: id(r,3)?, question_id: id(r,4)?, root_id: id(r,5)?,
        kind, summary: r.get(7)?, created_unix_ms: r.get(8)?, seen: r.get(9)?, open: r.get(10)?, release_id: id(r,11)?,
    })
}

fn id<T: std::str::FromStr>(r: &pg::Row, column: usize) -> pg::Result<Option<T>> {
    r.get::<_,Option<String>>(column)?.map(|v|v.parse().map_err(|_|pg::Error::Conversion)).transpose()
}

fn summary(text: &str) -> String {
    if text.len() <= 960 { return text.into(); }
    let mut end = 957;
    while !text.is_char_boundary(end) { end -= 1; }
    format!("{}…", &text[..end])
}

fn open_case(tx: &Connection, key: &str, kind: Kind, project: ProjectId, ticket: Option<TicketId>,
    question: Option<QuestionId>, root: Option<CommandId>, text: &str) -> Result<()> {
    tx.execute("INSERT INTO inbox_entries(case_key,kind,project_id,ticket_id,question_id,root_id,created_ms,is_open,summary)
        VALUES($1,$2,$3,$4,$5,$6,$7,true,$8)
        ON CONFLICT(case_key) WHERE is_open DO UPDATE SET kind=excluded.kind,root_id=excluded.root_id,summary=excluded.summary
        WHERE (inbox_entries.kind,inbox_entries.root_id,inbox_entries.summary)
            IS DISTINCT FROM (excluded.kind,excluded.root_id,excluded.summary)",
        params![key,kind.code(),project.to_string(),ticket.map(|v|v.to_string()),question.map(|v|v.to_string()),
            root.map(|v|v.to_string()),super::super::unix_ms(),summary(text)])?;
    Ok(())
}

fn resolve(tx: &Connection, key: &str) -> Result<()> {
    tx.execute("UPDATE inbox_entries SET is_open=false,seen=true WHERE case_key=$1 AND is_open",[key])?;
    Ok(())
}

pub(super) fn runner_offline(tx: &Transaction<'_>, ticket: &Ticket) -> Result<()> {
    open_case(tx,&format!("runner-offline/{}",ticket.id),Kind::RunnerOffline,ticket.project_id,
        Some(ticket.id),None,root_for(tx,ticket.execution_command)?,&format!(
            "{} {}\nOriginal-Runner verbinden oder ausdrücklich auf einem anderen Runner neu starten: aus einem bestätigten Checkpoint oder mit dessen verfügbarem Projektstand. Nur auf dem Original-Runner vorhandene Änderungen und die native Session werden nicht übertragen.",
            ticket.key,ticket.title))
}

fn question_kind(state: QuestionState, saved: bool, automation: bool) -> Option<Kind> {
    match state {
        QuestionState::Pending if !automation => Some(Kind::Question),
        QuestionState::Rejected | QuestionState::Unknown if saved => Some(Kind::AnswerDelivery),
        QuestionState::Rejected => Some(Kind::Question),
        _ => None,
    }
}

pub(super) fn question(tx: &Transaction<'_>, q: &Question, prior: Option<Kind>) -> Result<()> {
    let key = format!("question/{}", q.id);
    let delivery = format!("answer-delivery/{}", q.id);
    let kind = question_kind(q.state, q.answer_request.is_some(), q.orchestration_note == QUESTION_AUTOMATION_PENDING);
    if kind != Some(Kind::Question) { resolve(tx,&key)?; }
    if kind != Some(Kind::AnswerDelivery) { resolve(tx,&delivery)?; }
    let Some(kind) = kind else { return Ok(()); };
    // An unchanged pre-cutover question must not become a new case.
    if prior == Some(kind) { return Ok(()); }
    let source = tx.query_row("SELECT s.project_id,COALESCE(a.continuation_root,c.id),t.id,
        COALESCE(t.key,'') FROM commands c JOIN streams s ON s.id=c.stream_id
        JOIN active_projects p ON p.id=s.project_id LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN LATERAL (SELECT id,key FROM tickets WHERE execution_command=c.id
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=tickets.id) ORDER BY id LIMIT 1) t ON true
        WHERE c.id=$1 AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id)",
        [q.command_id.to_string()], |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,id::<TicketId>(r,2)?,r.get::<_,String>(3)?))).optional()?;
    let Some((project,root,ticket,reference))=source else { return Ok(()); };
    let title = q.external.payload.get("title").or_else(||q.external.payload.get("questions")
        .and_then(|v|v.get(0)).and_then(|v|v.get("question"))).and_then(|v|v.as_str()).unwrap_or_default();
    open_case(tx,if kind==Kind::Question {&key} else {&delivery},kind,
        project.parse().map_err(|_|StoreError::Internal)?,ticket,Some(q.id),root.parse().ok(),
        format!("{reference} {title}").trim())
}

pub(super) fn previous_question(tx: &Connection, q: QuestionId) -> Result<Option<Kind>> {
    Ok(tx.query_row("SELECT state,answer_request IS NOT NULL,orchestration_note='automation pending' FROM questions WHERE id=$1",
        [q.to_string()], |r|Ok(question_kind(super::structured_storage::read_question_state(&r.get::<_,String>(0)?)?,r.get(1)?,r.get(2)?)))
        .optional()?.flatten())
}

pub(super) fn previous_ticket(tx: &Connection, ticket: TicketId) -> Result<Option<TicketState>> {
    Ok(tx.query_row("SELECT status FROM tickets WHERE id=$1",[ticket.to_string()],
        |r|TicketState::parse(&r.get::<_,String>(0)?).ok_or(pg::Error::Conversion)).optional()?)
}

fn ticket_kind(state: TicketState) -> Option<Kind> {
    if state == TicketState::TargetMainBlocked { Some(Kind::Sync) }
    else if state == TicketState::DiscussionNeedsDecision { Some(Kind::Discussion) }
    else if state.requires_attention() && !state.permits("answer") { Some(Kind::Blocker) }
    else { None }
}

pub(super) fn ticket(tx: &Transaction<'_>, t: &Ticket, previous: Option<TicketState>) -> Result<()> {
    let key = format!("intent/{}", t.id);
    let kind = ticket_kind(t.status);
    if kind != previous.and_then(ticket_kind) { resolve(tx,&key)?; }
    let Some(kind) = kind else { return Ok(()); };
    // No backfill on unrelated writes to intents that were blocked at cutover.
    let existing: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM inbox_entries WHERE case_key=$1 AND is_open)",[&key],|r|r.get(0))?;
    if !existing && previous == Some(t.status) { return Ok(()); }
    let root = root_for(tx,t.execution_command.or(t.requested_session))?;
    let title = t.intent_title.as_deref().filter(|s|!s.is_empty()).unwrap_or(&t.title);
    open_case(tx,&key,kind,t.project_id,Some(t.id),None,root,
        format!("{} {}\n{}",t.key,title,t.routing_note).trim())
}

fn root_for(tx: &Connection, command: Option<CommandId>) -> Result<Option<CommandId>> {
    let Some(command)=command else {return Ok(None);};
    Ok(tx.query_row("SELECT COALESCE(a.continuation_root,c.id) FROM commands c
        LEFT JOIN command_agents a ON a.command_id=c.id WHERE c.id=$1",[command.to_string()],|r|id(r,0)).optional()?.flatten())
}

pub(super) fn problem(tx: &Transaction<'_>, p: &IntentProblem) -> Result<()> {
    let t = super::relational::load_ticket(tx,p.ticket_id)?;
    let Some(kind @ (Kind::Blocker | Kind::Sync)) = ticket_kind(t.status) else { return Ok(()); };
    open_case(tx,&format!("intent/{}",t.id),kind,t.project_id,Some(t.id),None,
        root_for(tx,Some(p.command_id))?,&format!("{} {}\n{}",t.key,t.title,p.reason))
}

pub(super) fn sync(tx: &Transaction<'_>, project: ProjectId, old: &factory_protocol::project_sync::State,
    new: &factory_protocol::project_sync::State) -> Result<()> {
    let key = format!("sync/{project}");
    if new.conflict.is_empty() && new.blocked.is_empty() { return resolve(tx,&key); }
    if old.conflict == new.conflict && old.blocked == new.blocked { return Ok(()); }
    let text = if !new.conflict.is_empty() { "In Sync einen gespeicherten Projektstand auswählen." }
        else { "In Sync den betroffenen Runner und dessen Checkout prüfen." };
    open_case(tx,&key,Kind::Sync,project,None,None,None,text)
}

/// Execution blockers are durable integration facts, including automatic
/// retries that intentionally do not require a user's answer. Resolve the same
/// case on recovery, rather than waiting for an unrelated UI read or transition.
pub(super) fn integration(tx: &Transaction<'_>, t: &Ticket, sequence: u64,
    blocker: Option<&str>, reason: &str) -> Result<()> {
    let key=format!("integration/{sequence}/{}",t.id);
    if blocker.is_none() {return resolve(tx,&key);}
    open_case(tx,&key,Kind::Sync,t.project_id,Some(t.id),None,
        root_for(tx,t.execution_command)?,&format!("{} {}\n{reason}",t.key,t.title))
}

pub(super) fn purge(tx: &Transaction<'_>, ticket: TicketId, reason: Option<&str>) -> Result<()> {
    let key = format!("purge/{ticket}");
    let Some(reason)=reason else { return resolve(tx,&key); };
    let t = super::relational::load_ticket(tx,ticket)?;
    open_case(tx,&key,Kind::Blocker,t.project_id,None,None,None,reason)
}

pub(super) fn project_deleted(tx: &Transaction<'_>, project: &str) -> Result<()> {
    tx.execute("UPDATE inbox_entries SET seen=true,is_open=false WHERE project_id=$1 AND NOT archived",[project])?;
    Ok(())
}

pub(super) fn release_failed(tx: &Transaction<'_>, run: &factory_protocol::releases::Release) -> Result<()> {
    tx.execute("INSERT INTO inbox_entries(case_key,kind,project_id,created_ms,is_open,summary,release_id)
        VALUES($1,'error',$2,$3,false,$4,$5)",params![format!("release/{}",run.id),run.project.to_string(),
        super::super::unix_ms(),summary(&run.script),run.id.to_string()])?;
    Ok(())
}

pub(super) fn ticket_deleted(tx: &Transaction<'_>, ticket: &str) -> Result<()> {
    tx.execute("UPDATE inbox_entries SET seen=true,is_open=false WHERE ticket_id=$1 AND NOT archived",[ticket])?;
    Ok(())
}

impl Store {
    pub fn inbox_page(&self, query: Query) -> Result<Page> {
        self.inbox_page_for_kind(query, None)
    }

    pub fn inbox_page_for_kind(&self, query: Query, kind: Option<Kind>) -> Result<Page> {
        if query.q.len()>512 || query.before.is_some_and(|id|id>i64::MAX as u64) {
            return Err(StoreError::Invalid("Invalid Inbox query"));
        }
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let mut stmt=db.prepare(&format!("SELECT {COLUMNS} FROM inbox_entries i JOIN projects p ON p.id=i.project_id
            WHERE i.archived=$1 AND i.id<$2 AND ($3::text IS NULL OR i.project_id=$3)
            AND ($4='' OR strpos(factory_archive_lower(i.summary||' '||p.name),factory_archive_lower($4))>0)
            AND ($5::text IS NULL OR (i.kind=$5 AND i.is_open))
            ORDER BY i.id DESC LIMIT {}", PAGE_SIZE+1))?;
        let mut entries=stmt.query_map(params![query.archive,query.before.unwrap_or(i64::MAX as u64),
            query.project.map(|p|p.to_string()),query.q.trim(),kind.map(Kind::code)],row)?.collect::<pg::Result<Vec<_>>>()?;
        let more=entries.len()>PAGE_SIZE;
        entries.truncate(PAGE_SIZE);
        let next_before=entries.last().filter(|_|more).map(|e|e.id);
        let page=Page {entries,next_before};
        if serde_json::to_vec(&page)?.len()>200_000 { return Err(StoreError::Internal); }
        Ok(page)
    }

    pub fn inbox_badge(&self) -> Result<Badge> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        Ok(Badge {count:db.query_row("SELECT count(*) FROM inbox_entries WHERE NOT archived",[],|r|r.get(0))?})
    }

    pub fn open_inbox_entry(&self, id: u64) -> Result<Entry> {
        if id>i64::MAX as u64 { return Err(StoreError::NotFound); }
        let db=self.0.get().map_err(|_|StoreError::Internal)?;
        // Existing open cases created before the routing change may still be
        // stored as blockers. Correct just the opened row using its live state.
        Ok(db.query_row(&format!("UPDATE inbox_entries i SET seen=true, kind=CASE
            WHEN i.is_open AND i.kind=$2 AND EXISTS (
                SELECT 1 FROM tickets t WHERE t.id=i.ticket_id AND t.status=$3
            ) THEN $4 ELSE i.kind END FROM projects p
            WHERE i.id=$1 AND p.id=i.project_id RETURNING {COLUMNS}"),
            params![id,Kind::Blocker.code(),TicketState::TargetMainBlocked.code(),Kind::Sync.code()],row)
            .optional()?.ok_or(StoreError::NotFound)?)
    }
}
