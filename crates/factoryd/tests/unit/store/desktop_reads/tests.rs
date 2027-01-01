#[path = "../new_task.rs"]
mod new_task;
#[test]
fn stateless_validation_log_preview_does_not_split_unicode() {
    let text = "a".repeat(4095) + "ö remaining output";
    assert_eq!(
        super::integration_log_preview(&text.as_bytes()[..4096]),
        "a".repeat(4095)
    );
    assert_eq!(super::integration_log_preview(text.as_bytes()), text);
}

#[test]
fn stateless_overview_pill_ranks_put_work_and_waiting_before_acceptance_but_after_questions() {
    let sql = super::overview_pill_rank_sql();
    for &state in factory_core::TicketState::ALL {
        let prefix = format!("WHEN '{}' THEN ", state.code());
        assert_eq!(
            sql.contains(&prefix),
            state.visible_overview_column().is_some(),
            "{}",
            state.code()
        );
    }
    for (code, rank) in [
        ("ready", 1),
        ("waiting_runner", 3),
        ("in_progress", 4),
        ("waiting_acceptance", 2),
        ("target_main_confirmed", 2),
        ("merger_exhausted", 5),
        ("recovery_queued", 3),
        ("integration_queued", 3),
        ("handoff_blocked", 6),
    ] {
        assert!(sql.contains(&format!("WHEN '{code}' THEN {rank}")));
    }
    assert_eq!(
        overview_attention_from_rank(Some(2)),
        (Some(OverviewAttention::Questions), true)
    );
    assert_eq!(
        overview_attention_from_rank(Some(3)),
        (Some(OverviewAttention::Waiting), false)
    );
    assert_eq!(
        overview_attention_from_rank(Some(4)),
        (Some(OverviewAttention::Working), false)
    );
    assert_eq!(
        overview_attention_from_rank(Some(5)),
        (Some(OverviewAttention::Questions), false)
    );
}

use super::*;

#[test]
fn stateless_context_lookahead_preserves_command_order_and_full_history() {
    let ids = (0..26).map(|_| CommandId::new()).collect::<Vec<_>>();
    let rows = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (200 - 3 * i as u64, id.to_string()))
        .collect::<Vec<_>>();
    let (session, cursor) = ContextSelection::Session.select(rows.clone()).unwrap();
    assert_eq!(cursor, Some(128));
    assert_eq!(session, ids[..25].iter().rev().copied().collect::<Vec<_>>());
    let (intent, cursor) = ContextSelection::Intent.select(rows.clone()).unwrap();
    assert_eq!(cursor, Some(128));
    assert_eq!(intent, ids[..25]);
    let (full, cursor) = ContextSelection::Document.select(rows.clone()).unwrap();
    assert_eq!(cursor, None);
    assert_eq!(full, ids);
    let (_, cursor) = ContextSelection::Session
        .select(rows[..25].to_vec())
        .unwrap();
    assert_eq!(cursor, None);
}

#[test]
fn project_activity_totals_follow_project_role_and_search_not_pagination() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = |name: &str| {
        store
            .create_project(CreateProject {
                request_id: RequestId::new(),
                name: name.into(),
                key: None,
                logo: None,
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap()
            .id
    };
    let selected = project("Selected activity");
    let other = project("Foreign activity");
    let mut db = store.0.get().unwrap();
    let tx = db.transaction().unwrap();
    let runner = RunnerId::new();
    let add_stream = |project: ProjectId| {
        let stream = StreamId::new();
        tx.execute("INSERT INTO streams(id,project_id,revision,goal,runner_id,ownership_epoch,branch,status,created_ms)
            VALUES($1,$2,1,'Activity',$3,1,'factory/activity','completed',1)",
            params![stream.to_string(),project.to_string(),runner.to_string()]).unwrap();
        stream
    };
    let stream = add_stream(selected);
    let foreign = add_stream(other);
    let add = |stream: StreamId,
               role: &str,
               state: &str,
               time: u64,
               root: Option<CommandId>,
               title: &str| {
        let id = CommandId::new();
        let command: RunnerCommand=serde_json::from_value(serde_json::json!({
            "id":id,"stream_id":stream,"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":state,"created_unix_ms":time,"result":null,
            "agent_spec":{"role":role,"read_only":true,"prompt":"",
                "continuation":root.map(|id|serde_json::json!({"root_command_id":id,"previous_command_id":id})),
                "profile":{"toolchain":"","start_command":"","test_command":"","provider_id":"p","model_id":"m"}}
        })).unwrap();
        super::super::command_storage::insert(&tx, &command).unwrap();
        tx.execute("INSERT INTO excerpts(command_id,session_title,activity,session_id,revision,captured_ms,older_omitted)
            VALUES($1,$2,'idle',$3,1,1,false)",params![id.to_string(),title,command.session_id()]).unwrap();
        id
    };
    let root = add(
        stream,
        "supervisor",
        "succeeded",
        1,
        None,
        "Matching old turn",
    );
    add(
        stream,
        "supervisor",
        "pending",
        2,
        Some(root),
        "Matching continuation",
    );
    add(
        add_stream(selected),
        "orchestrator-memory",
        "pending",
        3,
        None,
        "Other title",
    );
    add(
        add_stream(selected),
        "supervisor",
        "failed",
        4,
        None,
        "Matching history",
    );
    add(
        add_stream(selected),
        "reviewer",
        "pending",
        5,
        None,
        "Matching reviewer",
    );
    add(
        foreign,
        "supervisor",
        "pending",
        6,
        None,
        "Matching foreign project",
    );
    tx.commit().unwrap();
    drop(db);

    let query = ViewQuery {
        view: "sessions".into(),
        project: Some(selected),
        role: "activity".into(),
        page_size: Some(1),
        ..Default::default()
    };
    let first = store.desktop_view(&query).unwrap();
    assert_eq!(first.snapshot.commands.len(), 1);
    assert_eq!(
        first.activity_counts,
        Some(ActivityCounts {
            active: 2,
            archive: 1
        })
    );
    let cursor = first.next.unwrap();
    let older = store
        .desktop_view(&ViewQuery {
            before_key: Some(cursor.sort_key),
            before_id: Some(cursor.id),
            ..query.clone()
        })
        .unwrap();
    assert_eq!(older.activity_counts, first.activity_counts);
    let archive = store
        .desktop_view(&ViewQuery {
            closed: true,
            ..query.clone()
        })
        .unwrap();
    assert_eq!(archive.snapshot.commands.len(), 1);
    assert_eq!(archive.activity_counts, first.activity_counts);
    let filtered = store
        .desktop_view(&ViewQuery {
            role: "supervisor".into(),
            q: "MATCHING".into(),
            ..query.clone()
        })
        .unwrap();
    assert_eq!(
        filtered.activity_counts,
        Some(ActivityCounts {
            active: 1,
            archive: 1
        })
    );
    let empty = store
        .desktop_view(&ViewQuery {
            q: "no match".into(),
            ..query
        })
        .unwrap();
    assert!(empty.snapshot.commands.is_empty());
    assert_eq!(empty.activity_counts, Some(ActivityCounts::default()));
}

#[test]
#[ignore = "Requires explicit permission to start a test database"]
fn direct_totals_cover_both_buckets_before_pagination() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = |name: &str| {
        store
            .create_project(CreateProject {
                request_id: RequestId::new(),
                name: name.into(),
                key: None,
                logo: None,
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap()
            .id
    };
    let selected = project("Selected Directs");
    let other = project("Other Directs");
    {
        let db = store.0.get().unwrap();
        for (project, state, time, release, deleted, reference) in [
            (selected, "open", 1, false, false, "DEMO-D1"),
            (selected, "archiving", 2, false, false, "DEMO-D2"),
            (selected, "archived", 3, false, false, "DEMO-D3"),
            (selected, "archived", 4, true, false, "DEMO-D4"),
            (selected, "open", 5, false, true, "DEMO-D5"),
            (other, "archived", 6, false, false, "OTHER-D1"),
        ] {
            db.execute("INSERT INTO directs(id,project_id,state,created_ms,release_agent,deleted,reference,preparation_failed)
                VALUES($1,$2,$3,$4,$5,$6,$7,false)",
                params![CommandId::new().to_string(),project.to_string(),state,time,release,deleted,reference]).unwrap();
        }
    }
    let query = ViewQuery {
        view: "sessions".into(),
        project: Some(selected),
        role: "directs".into(),
        page_size: Some(1),
        ..Default::default()
    };
    let first = store.desktop_view(&query).unwrap();
    assert_eq!(
        first.direct_counts,
        Some(ActivityCounts {
            active: 2,
            archive: 1
        })
    );
    assert!(first.activity_counts.is_none());
    assert_eq!(
        first.snapshot.directs[0].reference.as_deref(),
        Some("DEMO-D2")
    );
    let cursor = first.next.unwrap();
    let older = store
        .desktop_view(&ViewQuery {
            before_key: Some(cursor.sort_key),
            before_id: Some(cursor.id),
            ..query.clone()
        })
        .unwrap();
    assert_eq!(older.direct_counts, first.direct_counts);
    assert_eq!(
        older.snapshot.directs[0].reference.as_deref(),
        Some("DEMO-D1")
    );
    let archive = store
        .desktop_view(&ViewQuery {
            closed: true,
            ..query.clone()
        })
        .unwrap();
    assert_eq!(archive.direct_counts, first.direct_counts);
    assert_eq!(
        archive.snapshot.directs[0].reference.as_deref(),
        Some("DEMO-D3")
    );
    let filtered = store
        .desktop_view(&ViewQuery {
            q: "demo-d3".into(),
            ..query
        })
        .unwrap();
    assert!(filtered.snapshot.directs.is_empty());
    assert_eq!(
        filtered.direct_counts,
        Some(ActivityCounts {
            active: 0,
            archive: 1
        })
    );
}

#[test]
#[ignore = "Requires explicit permission to start a test database"]
fn overview_and_active_list_keep_old_results_until_durable_acceptance() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open_test(&directory.path().join("overview.db")).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Completed flow".into(),
            key: None,
            logo: None,
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let create = |title: &str| {
        store
            .create_ticket(CreateTicket {
                request_id: RequestId::new(),
                project_id: project.id,
                title: title.into(),
                description: String::new(),
                acceptance_criteria: String::new(),
                priority: 1,
            })
            .unwrap()
    };
    let active = create("Active");
    let historical = create("Historical completion");
    let waiting = create("Waiting for acceptance");
    let db = store.0.get().unwrap();
    for (ticket, time) in [(&active, 1), (&historical, 2), (&waiting, 3)] {
        db.execute(
            "UPDATE tickets SET created_ms=$1 WHERE id=$2",
            params![time, ticket.id.to_string()],
        )
        .unwrap();
    }
    db.execute(
        "UPDATE tickets SET status='done' WHERE id=$1",
        [historical.id.to_string()],
    )
    .unwrap();
    db.execute(
        "UPDATE tickets SET status='waiting_acceptance',state_changed_ms=1 WHERE id=$1",
        [waiting.id.to_string()],
    )
    .unwrap();
    db.execute(
        "UPDATE projects SET paused=true WHERE id=$1",
        [project.id.to_string()],
    )
    .unwrap();
    drop(db);
    let query = ViewQuery {
        view: "overview".into(),
        project: Some(project.id),
        page_size: Some(1),
        ..Default::default()
    };
    let first = store.desktop_view(&query).unwrap();
    assert_eq!(first.rows.len(), 2);
    assert_eq!(first.rows[0].id, waiting.id);
    assert_eq!(first.rows[0].status, TicketState::WaitingAcceptance);
    assert_eq!(first.rows[0].state_changed_unix_ms, 1);
    assert_eq!(
        first.overview_counts,
        Some(OverviewCounts {
            orchestrator: 1,
            acceptance: 1,
            ..Default::default()
        })
    );
    assert_eq!(first.rows[1].id, active.id);
    assert!(first.next.is_none() && first.previous.is_none());
    let tasks = store
        .desktop_view(&ViewQuery {
            view: "tasks".into(),
            ..query.clone()
        })
        .unwrap();
    assert_eq!(tasks.rows[0].id, waiting.id);
    let before = store.desktop_snapshot_with_intent_archive().unwrap();
    assert!(before.tickets.iter().any(|t| t.id == waiting.id));
    assert!(!before.tickets.iter().any(|t| t.id == historical.id));
    let action = RunIntentAction {
        request_id: RequestId::new(),
        expected_revision: waiting.revision,
        action: IntentAction::Accept,
    };
    assert!(store
        .run_intent_action(
            active.id,
            RunIntentAction {
                request_id: RequestId::new(),
                ..action.clone()
            },
            None
        )
        .is_err());
    let accepted = store
        .run_intent_action(waiting.id, action.clone(), None)
        .unwrap();
    assert_eq!(accepted.status, TicketState::Accepted);
    assert_eq!(
        store
            .run_intent_action(waiting.id, action.clone(), None)
            .unwrap()
            .revision,
        accepted.revision
    );
    assert!(store
        .run_intent_action(
            waiting.id,
            RunIntentAction {
                request_id: RequestId::new(),
                ..action
            },
            None
        )
        .is_err());
    let after = store.desktop_view(&query).unwrap();
    assert_eq!(after.rows[0].id, active.id);
    assert_eq!(after.overview_counts.unwrap().acceptance, 0);
    let archived = store
        .intent_list(
            project.id,
            IntentQuery {
                bucket: Bucket::Archive,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(archived.rows[0].id, waiting.id);
    assert_eq!(archived.rows[0].status, TicketState::Accepted);
    assert!(!store
        .desktop_snapshot_with_intent_archive()
        .unwrap()
        .tickets
        .iter()
        .any(|t| t.id == waiting.id));
    assert_eq!(
        store
            .intent_context(waiting.id, None)
            .unwrap()
            .intent
            .status,
        TicketState::Accepted
    );
}

// Compile-only unless database tests are explicitly authorized.
#[test]
fn navigation_totals_are_project_scoped_and_independent_of_pages_filters_and_search() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = |name: &str| {
        store
            .create_project(CreateProject {
                request_id: RequestId::new(),
                name: name.into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
                key: None,
                logo: None,
            })
            .unwrap()
    };
    let selected = project("Selected navigation project");
    let other = project("Other navigation project");
    for id in [selected.id, other.id] {
        for index in 0..31 {
            store
                .create_ticket(CreateTicket {
                    request_id: RequestId::new(),
                    project_id: id,
                    title: format!("Intent {index}"),
                    description: String::new(),
                    acceptance_criteria: String::new(),
                    priority: 1,
                })
                .unwrap();
        }
    }
    store
        .submit_task(SubmitTask {
            include_project_knowledge: Some(false),
            draft: true,
            ..new_task::submission(selected.id, "Unsent draft")
        })
        .unwrap();
    let expected = NavigationCounts {
        project_id: selected.id,
        intents: 31,
        drafts: 1,
        working_agents: Some(0),
        directs_attention: Some(DirectsAttention::Idle),
        overview_attention: Some(OverviewAttention::Waiting),
        directs_open: Some(0),
        ..Default::default()
    };
    for (view, filter, search, bucket) in [
        ("overview", None, "", Bucket::Active),
        ("tasks", Some(selected.id), "", Bucket::Draft),
        (
            "tasks",
            Some(selected.id),
            "unmatched search",
            Bucket::Active,
        ),
        ("metadata", Some(other.id), "", Bucket::Active),
        ("sessions", Some(selected.id), "", Bucket::Active),
    ] {
        let result = store
            .desktop_view(&ViewQuery {
                navigation_project: Some(selected.id),
                view: view.into(),
                project: filter,
                q: search.into(),
                bucket,
                page_size: Some(2),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(result.navigation, Some(expected.clone()), "{view}/{search}");
        if view == "overview" {
            assert_eq!(result.rows.len(), 62);
            assert!(result.next.is_none() && result.previous.is_none());
            assert_eq!(
                result.overview_counts,
                Some(OverviewCounts {
                    orchestrator: 62,
                    ..Default::default()
                })
            );
            let filtered = store
                .desktop_view(&ViewQuery {
                    view: view.into(),
                    project: Some(selected.id),
                    page_size: Some(2),
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(filtered.overview_counts.unwrap().orchestrator, 31);
        } else {
            assert!(result.rows.len() <= 2);
            assert!(result.overview_counts.is_none());
        }
    }
}
#[test]
fn stateless_archive_list_skips_execution_context_only_for_archived_task_rows() {
    let mut query = ViewQuery {
        view: "tasks".into(),
        bucket: Bucket::Archive,
        ..Default::default()
    };
    assert!(archive_list_only(&query));
    query.view = "intent".into();
    assert!(!archive_list_only(&query));
    query.view = "tasks".into();
    query.bucket = Bucket::Active;
    assert!(!archive_list_only(&query));
}

#[test]
fn lazy_scroll_reverse_lookahead_keeps_the_nearest_page_and_equal_time_id_cursor() {
    let rows = (1..=26)
        .rev()
        .map(|n| IntentRow {
            keep_active: false,
            depends_on: vec![],
            id: format!("00000000-0000-0000-0000-{n:012x}").parse().unwrap(),
            project_id: ProjectId::new(),
            revision: Revision(1),
            key: format!("TEST-{n}"),
            title: "Title".into(),
            intent_title: None,
            has_prompt: false,
            preview: "Preview".into(),
            status: TicketState::Done,
            state_changed_unix_ms: 1,
            draft: false,
            execution_command: None,
            requested_session: None,
            requested_runner: None,
            routing_note: String::new(),
            priority: 1,
            created_unix_ms: 42,
            updated_unix_ms: 42,
            attachment_count: 0,
        })
        .collect::<Vec<_>>();
    let newer = intent_page(rows.clone(), 25, true);
    assert_eq!(newer.rows, rows[1..]);
    assert_eq!(newer.next.unwrap().id, rows[1].id);
    let older = intent_page(rows.clone(), 25, false);
    assert_eq!(older.rows, rows[..25]);
    assert_eq!(older.next.unwrap().id, rows[24].id);
    assert!(intent_page(vec![], 25, true).next.is_none());
}
#[test]
fn stateless_scoped_reads_bind_native_arrays_without_json_parameter_shredding() {
    use tokio_postgres::types::{FromSql, ToSql, Type};
    let mut snapshot = DurableSnapshot::default();
    let ticket = TicketId::new();
    let routing = CommandId::new();
    snapshot.intent_routing_commands.insert(ticket, routing);
    let execution = CommandId::new().to_string();
    let values = overview_parameters(vec![execution.clone()], &snapshot, vec![ticket.to_string()]);
    let decode = |value: &pg::Value| {
        let mut bytes = bytes::BytesMut::new();
        value.to_sql_checked(&Type::TEXT_ARRAY, &mut bytes).unwrap();
        Vec::<String>::from_sql(&Type::TEXT_ARRAY, &bytes).unwrap()
    };
    assert_eq!(decode(&values[0]), [execution, routing.to_string()]);
    assert_eq!(decode(&values[1]), [ticket.to_string()]);
    let empty = overview_parameters(vec![], &DurableSnapshot::default(), vec![]);
    assert!(empty.iter().all(|value| decode(value).is_empty()));
}

#[test]
fn intent_page_queries_select_typed_metadata_and_page_local_attachment_counts_only() {
    let query = intent_rows_sql(
        "SELECT t.id FROM tickets t WHERE t.project_id=$1
        AND (t.created_ms,t.id)<($2::bigint,$3) ORDER BY t.created_ms DESC,t.id DESC LIMIT 26",
    );
    for forbidden in [
        "jsonb",
        "archive_metadata",
        "desktop_metadata",
        "input_blobs",
        "content_utf8",
        "acceptance_criteria",
        "SELECT *",
        "OFFSET",
    ] {
        assert!(
            !query.contains(forbidden),
            "Intent list query must not load {forbidden}"
        );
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
    let mut query = IntentQuery {
        before_time: Some(1),
        ..Default::default()
    };
    assert!(validate_query(&query).is_err());
    query.before_id = Some(TicketId::new());
    assert!(validate_query(&query).is_ok());
    query.before_time = Some(u64::MAX);
    assert!(validate_query(&query).is_err());
}
