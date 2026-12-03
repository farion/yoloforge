//! Defer attachment bytes before they cross the DB connection, not after
//! allocating and deserializing every historical input in the HTTP worker.
//! Keep array order and routing metadata. Long execution prompts are explicit
//! previews; originals stay available through the command-payload endpoint.
use super::*;

type ArchiveSummaries = std::collections::BTreeMap<ProjectId, IntentArchiveSummary>;

pub(super) fn paged_intent_tickets(tx: &Transaction<'_>) -> Result<(Vec<Ticket>, Vec<Ticket>, ArchiveSummaries)> {
    let mut statement = tx.prepare("
        WITH archived AS MATERIALIZED (SELECT * FROM archived_intents)
        SELECT (CASE WHEN a.id IS NOT NULL THEN t.archive_metadata ELSE t.desktop_metadata END)::text,
            NULL::text, NULL::bigint, NULL::bigint, t.rowid, a.id IS NOT NULL
        FROM tickets t LEFT JOIN archived a ON a.id=t.id
        WHERE (a.id IS NULL OR a.has_context OR (t.archive_metadata->>'status'<>'cancelled'
                AND (t.archive_metadata->>'updated_unix_ms')::bigint >= $1::bigint))
          AND NOT EXISTS (SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
        UNION ALL
        SELECT NULL::text, project_id, count(*), bit_xor(hashtextextended(id,revision)), NULL::bigint, false
        FROM archived GROUP BY project_id ORDER BY 5 NULLS FIRST")?;
    // The Overview keeps recent successes visible for two minutes without
    // reintroducing older standalone archive records to the snapshot.
    let rows = statement.query_map([crate::unix_ms().saturating_sub(120_000)], |row| Ok((row.get::<_, Option<String>>(0)?,
        row.get::<_, Option<String>>(1)?, row.get::<_, Option<usize>>(2)?,
        row.get::<_, Option<i64>>(3)?, row.get::<_, bool>(5)?)))?;
    let mut tickets = Vec::new();
    let mut context = Vec::new();
    let mut summaries = ArchiveSummaries::new();
    for row in rows {
        match row? {
            (Some(data), None, None, None, true) => context.push(serde_json::from_str(&data)?),
            (Some(data), None, None, None, false) => tickets.push(serde_json::from_str(&data)?),
            (None, Some(project), Some(count), Some(version), false) => {
                summaries.insert(project.parse().map_err(|_| StoreError::Internal)?, IntentArchiveSummary { count, version });
            }
            _ => return Err(StoreError::Internal),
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
            let mut statement = tx.prepare("
                WITH page AS MATERIALIZED (
                    SELECT t.id, (t.archive_metadata->>'created_unix_ms')::bigint AS created
                    FROM tickets t JOIN archived_intents a ON a.id=t.id AND a.project_id=$1
                    JOIN active_projects p ON p.id=t.project_id
                    WHERE t.project_id=$1
                      AND ($3::bigint IS NULL OR ((t.archive_metadata->>'created_unix_ms')::bigint,t.id)<($3::bigint,$4::text))
                      AND ($2='' OR EXISTS (
                          SELECT FROM (SELECT t.data::jsonb AS doc OFFSET 0) j,
                            unnest(ARRAY[j.doc->>'title',j.doc->>'intent_title',j.doc->>'key',
                                j.doc->>'description',j.doc->>'prompt']) f(value)
                          WHERE strpos(factory_archive_lower(f.value),factory_archive_lower($2))>0))
                    ORDER BY created DESC,t.id DESC LIMIT $5
                )
                SELECT jsonb_build_object(
                    'id', p.id, 'key', COALESCE(j.doc->>'key',''),
                    'title', j.doc->>'title',
                    'intent_title', j.doc->>'intent_title',
                    'has_prompt', j.doc->>'prompt' IS NOT NULL,
                    'preview', CASE WHEN j.doc->>'prompt' ~ '[^[:space:]]'
                        THEN j.doc->>'prompt' ELSE j.doc->>'description' END,
                    'status', j.doc->'status', 'execution_command', j.doc->'execution_command',
                    'created_unix_ms', p.created,
                    'attachment_count', j.doc->'attachment_count')::text
                FROM page p JOIN tickets t ON t.id=p.id
                CROSS JOIN LATERAL (SELECT t.archive_metadata AS doc) j
                ORDER BY p.created DESC,p.id DESC")?;
            let rows = statement.query_map(params![project.to_string(), query.q,
                before.as_ref().map(|(time, _)| *time), before.as_ref().map(|(_, id)| id),
                INTENT_ARCHIVE_PAGE_SIZE + 1], |row| row.get::<_, String>(0))?;
            rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect::<Result<Vec<IntentArchiveRow>>>()?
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

pub(super) const TICKETS: &str = "SELECT desktop_metadata::text
    FROM tickets t
    WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
    ORDER BY t.rowid NULLS FIRST";

pub(super) const COMMANDS: &str = "SELECT desktop_metadata::text FROM commands ORDER BY rowid";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{database::Connection, store::records};
    use serde_json::{json, Value};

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
        oldest.intent_title = Some("Historical generated title".into());
        oldest.description = format!("{} ÜBERGABE-ALT%_", "long body ".repeat(900));
        oldest.prompt = Some(format!("{} Prompt-Only Needle", "original ".repeat(900)));
        oldest.files.push(PromptFile { name: "old.txt".into(), mime: "text/plain".into(), data: "YQ==".repeat(8000) });
        let insert = |ticket: &Ticket| {
            tx.execute("INSERT INTO tickets(id,project_id,revision,data) VALUES($1,$2,$3,$4)",
                params![ticket.id.to_string(), ticket.project_id.to_string(), ticket.revision.0, serde_json::to_string(ticket).unwrap()]).unwrap();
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
            ("done", "implementer", "succeeded", PUBLICATION_BLOCKED_PREFIX, None, false),
            ("done", "implementer", "succeeded", "success without publication", None, false),
            ("done", "implementer", "succeeded", PUBLICATION_CONFIRMED_PREFIX, Some("pending"), false),
            ("done", "implementer", "succeeded", PUBLICATION_CONFIRMED_PREFIX, Some("answered"), true),
            ("validating", "implementer", "succeeded", PUBLICATION_CONFIRMED_PREFIX, None, false),
            ("done", "merger", "failed", "manually resolved", None, true),
            ("in_progress", "implementer", "failed", "failure", None, false),
        ].into_iter().enumerate() {
            let id = TicketId::new();
            let stream = StreamId::new();
            let command = CommandId::new();
            let ticket = json!({"id":id,"project_id":project,"revision":1,"key":format!("ARCH-{index}"),
                "title":"Archive classification","description":"","acceptance_criteria":"","priority":1,
                "status":status,"created_unix_ms":1,"updated_unix_ms":1,
                // First case verifies fallback to historical stream membership, without a current link.
                "execution_command": (index != 0).then_some(command)});
            let progress = json!({"phase":"succeeded","summary":summary,"session_id":agent_session_id(command),"message_id":agent_message_id(command)});
            let run = json!({"id":command,"stream_id":stream,"runner_id":runner,"ownership_epoch":1,
                "kind":"run_agent","state":state,"result":{"agent":progress},"created_unix_ms":1,
                "agent_spec":{"role":role,"read_only":false},"workspace_spec":{"setup":{}}});
            tx.execute("INSERT INTO tickets(id,project_id,revision,data) VALUES($1,$2,1,$3)",
                params![id.to_string(), project.to_string(), ticket.to_string()]).unwrap();
            tx.execute("INSERT INTO streams(id,project_id,data) VALUES($1,$2,$3)", params![stream.to_string(),
                project.to_string(), json!({"ticket_ids":[id]}).to_string()]).unwrap();
            tx.execute("INSERT INTO commands(id,stream_id,runner_id,state,data) VALUES($1,$2,$3,$4,$5)",
                params![command.to_string(), stream.to_string(), runner.to_string(), state, run.to_string()]).unwrap();
            if let Some(state) = question {
                tx.execute("INSERT INTO questions(id,command_id,kind,external_id,data) VALUES($1,$2,'form','test',$3)",
                    params![QuestionId::new().to_string(), command.to_string(), json!({"state":state}).to_string()]).unwrap();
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
        let _store = Store::open_test(&path).unwrap();
        let mut db = Connection::open_test(&path).unwrap();
        let tx = db.transaction().unwrap();
        tx.execute_batch("SET CONSTRAINTS ALL DEFERRED").unwrap();
        let inputs = json!({
            "images":[{"name":"second","data":"x".repeat(1_000_000),"hash":"two"},
                {"name":"first","data":"y".repeat(1_000_000),"hash":"one"}],
            "files":[{"name":"notes","data":"z".repeat(1_000_000),"mime":"text/plain"}]
        });
        let ticket = json!({"title":"kept","images":inputs["images"],"files":inputs["files"]});
        let command = json!({"id":"agent","agent_spec":{
            "prompt":"unchanged","images":inputs["images"],"files":inputs["files"]},
            "result":{"summary":"kept"}});
        tx.execute("INSERT INTO tickets(id,project_id,revision,data) VALUES($1,'project',1,$2)", crate::pg_params!["visible", ticket.to_string()]).unwrap();
        tx.execute("INSERT INTO tickets(id,project_id,revision,data) VALUES($1,'project',1,$2)", crate::pg_params!["deleted", ticket.to_string()]).unwrap();
        tx.execute("INSERT INTO deleted_intents(ticket_id) VALUES($1)", ["deleted"]).unwrap();
        for (i, value) in [json!({"id":"missing-spec"}), json!({"id":"null-spec","agent_spec":null}), command.clone()].iter().enumerate() {
            tx.execute("INSERT INTO commands(id,stream_id,runner_id,state,data) VALUES($1,'stream','runner','succeeded',$2)",
                crate::pg_params![format!("command-{i}"), value.to_string()]).unwrap();
        }
        let projected: Vec<Value> = records(&tx, TICKETS).unwrap();
        let commands: Vec<Value> = records(&tx, COMMANDS).unwrap();
        let mut expected = ticket.clone();
        for key in ["images","files"] {
            for item in expected[key].as_array_mut().unwrap() { item["data"] = json!(""); }
        }
        assert_eq!(projected, vec![expected]);
        assert_eq!(commands[0], json!({"id":"missing-spec"}));
        assert_eq!(commands[1], json!({"id":"null-spec","agent_spec":null}));
        let mut expected = command.clone();
        for key in ["images","files"] {
            for item in expected["agent_spec"][key].as_array_mut().unwrap() { item["data"] = json!(""); }
        }
        assert_eq!(commands[2], expected);
        assert!(serde_json::to_string(&commands).unwrap().len() < 500);
        let originals: Vec<Value> = records(&tx, "SELECT data FROM commands ORDER BY rowid").unwrap();
        assert_eq!(originals[2], command, "Lazy input loading must still receive the original bytes");
        let originals: Vec<Value> = records(&tx, "SELECT data FROM tickets ORDER BY rowid").unwrap();
        assert_eq!(originals, vec![ticket.clone(), ticket]);
    }

    #[test]
    fn long_execution_context_is_a_bounded_preview_but_original_input_and_full_record_survive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long-context");
        let _store = Store::open_test(&path).unwrap();
        let mut db = Connection::open_test(&path).unwrap();
        let tx = db.transaction().unwrap();
        tx.execute_batch("SET CONSTRAINTS ALL DEFERRED").unwrap();
        let full = json!({"id":"command","agent_spec":{
            "prompt":"分析🔧 context ".repeat(100_000),
            "user_prompt":"Die ursprüngliche Eingabe bleibt unverändert.",
            "continuation":{"root_command_id":"root"},
            "files":[{"name":"test.txt","mime":"text/plain","data":"eA=="}]},
            "result":{"agent":{"summary":"[yoloforge:publication-prepared]\nOriginal evidence"}}});
        tx.execute("INSERT INTO commands(id,stream_id,runner_id,state,data)
            VALUES('command','stream','runner','succeeded',$1)", [full.to_string()]).unwrap();
        let projected: Vec<Value> = records(&tx, COMMANDS).unwrap();
        let preview = projected[0]["agent_spec"]["prompt"].as_str().unwrap();
        assert_eq!(preview.chars().count(), 480);
        assert!(preview.ends_with('…'));
        assert_eq!(projected[0]["agent_spec"]["user_prompt"], full["agent_spec"]["user_prompt"]);
        assert_eq!(projected[0]["agent_spec"]["continuation"], full["agent_spec"]["continuation"]);
        assert_eq!(projected[0]["result"], full["result"]);
        assert!(projected[0].to_string().len() < 2048);
        let original: Vec<Value> = records(&tx, "SELECT data FROM commands").unwrap();
        assert_eq!(original, vec![full]);
        tx.execute_batch("SAVEPOINT change;
            UPDATE commands SET data=jsonb_set(data::jsonb,'{agent_spec,prompt}','\"new context\"')::text
            WHERE id='command';").unwrap();
        let updated: Vec<Value> = records(&tx, COMMANDS).unwrap();
        assert_eq!(updated[0]["agent_spec"]["prompt"], "new context");
        tx.execute_batch("ROLLBACK TO change").unwrap();
        assert_eq!(records::<Value>(&tx, COMMANDS).unwrap(), projected);
    }
}
