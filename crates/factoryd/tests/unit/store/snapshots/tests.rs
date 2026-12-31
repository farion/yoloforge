use super::*;
use crate::database::Connection;

#[test]
fn relational_archive_query_filters_before_limit_and_counts_only_page_inputs() {
    let sql = INTENT_ARCHIVE_SQL;
    for forbidden in [
        "json",
        "t.data",
        "archive_metadata",
        "desktop_metadata",
        "b.content",
    ] {
        assert!(
            !sql.contains(forbidden),
            "Archive reads must not use {forbidden}"
        );
    }
    let limit = sql.find("LIMIT $5").unwrap();
    assert!(sql.find("(t.created_ms,t.id)<").unwrap() < limit);
    assert!(sql.find("strpos(factory_archive_lower").unwrap() < limit);
    assert!(sql.contains("ORDER BY t.created_ms DESC,t.id DESC LIMIT $5"));
    assert!(sql.contains("JOIN page ON page.id=a.ticket_id"));
    assert!(sql.contains(
        "regexp_replace(CASE WHEN t.prompt ~ '[^[:space:]]' THEN t.prompt ELSE t.description"
    ));
    assert!(sql.contains("char_length(text.preview)>320"));
}

#[test]
fn large_intent_archive_is_paged_searchable_and_absent_from_regular_ticket_data() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = |name: &str| {
        store
            .create_project(CreateProject {
                name: name.into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
                request_id: RequestId::new(),
                key: None,
                logo: None,
            })
            .unwrap()
            .id
    };
    let primary = project("Archive fixture");
    let other = project("Another project");
    let make = |project_id, title: &str| {
        store
            .create_ticket(CreateTicket {
                request_id: RequestId::new(),
                project_id,
                title: title.into(),
                description: "Current intent".into(),
                acceptance_criteria: String::new(),
                priority: 1,
            })
            .unwrap()
    };
    let active = make(primary, "Active ticket");
    let deleted = make(primary, "Search excludes deleted");
    store
        .delete_task(
            deleted.id,
            DeleteTask {
                request_id: RequestId::new(),
            },
        )
        .unwrap();
    let base_len = serde_json::to_string(
        &store
            .desktop_snapshot_with_intent_archive()
            .unwrap()
            .tickets,
    )
    .unwrap()
    .len();
    let mut db = store.0.get().unwrap();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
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
    oldest.files.push(PromptFile {
        name: "old.txt".into(),
        mime: "text/plain".into(),
        data: "YWFh".repeat(8000),
    });
    let insert = |ticket: &Ticket| {
        let mut ticket = ticket.clone();
        ticket.state_changed_unix_ms = ticket.updated_unix_ms;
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
        t.status = if i % 2 == 0 {
            TicketState::Done
        } else {
            TicketState::Cancelled
        };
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
        id: StreamId::new(),
        project_id: primary,
        revision: Revision(1),
        goal: "Historical session".into(),
        runner_id: RunnerId::new(),
        ownership_epoch: 1,
        branch: "history".into(),
        status: StreamState::Completed,
        created_unix_ms: 1,
        checkpoint: None,
        ticket_ids: vec![],
    };
    super::relational::save_stream(&tx, &owner).unwrap();
    super::command_storage::insert(
        &tx,
        &RunnerCommand {
            id: linked.requested_session.unwrap(),
            stream_id: owner.id,
            runner_id: owner.runner_id,
            intent_key: None,
            ownership_epoch: 1,
            kind: CommandKind::RunAgent,
            state: CommandState::Succeeded,
            result: None,
            workspace_spec: None,
            agent_spec: None,
            agent_progress: None,
            created_unix_ms: 1,
        },
    )
    .unwrap();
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
    assert_eq!(
        serde_json::to_string(&snapshot.tickets).unwrap().len(),
        base_len
    );
    assert_eq!(
        snapshot.intent_archive.as_ref().unwrap()[&primary].count,
        expected.len()
    );
    assert_eq!(snapshot.intent_archive_context.len(), 1);
    let context = &snapshot.intent_archive_context[0];
    assert_eq!(context.requested_session, linked.requested_session);
    assert!(context.files.is_empty() && context.prompt.as_ref().unwrap().chars().count() <= 480);
    assert_eq!(store.task_payload(oldest.id).unwrap(), oldest);
    assert!(store.desktop_snapshot().unwrap().tickets.len() > 1200);

    let mut actual = Vec::new();
    let mut before: Option<IntentArchiveCursor> = None;
    loop {
        let page = store
            .intent_archive(
                primary,
                IntentArchiveQuery {
                    before_time: before.map(|c| c.created_unix_ms),
                    before_id: before.map(|c| c.id),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(page.rows.len() <= INTENT_ARCHIVE_PAGE_SIZE);
        actual.extend(page.rows.iter().map(|row| (row.created_unix_ms, row.id)));
        before = page.next_before;
        if before.is_none() {
            break;
        }
    }
    expected.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(actual, expected);

    for needle in [
        "übergabe-alt%_",
        "prompt-only NEEDLE",
        "historical generated",
        &oldest.key,
    ] {
        let page = store
            .intent_archive(
                primary,
                IntentArchiveQuery {
                    q: needle.into(),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(
            page.rows.iter().any(|row| row.id == oldest.id),
            "archive search for {needle:?}"
        );
        assert!(!page.rows.iter().any(|row| row.id == unrelated.id));
        let found = page.rows.iter().find(|row| row.id == oldest.id).unwrap();
        assert_eq!(found.attachment_count, 1);
        assert!(found.preview.ends_with('…') && !found.preview.contains("Needle"));
    }
    let deleted_search = store
        .intent_archive(
            primary,
            IntentArchiveQuery {
                q: "Search excludes deleted".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(deleted_search.rows.is_empty());
    assert!(matches!(
        store.intent_archive(
            primary,
            IntentArchiveQuery {
                before_id: Some(oldest.id),
                ..Default::default()
            }
        ),
        Err(StoreError::Invalid(_))
    ));
}

#[test]
fn archive_distinguishes_confirmed_work_from_unresolved_publication_and_questions() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store
        .create_project(CreateProject {
            name: "Archive states".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
            request_id: RequestId::new(),
            key: None,
            logo: None,
        })
        .unwrap()
        .id;
    let mut db = store.0.get().unwrap();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let runner = RunnerId::new();
    let mut expected = std::collections::BTreeSet::new();
    for (index, (status, role, state, summary, question, archived)) in [
        (
            "done",
            "implementer",
            "succeeded",
            PUBLICATION_CONFIRMED_PREFIX,
            None,
            true,
        ),
        (
            "done",
            "implementer",
            "succeeded",
            PUBLICATION_PREPARED_PREFIX,
            None,
            true,
        ),
        (
            "in_progress",
            "implementer",
            "succeeded",
            PUBLICATION_PREPARED_PREFIX,
            None,
            false,
        ),
        (
            "target_main_pending",
            "implementer",
            "succeeded",
            PUBLICATION_BLOCKED_PREFIX,
            None,
            false,
        ),
        (
            "target_main_pending",
            "implementer",
            "succeeded",
            "success without publication",
            None,
            false,
        ),
        (
            "implementation_needs_reply",
            "implementer",
            "succeeded",
            PUBLICATION_CONFIRMED_PREFIX,
            Some("pending"),
            false,
        ),
        (
            "done",
            "implementer",
            "succeeded",
            PUBLICATION_CONFIRMED_PREFIX,
            Some("answered"),
            true,
        ),
        (
            "validating",
            "implementer",
            "succeeded",
            PUBLICATION_CONFIRMED_PREFIX,
            None,
            false,
        ),
        ("done", "merger", "failed", "manually resolved", None, true),
        (
            "in_progress",
            "implementer",
            "failed",
            "failure",
            None,
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let id = TicketId::new();
        let stream = StreamId::new();
        let command = CommandId::new();
        let ticket: Ticket = serde_json::from_value(serde_json::json!({
            "id":id,"project_id":project,"revision":1,"key":format!("ARCH-{index}"),
            "title":"Archive classification","description":"","acceptance_criteria":"","priority":1,
            "status":status,"created_unix_ms":1,"updated_unix_ms":1,
            "execution_command": (index != 0).then_some(command)
        }))
        .unwrap();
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
        super::relational::save_stream(
            &tx,
            &Workstream {
                id: stream,
                project_id: project,
                revision: Revision(1),
                goal: "Archive classification".into(),
                runner_id: runner,
                ownership_epoch: 1,
                branch: format!("factory/{stream}"),
                status: StreamState::Completed,
                created_unix_ms: 1,
                checkpoint: None,
                ticket_ids: vec![id],
            },
        )
        .unwrap();
        super::command_storage::insert(&tx, &run).unwrap();
        if let Some(qstate) = question {
            let qid = QuestionId::new();
            super::structured_storage::save_question(
                &tx,
                &Question {
                    observed_unix_ms: None,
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
                },
            )
            .unwrap();
        }
        if archived {
            expected.insert(id);
        }
    }
    tx.commit().unwrap();
    let page = store
        .intent_archive(project, IntentArchiveQuery::default())
        .unwrap();
    assert_eq!(
        page.rows
            .into_iter()
            .map(|row| row.id)
            .collect::<std::collections::BTreeSet<_>>(),
        expected
    );
}

#[test]
fn database_projection_defers_only_bytes_preserving_order_metadata_and_full_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("projection");
    let store = Store::open_test(&path).unwrap();
    let project = store
        .create_project(CreateProject {
            name: "Projection".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
            request_id: RequestId::new(),
            key: None,
            logo: None,
        })
        .unwrap()
        .id;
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
    }))
    .unwrap();
    let mut deleted = visible.clone();
    deleted.id = TicketId::new();
    deleted.key = "PROJ-2".into();
    super::relational::save_ticket(&tx, &mut visible.clone()).unwrap();
    super::relational::save_ticket(&tx, &mut deleted.clone()).unwrap();
    tx.execute(
        "INSERT INTO deleted_intents(ticket_id) VALUES($1)",
        [deleted.id.to_string()],
    )
    .unwrap();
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
    assert_eq!(
        super::relational::load_ticket(&tx, visible.id).unwrap(),
        visible
    );
}
