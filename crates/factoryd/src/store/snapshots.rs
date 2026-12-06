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
        SELECT CASE WHEN t.prompt ~ '[^[:space:]]' THEN t.prompt ELSE t.description END AS preview
    ) text ORDER BY t.created_ms DESC,t.id DESC";

fn archive_row(row: &pg::Row) -> pg::Result<IntentArchiveRow> {
    Ok(IntentArchiveRow {
        id:row.get::<_,String>("id")?.parse().map_err(|_|pg::Error::Conversion)?,
        key:row.get("key")?,title:row.get("title")?,intent_title:row.get("intent_title")?,
        has_prompt:row.get("has_prompt")?,preview:row.get("preview")?,
        status:super::relational::read_status(&row.get::<_,String>("status")?).map_err(|_|pg::Error::Conversion)?,
        state_changed_unix_ms:row.get("state_changed_ms")?,
        execution_command:row.get::<_,Option<String>>("execution_command")?
            .map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        created_unix_ms:row.get("created_ms")?,attachment_count:row.get("attachment_count")?,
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

pub(super) fn paged_intent_tickets(tx: &Transaction<'_>) -> Result<(Vec<Ticket>, Vec<Ticket>, ArchiveSummaries)> {
    let mut summaries = ArchiveSummaries::new();
    {
        let mut stmt = tx.prepare(
            "SELECT project_id, count(*), COALESCE(bit_xor(hashtextextended(id,revision)),0)
             FROM archived_intents GROUP BY project_id"
        )?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, usize>(1)?, r.get::<_, i64>(2)?)))? {
            let (project, count, version) = row?;
            summaries.insert(project.parse().map_err(|_| StoreError::Internal)?, IntentArchiveSummary { count, version });
        }
    }
    // The Overview keeps recent successes visible for two minutes without
    // reintroducing older standalone archive records to the snapshot.
    let mut statement = tx.prepare(
        "WITH archived AS MATERIALIZED (SELECT * FROM archived_intents)
         SELECT t.id, a.id IS NOT NULL
         FROM tickets t LEFT JOIN archived a ON a.id=t.id
         WHERE (a.id IS NULL OR a.has_context OR (t.status<>'cancelled' AND t.state_changed_ms >= $1::bigint))
           AND NOT EXISTS (SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
         ORDER BY t.rowid NULLS FIRST"
    )?;
    let selected = statement.query_map([crate::unix_ms().saturating_sub(120_000)], |row| {
        Ok((
            row.get::<_, String>(0)?.parse::<TicketId>().map_err(|_| pg::Error::Conversion)?,
            row.get::<_, bool>(1)?,
        ))
    })?.collect::<pg::Result<Vec<_>>>()?;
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
    pub fn intent_archive(&self, project: ProjectId, query: IntentArchiveQuery) -> Result<IntentArchivePage> {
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
            let rows = statement.query_map(params![project.to_string(), query.q,
                before.as_ref().map(|(time, _)| *time), before.as_ref().map(|(_, id)| id),
                INTENT_ARCHIVE_PAGE_SIZE + 1], archive_row)?;
            rows.collect::<pg::Result<Vec<_>>>()?
        };
        tx.commit()?;
        let mut rows = rows;
        let next_before = if rows.len() > INTENT_ARCHIVE_PAGE_SIZE {
            rows.pop();
            rows.last().map(|row| IntentArchiveCursor { created_unix_ms: row.created_unix_ms, id: row.id })
        } else { None };
        Ok(IntentArchivePage { rows, next_before })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Connection;

    #[test]
    fn relational_archive_query_filters_before_limit_and_counts_only_page_inputs() {
        let sql=INTENT_ARCHIVE_SQL;
        for forbidden in ["json", "t.data", "archive_metadata", "desktop_metadata", "b.content"] {
            assert!(!sql.contains(forbidden), "Archive reads must not use {forbidden}");
        }
        let limit=sql.find("LIMIT $5").unwrap();
        assert!(sql.find("(t.created_ms,t.id)<").unwrap()<limit);
        assert!(sql.find("strpos(factory_archive_lower").unwrap()<limit);
        assert!(sql.contains("ORDER BY t.created_ms DESC,t.id DESC LIMIT $5"));
        assert!(sql.contains("JOIN page ON page.id=a.ticket_id"));
        assert!(sql.contains("WHEN t.prompt ~ '[^[:space:]]' THEN t.prompt ELSE t.description"));
        assert!(sql.contains("char_length(text.preview)>320"));
    }

    #[test]
    fn large_intent_archive_is_paged_searchable_and_absent_from_regular_ticket_data() {
        let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
        let project = |name: &str| store.create_project(CreateProject {
            name: name.into(), repository: "factory:managed".into(), base_branch: "main".into(),
            request_id: RequestId::new(), key: None, logo: None, runner_mapping: None,
        }).unwrap().id;
        let primary = project("Archive fixture");
        let other = project("Another project");
        let make = |project_id, title: &str| store.create_ticket(CreateTicket {
            request_id: RequestId::new(), project_id, title: title.into(), description: "Current intent".into(),
            acceptance_criteria: String::new(), priority: 1,
        }).unwrap();
        let active = make(primary, "Active ticket");
        let deleted = make(primary, "Search excludes deleted");
        store.delete_task(deleted.id, DeleteTask { request_id: RequestId::new() }).unwrap();
        let base_len = serde_json::to_string(&store.desktop_snapshot_with_intent_archive().unwrap().tickets).unwrap().len();
        let mut db = store.0.get().unwrap();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
        let mut expected = Vec::new();
        let mut oldest = active.clone();
        oldest.id = TicketId::new();
        oldest.key = "ARCH-OLD".into();
        oldest.status = TicketState::Done;
        oldest.created_unix_ms = 1;
        oldest.updated_unix_ms = 1;
        oldest.state_changed_unix_ms = 1;
        oldest.intent_title = Some("Historical generated title".into());
        oldest.description = format!("{} ÜBERGABE-ALT%_", "long body ".repeat(900));
        oldest.prompt = Some(format!("{} Prompt-Only Needle", "original ".repeat(900)));
        oldest.files.push(PromptFile { name: "old.txt".into(), mime: "text/plain".into(), data: "YWFh".repeat(8000) });
        let insert = |ticket: &Ticket| {
            let mut ticket=ticket.clone();
            ticket.state_changed_unix_ms=ticket.updated_unix_ms;
            super::relational::save_ticket(&tx, &mut ticket).unwrap();
        };
        insert(&oldest);
        expected.push((oldest.created_unix_ms, oldest.id));
        for i in 0..1200 {
            let mut t = active.clone();
            t.id = TicketId::new();
            t.key = format!("ARCH-{i}");
            t.created_unix_ms = 2 + i / 31; // unequal and equal timestamps, across page boundaries
            t.updated_unix_ms = t.created_unix_ms;
            t.status = if i % 2 == 0 { TicketState::Done } else { TicketState::Cancelled };
            insert(&t);
            expected.push((t.created_unix_ms, t.id));
        }
        let mut linked = oldest.clone();
        linked.id = TicketId::new();
        linked.key = "ARCH-LINKED".into();
        linked.description = "Session reference".into();
        linked.prompt = Some("linked prompt ".repeat(900));
        linked.created_unix_ms = 900;
        linked.requested_session = Some(CommandId::new());
        let owner = Workstream {
            id: StreamId::new(), project_id: primary, revision: Revision(1), goal: "Historical session".into(),
            runner_id: RunnerId::new(), ownership_epoch: 1, branch: "history".into(),
            status: StreamState::Completed, created_unix_ms: 1, checkpoint: None, ticket_ids: vec![],
        };
        super::relational::save_stream(&tx, &owner).unwrap();
        super::command_storage::insert(&tx, &RunnerCommand {
            id: linked.requested_session.unwrap(), stream_id: owner.id, runner_id: owner.runner_id,
            intent_key: None, ownership_epoch: 1, kind: CommandKind::RunAgent,
            state: CommandState::Succeeded, result: None, workspace_spec: None,
            agent_spec: None, agent_progress: None, created_unix_ms: 1,
        }).unwrap();
        insert(&linked);
        expected.push((linked.created_unix_ms, linked.id));
        let mut unrelated = oldest.clone();
        unrelated.id = TicketId::new();
        unrelated.key = "OTHER-OLD".into();
        unrelated.project_id = other;
        insert(&unrelated);
        tx.commit().unwrap();
        drop(db);

        let snapshot = store.desktop_snapshot_with_intent_archive().unwrap();
        assert_eq!(snapshot.tickets, vec![active]);
        assert_eq!(serde_json::to_string(&snapshot.tickets).unwrap().len(), base_len);
        assert_eq!(snapshot.intent_archive.as_ref().unwrap()[&primary].count, expected.len());
        assert_eq!(snapshot.intent_archive_context.len(), 1);
        let context = &snapshot.intent_archive_context[0];
        assert_eq!(context.requested_session, linked.requested_session);
        assert!(context.files.is_empty() && context.prompt.as_ref().unwrap().chars().count() <= 480);
        assert_eq!(store.task_payload(oldest.id).unwrap(), oldest);
        assert!(store.desktop_snapshot().unwrap().tickets.len() > 1200);

        let mut actual = Vec::new();
        let mut before: Option<IntentArchiveCursor> = None;
        loop {
            let page = store.intent_archive(primary, IntentArchiveQuery {
                before_time: before.map(|c| c.created_unix_ms), before_id: before.map(|c| c.id),
                ..Default::default()
            }).unwrap();
            assert!(page.rows.len() <= INTENT_ARCHIVE_PAGE_SIZE);
            actual.extend(page.rows.iter().map(|row| (row.created_unix_ms, row.id)));
            before = page.next_before;
            if before.is_none() { break; }
        }
        expected.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(actual, expected);

        for needle in ["übergabe-alt%_", "prompt-only NEEDLE", "historical generated", &oldest.key] {
            let page = store.intent_archive(primary, IntentArchiveQuery { q: needle.into(), ..Default::default() }).unwrap();
            assert!(page.rows.iter().any(|row| row.id == oldest.id), "archive search for {needle:?}");
            assert!(!page.rows.iter().any(|row| row.id == unrelated.id));
            let found = page.rows.iter().find(|row| row.id == oldest.id).unwrap();
            assert_eq!(found.attachment_count, 1);
            assert!(found.preview.ends_with('…') && !found.preview.contains("Needle"));
        }
        let deleted_search = store.intent_archive(primary, IntentArchiveQuery { q: "Search excludes deleted".into(), ..Default::default() }).unwrap();
        assert!(deleted_search.rows.is_empty());
        assert!(matches!(store.intent_archive(primary, IntentArchiveQuery { before_id: Some(oldest.id), ..Default::default() }), Err(StoreError::Invalid(_))));
    }

    #[test]
    fn archive_distinguishes_confirmed_work_from_unresolved_publication_and_questions() {
        let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
        let project = store.create_project(CreateProject {
            name: "Archive states".into(), repository: "factory:managed".into(), base_branch: "main".into(),
            request_id: RequestId::new(), key: None, logo: None, runner_mapping: None,
        }).unwrap().id;
        let mut db = store.0.get().unwrap();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
        let runner = RunnerId::new();
        let mut expected = std::collections::BTreeSet::new();
        for (index, (status, role, state, summary, question, archived)) in [
            ("done", "implementer", "succeeded", PUBLICATION_CONFIRMED_PREFIX, None, true),
            ("done", "implementer", "succeeded", PUBLICATION_PREPARED_PREFIX, None, true),
            ("in_progress", "implementer", "succeeded", PUBLICATION_PREPARED_PREFIX, None, false),
            ("target_main_blocked", "implementer", "succeeded", PUBLICATION_BLOCKED_PREFIX, None, false),
            ("target_main_pending", "implementer", "succeeded", "success without publication", None, false),
            ("implementation_needs_reply", "implementer", "succeeded", PUBLICATION_CONFIRMED_PREFIX, Some("pending"), false),
            ("done", "implementer", "succeeded", PUBLICATION_CONFIRMED_PREFIX, Some("answered"), true),
            ("validating", "implementer", "succeeded", PUBLICATION_CONFIRMED_PREFIX, None, false),
            ("done", "merger", "failed", "manually resolved", None, true),
            ("in_progress", "implementer", "failed", "failure", None, false),
        ].into_iter().enumerate() {
            let id = TicketId::new();
            let stream = StreamId::new();
            let command = CommandId::new();
            let ticket: Ticket = serde_json::from_value(serde_json::json!({
                "id":id,"project_id":project,"revision":1,"key":format!("ARCH-{index}"),
                "title":"Archive classification","description":"","acceptance_criteria":"","priority":1,
                "status":status,"created_unix_ms":1,"updated_unix_ms":1,
                "execution_command": (index != 0).then_some(command)
            })).unwrap();
            let progress = serde_json::json!({"phase":"succeeded","summary":summary,"session_id":agent_session_id(command),"message_id":agent_message_id(command)});
            let run: RunnerCommand = serde_json::from_value(serde_json::json!({
                "id":command,"stream_id":stream,"runner_id":runner,"ownership_epoch":1,
                "kind":"run_agent","state":state,"result":{"agent":progress},"created_unix_ms":1,
                "agent_spec":{
                    "prompt":"work","role":role,"read_only":false,
                    "profile":{"toolchain":"rust","start_command":"","test_command":"","provider_id":"p","model_id":"m"}
                },
                "workspace_spec":{
                    "project_id":project,"branch":format!("factory/{stream}"),"base_branch":"main",
                    "setup":{"runner_id":runner,"repository_source":"factory:managed","repository_path":"","service_registration":""}
                }
            })).unwrap();
            super::relational::save_ticket(&tx, &mut ticket.clone()).unwrap();
            super::relational::save_stream(&tx,&Workstream {
                id:stream,project_id:project,revision:Revision(1),goal:"Archive classification".into(),
                runner_id:runner,ownership_epoch:1,branch:format!("factory/{stream}"),
                status:StreamState::Completed,created_unix_ms:1,checkpoint:None,ticket_ids:vec![id],
            }).unwrap();
            super::command_storage::insert(&tx, &run).unwrap();
            if let Some(qstate) = question {
                let qid = QuestionId::new();
                super::structured_storage::save_question(&tx, &Question {
                    id: qid,
                    command_id: command,
                    session_id: agent_session_id(command),
                    update_seq: Revision(1),
                    external: ExternalQuestion {
                        external_id: "test".into(),
                        kind: QuestionKind::Form,
                        payload: serde_json::json!({"id":"test","fields":[]}),
                    },
                    state: super::structured_storage::read_question_state(qstate).unwrap(),
                    answer: None,
                    answer_request: None,
                    orchestration_note: String::new(),
                }).unwrap();
            }
            if archived { expected.insert(id); }
        }
        tx.commit().unwrap();
        let page = store.intent_archive(project, IntentArchiveQuery::default()).unwrap();
        assert_eq!(page.rows.into_iter().map(|row| row.id).collect::<std::collections::BTreeSet<_>>(), expected);
    }

    #[test]
    fn database_projection_defers_only_bytes_preserving_order_metadata_and_full_records() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("projection");
        let store = Store::open_test(&path).unwrap();
        let project = store.create_project(CreateProject {
            name: "Projection".into(), repository: "factory:managed".into(), base_branch: "main".into(),
            request_id: RequestId::new(), key: None, logo: None, runner_mapping: None,
        }).unwrap().id;
        let mut db = Connection::open_test(&path).unwrap();
        let tx = db.transaction().unwrap();
        tx.execute_batch("SET CONSTRAINTS ALL DEFERRED").unwrap();
        let visible: Ticket = serde_json::from_value(serde_json::json!({
            "id": TicketId::new(), "project_id": project, "revision": 1, "key": "PROJ-1",
            "draft": false, "status": "backlog", "title": "kept", "description": "",
            "acceptance_criteria": "", "priority": 1, "created_unix_ms": 1, "updated_unix_ms": 1,
            "images": [
                {"name": "second", "mime": "image/png", "data": "eHh4".repeat(1000)},
                {"name": "first", "mime": "image/png", "data": "eXl5".repeat(1000)}
            ],
            "files": [{"name": "notes", "mime": "text/plain", "data": "enp6".repeat(1000)}]
        })).unwrap();
        let mut deleted = visible.clone();
        deleted.id = TicketId::new();
        deleted.key = "PROJ-2".into();
        super::relational::save_ticket(&tx, &mut visible.clone()).unwrap();
        super::relational::save_ticket(&tx, &mut deleted.clone()).unwrap();
        tx.execute("INSERT INTO deleted_intents(ticket_id) VALUES($1)", [deleted.id.to_string()]).unwrap();
        let projected = super::relational::select_tickets_without_blobs(
            &tx,
            "SELECT t.id FROM tickets t WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id) ORDER BY t.rowid NULLS FIRST",
            [],
        ).unwrap();
        assert_eq!(projected.len(), 1);
        assert_eq!(projected[0].images[0].name, "second");
        assert_eq!(projected[0].images[1].name, "first");
        assert!(projected[0].images.iter().all(|i| i.data.is_empty()));
        assert!(projected[0].files.iter().all(|f| f.data.is_empty()));
        assert_eq!(super::relational::load_ticket(&tx, visible.id).unwrap(), visible);
    }
}
