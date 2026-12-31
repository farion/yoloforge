#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn intent_stays_in_orchestrator_until_streamed_title_is_valid() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("title");
    let store = Store::open_test(&path).unwrap();
    let project = store
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Title streaming".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&store);
    let runner = RunnerId::new();
    let ticket = store
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project.id,
            requested_session: None,
            prompt: "Bitte die Suche schneller machen".into(),
            images: vec![],
        }))
        .unwrap();
    store.autostart_runner(runner).unwrap();
    let routing = title_request(&store, runner);
    store
        .acknowledge(
            runner,
            routing.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: routing.ownership_epoch,
            },
        )
        .unwrap();

    let report = |revision, kind, text, final_scan_complete| {
        store.report_archive(runner, routing.id, ReportArchive {
            ownership_epoch: routing.ownership_epoch,
            batch: ArchiveBatch {
                session_id: routing.session_id(), revision, captured_unix_ms: revision, final_scan_complete,
                messages: vec![serde_json::json!({"id":"msg_stream","type":kind,"content":[{"type":"text","text":text}]})],
            },
        }).unwrap();
    };
    report(1, "user", r#"{"intent_title":"Nicht übernehmen","#, false);
    report(2, "assistant", r#"{"intent_title":"Suche bes"#, false);
    store.scheduler_tick().unwrap();
    assert_waiting_for_title(&store, ticket.id);

    report(
        3,
        "assistant",
        "```json\n{\"intent_title\":\"  Suche  beschleunigen  \",",
        false,
    );
    let titled = store.task_payload(ticket.id).unwrap();
    assert_eq!(titled.intent_title.as_deref(), Some("Suche beschleunigen"));
    assert_eq!(titled.prompt, ticket.prompt);
    store.scheduler_tick().unwrap();
    let assigned = store.task_payload(ticket.id).unwrap();
    assert_eq!(assigned.status, TicketState::ImplementationPreparing);
    assert_eq!(
        assigned.status.overview(),
        IntentOverviewColumn::Implementer
    );
    assert!(assigned.execution_command.is_some());

    let response = r#"{"intent_title":"Anderer Titel","action":"new","reason":"New workspace"}"#;
    report(4, "assistant", response, true);
    decide(&store, &routing, response);
    store.scheduler_tick().unwrap();
    let routed = store.task_payload(ticket.id).unwrap();
    assert_eq!(routed.intent_title, titled.intent_title);
    assert_eq!(routed.execution_command, assigned.execution_command);
}

pub(super) fn assert_waiting_for_title(store: &Store, id: TicketId) {
    let ticket = store.task_payload(id).unwrap();
    assert!(ticket.intent_title.is_none());
    assert_eq!(ticket.status.overview(), IntentOverviewColumn::Orchestrator);
    assert!(ticket.execution_command.is_none());
    assert!(!store
        .snapshot()
        .unwrap()
        .streams
        .iter()
        .any(|s| s.ticket_ids.contains(&id)));
}

pub(super) fn title_request(store: &Store, runner: RunnerId) -> RunnerCommand {
    store.scheduler_tick().unwrap();
    for preparation in store.pending(runner).unwrap().iter().filter(|c| {
        c.kind == CommandKind::PrepareWorkspace
            && store
                .snapshot()
                .unwrap()
                .streams
                .iter()
                .any(|s| s.id == c.stream_id && s.ticket_ids.is_empty())
    }) {
        prepare(store, preparation);
    }
    store.scheduler_tick().unwrap();
    store
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| {
            c.agent_spec.as_ref().is_some_and(|s| {
                s.role == "orchestrator" && s.read_only && s.prompt.contains("title-only request")
            })
        })
        .unwrap()
}

#[test]
#[ignore = "Requires explicit permission to start a test database"]
pub(super) fn queued_intents_get_a_title_on_the_first_tick_without_an_implementation_slot() {
    for pinned_offline in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("early-titles");
        let store = Store::open_test(&path).unwrap();
        let project = store
            .create_project(CreateProject {
                logo: None,
                key: None,
                request_id: RequestId::new(),
                name: "Early titles".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        configure_models(&store);
        let runner = RunnerId::new();
        let selected = pinned_offline.then(RunnerId::new);
        if let Some(selected) = selected {
            let db = factoryd::database::Connection::open_test(&path).unwrap();
            db.execute(
                "INSERT INTO runner_identities(id,name) VALUES($1,'Offline Runner')",
                [selected.to_string()],
            )
            .unwrap();
        }
        let save = |prompt: &str, runner_id: Option<RunnerId>| {
            store
                .submit_task(SubmitTask {
                    task: SaveTask {
                        request_id: RequestId::new(),
                        id: None,
                        expected_revision: Revision(0),
                        project_id: project.id,
                        requested_session: None,
                        prompt: prompt.into(),
                        images: vec![],
                    },
                    files: vec![],
                    draft: false,
                    edit_token: None,
                    include_project_knowledge: Some(false),
                    grill_me: None,
                    runner_selection: runner_id.map(|runner_id| IntentRunnerSelection {
                        runner_id: Some(runner_id),
                    }),
                })
                .unwrap()
        };
        let first = save("Occupy one implementation slot", None);
        store.autostart_runner(runner).unwrap();
        let policy = store.scheduler_policy(project.id).unwrap().unwrap();
        store
            .set_scheduler(
                project.id,
                SetScheduler {
                    request_id: RequestId::new(),
                    expected_revision: policy.revision,
                    enabled: true,
                    runner_ids: vec![runner],
                    max_parallel: if pinned_offline { 2 } else { 1 },
                },
            )
            .unwrap();
        let naming = title_request(&store, runner);
        decide(&store, &naming, r#"{"intent_title":"Occupy one slot"}"#);
        store.scheduler_tick().unwrap();
        let active = store
            .task_payload(first.id)
            .unwrap()
            .execution_command
            .unwrap();

        let queued = save("Improve queued search", selected);
        store.scheduler_tick().unwrap();
        let naming = store
            .pending(runner)
            .unwrap()
            .into_iter()
            .find(|c| {
                c.agent_spec.as_ref().is_some_and(|s| {
                    s.role == "orchestrator"
                        && s.read_only
                        && s.prompt.contains("Improve queued search")
                })
            })
            .expect("the first tick should already start title generation");
        let waiting = store.task_payload(queued.id).unwrap();
        assert_eq!(
            waiting.status,
            if pinned_offline {
                TicketState::WaitingRunner
            } else {
                queued.status
            }
        );
        decide(&store, &naming, r#"{"intent_title":"Improve search"}"#);
        store.scheduler_tick().unwrap();
        let titled = store.task_payload(queued.id).unwrap();
        assert_eq!(titled.intent_title.as_deref(), Some("Improve search"));
        assert_eq!(titled.status, waiting.status);
        assert_eq!(titled.requested_runner, selected);
        assert_eq!(titled.execution_command, None);
        assert_eq!(
            store.task_payload(first.id).unwrap().execution_command,
            Some(active)
        );
    }
}

#[test]
pub(super) fn draft_title_uses_first_saved_input_and_only_changes_on_changed_submission() {
    for changed_attachment in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_test(&dir.path().join("draft-title")).unwrap();
        let project = store
            .create_project(CreateProject {
                logo: None,
                key: None,
                request_id: RequestId::new(),
                name: "Draft title".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        configure_models(&store);
        let original_file = PromptFile::from_bytes("original.txt".into(), b"original").unwrap();
        let save = |previous: Option<&Ticket>, prompt: &str, file: PromptFile, draft| {
            store
                .submit_task(SubmitTask {
                    task: SaveTask {
                        request_id: RequestId::new(),
                        id: previous.map(|t| t.id),
                        expected_revision: previous.map_or(Revision(0), |t| t.revision),
                        project_id: project.id,
                        requested_session: None,
                        prompt: prompt.into(),
                        images: vec![],
                    },
                    files: vec![file],
                    draft,
                    edit_token: None,
                    include_project_knowledge: Some(false),
                    grill_me: None,
                    runner_selection: None,
                })
                .unwrap()
        };
        let first = save(None, "Fix the first issue", original_file.clone(), true);
        let edited = save(
            Some(&first),
            "This was edited without a Runner",
            original_file.clone(),
            true,
        );
        let runner = RunnerId::new();
        store.autostart_runner(runner).unwrap();
        let naming = title_request(&store, runner);
        let input = &naming.agent_spec.as_ref().unwrap().prompt;
        assert!(
            input.contains("Fix the first issue") && !input.contains("edited without a Runner")
        );
        decide(&store, &naming, r#"{"intent_title":"Fix first issue"}"#);
        store.scheduler_tick().unwrap();
        let titled = store.task_payload(first.id).unwrap();
        assert_eq!(titled.status, TicketState::Draft);
        assert_eq!(titled.revision, edited.revision);
        assert_eq!(titled.intent_title.as_deref(), Some("Fix first issue"));
        let edited_again = save(
            Some(&titled),
            "Another intermediate edit",
            original_file.clone(),
            true,
        );
        store.scheduler_tick().unwrap();
        assert_eq!(edited_again.intent_title, titled.intent_title);
        assert!(store.pending(runner).unwrap().is_empty());

        let submitted_file = if changed_attachment {
            PromptFile::from_bytes("new.txt".into(), b"replacement").unwrap()
        } else {
            original_file
        };
        let submitted = save(
            Some(&edited_again),
            "  Fix the first issue\n",
            submitted_file,
            false,
        );
        if changed_attachment {
            assert!(submitted.intent_title.is_none());
            let naming = title_request(&store, runner);
            assert!(naming.agent_spec.unwrap().prompt.contains("new.txt"));
        } else {
            assert_eq!(submitted.intent_title, titled.intent_title);
        }
    }
}

#[test]
pub(super) fn missing_intent_title_is_retried_before_implementation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open_test(&path).unwrap();
    let project = store
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Title backfill".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&store);
    let ticket = store
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project.id,
            requested_session: None,
            prompt: "Bitte die Suche schneller machen".into(),
            images: vec![],
        }))
        .unwrap();
    let runner = RunnerId::new();
    store.autostart_runner(runner).unwrap();
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    let id = ticket.id.to_string();
    let route = || {
        db.query_row(
            "SELECT count(*) FROM task_routing WHERE ticket_id=$1",
            [&id],
            |r| r.get::<_, u64>(0),
        )
        .unwrap()
    };
    let route_before = route();
    let naming = || {
        store.pending(runner).unwrap().into_iter().find(|c| {
            c.agent_spec.as_ref().is_some_and(|a| {
                a.role == "orchestrator" && a.read_only && a.prompt.contains("title-only request")
            })
        })
    };
    let first = title_request(&store, runner);
    assert_waiting_for_title(&store, ticket.id);
    decide(&store, &first, r#"{"intent_title":" "}"#);
    store.scheduler_tick().unwrap();
    assert_waiting_for_title(&store, ticket.id);
    assert!(
        naming().is_none(),
        "invalid replies should be retried with a delay"
    );
    db.execute(
        "UPDATE task_title_runs SET after_ms=0 WHERE ticket_id=$1",
        [&id],
    )
    .unwrap();
    store.scheduler_tick().unwrap();
    let retry = naming().unwrap();
    assert_ne!(retry.id, first.id);
    decide(
        &store,
        &retry,
        r#"{"intent_title":"Suche für alle Projekte beschleunigen jetzt","action":"discard","reason":"not a routing decision"}"#,
    );
    store.scheduler_tick().unwrap();

    let titled = store.task_payload(ticket.id).unwrap();
    assert_eq!(
        titled.intent_title.as_deref(),
        Some("Suche für alle Projekte beschleunigen")
    );
    assert_eq!(titled.prompt, ticket.prompt);
    assert_eq!(titled.status, TicketState::ImplementationPreparing);
    assert!(titled.execution_command.is_some());
    let route_after = route();
    assert_eq!(route_before, route_after);
    assert!(naming().is_none());
}

#[test]
pub(super) fn long_prompt_reaches_its_own_worker_without_truncation_or_routing() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Long prompt".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&store);
    let runner = RunnerId::new();
    let prompt = format!(
        "Implement changes\n{}Do not push.",
        "Details: ä, ö, ü.\n".repeat(3_000)
    );
    let ticket = store
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project.id,
            requested_session: None,
            prompt: prompt.clone(),
            images: vec![],
        }))
        .unwrap();
    assert_eq!(ticket.prompt.as_deref(), Some(prompt.as_str()));
    store.autostart_runner(runner).unwrap();
    route_new(&store, ticket.id);
    prepare(&store, &store.pending(runner).unwrap()[0]);
    store.scheduler_tick().unwrap();
    let worker = store.pending(runner).unwrap().pop().unwrap();
    assert!(is_implementer(&worker));
    assert_eq!(
        store.task_payload(ticket.id).unwrap().execution_command,
        Some(worker.id)
    );
    let spec = worker.agent_spec.unwrap();
    assert!(!spec.read_only);
    assert!(spec.prompt.starts_with(&prompt));
}
