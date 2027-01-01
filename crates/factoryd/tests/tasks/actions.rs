use super::*;

#[tokio::test]
pub(super) async fn explicit_intent_actions_requeue_prioritize_and_review_the_selected_work() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Explicit actions".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let submit = |prompt: &str| SubmitTask {
        runner_selection: None,
        include_project_knowledge: Some(false),
        grill_me: None,
        task: SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project.id,
            requested_session: None,
            prompt: prompt.into(),
            images: vec![],
        },
        edit_token: None,
        draft: false,
        files: vec![],
    };
    let normal = post_prompt(&s, "/v1/tasks/submit", &submit("Ordinary queued intent")).await;
    let ticket = post_prompt(
        &s,
        "/v1/tasks/submit",
        &submit("Implement this immediately"),
    )
    .await;
    let requeue = RunIntentAction {
        request_id: RequestId::new(),
        expected_revision: ticket.revision,
        action: IntentAction::Requeue,
    };
    let reopened = post_prompt(&s, &format!("/v1/tasks/{}/action", ticket.id), &requeue).await;
    assert_eq!(reopened.status, TicketState::Backlog);
    assert_eq!(reopened.execution_command, None);
    assert_eq!(
        s.run_intent_action(ticket.id, requeue, None)
            .unwrap()
            .revision,
        reopened.revision
    );
    assert!(s
        .run_intent_action(
            ticket.id,
            RunIntentAction {
                request_id: RequestId::new(),
                expected_revision: reopened.revision,
                action: IntentAction::Merge
            },
            None
        )
        .is_err());
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.run_intent_action(
        ticket.id,
        RunIntentAction {
            request_id: RequestId::new(),
            expected_revision: reopened.revision,
            action: IntentAction::Implement,
        },
        None,
    )
    .unwrap();
    let naming = title_request(&s, runner);
    assert_waiting_for_title(&s, ticket.id);
    decide(
        &s,
        &naming,
        r#"{"intent_title":"Implement prioritized task"}"#,
    );
    s.scheduler_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    let assign = s.task_payload(ticket.id).unwrap();
    let preparation = pending
        .iter()
        .find(|c| Some(c.id) == assign.execution_command)
        .unwrap();
    assert_eq!(preparation.kind, CommandKind::PrepareWorkspace);
    assert!(s
        .run_intent_action(
            ticket.id,
            RunIntentAction {
                request_id: RequestId::new(),
                expected_revision: assign.revision,
                action: IntentAction::Requeue
            },
            None
        )
        .is_err());
    prepare(&s, preparation);
    s.scheduler_tick().unwrap();
    let current = s.task_payload(ticket.id).unwrap();
    let implementer = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| Some(c.id) == current.execution_command)
        .unwrap();
    assert!(is_implementer(&implementer));
    assert!(implementer
        .agent_spec
        .as_ref()
        .unwrap()
        .prompt
        .contains(ticket.prompt.as_deref().unwrap()));
    assert_ne!(
        s.task_payload(normal.id).unwrap().execution_command,
        Some(implementer.id)
    );
    agent_reply(
        &s,
        &implementer,
        &format!("{PUBLICATION_PREPARED_PREFIX}\nImplementation report"),
    );
    let current = s.task_payload(ticket.id).unwrap();
    assert!(
        s.run_intent_action(
            ticket.id,
            RunIntentAction {
                request_id: RequestId::new(),
                expected_revision: current.revision,
                action: IntentAction::Validate,
            },
            None
        )
        .is_err(),
        "Do not duplicate an automatically queued review"
    );
    blocked_review_fixture(&path, ticket.id);
    let validating = s
        .run_intent_action(
            ticket.id,
            RunIntentAction {
                request_id: RequestId::new(),
                expected_revision: current.revision,
                action: IntentAction::Validate,
            },
            None,
        )
        .unwrap();
    assert_eq!(
        (validating.status, validating.execution_command),
        (TicketState::ValidationManualQueued, Some(implementer.id))
    );
    s.scheduler_tick().unwrap();
    for c in s
        .pending(runner)
        .unwrap()
        .iter()
        .filter(|c| c.kind == CommandKind::PrepareWorkspace)
    {
        prepare(&s, c);
    }
    s.scheduler_tick().unwrap();
    // The ordinary queued intent also owns a title-only turn on the shared
    // controller. Simulate its Runner response before expecting a Reviewer;
    // review must never overlap an outstanding controller command.
    let naming = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .filter(|c| {
            c.agent_spec.as_ref().is_some_and(|spec| {
                spec.role == "orchestrator" && spec.prompt.contains("title-only request")
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(naming.len(), 1);
    for command in naming {
        decide(&s, &command, r#"{"intent_title":"Ordinary queued intent"}"#);
    }
    s.scheduler_tick().unwrap();
    let review = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| {
            c.agent_spec
                .as_ref()
                .is_some_and(|spec| spec.review_of == Some(ticket.id))
        })
        .unwrap();
    assert_eq!(
        review.agent_spec.as_ref().unwrap().review_source,
        Some(implementer.id)
    );
    assert!(s
        .run_intent_action(
            ticket.id,
            RunIntentAction {
                request_id: RequestId::new(),
                expected_revision: validating.revision,
                action: IntentAction::Merge
            },
            None
        )
        .is_err());

    assert_ne!(review.stream_id, implementer.stream_id);
    agent_reply(&s, &review, r#"{"action":"approve"}"#);
    assert!(s
        .task_history(ticket.id, None)
        .unwrap()
        .entries
        .iter()
        .any(|entry| entry.command_id == Some(review.id)
            && entry.message == "Reviewer-Lauf abgeschlossen"));
    let assert_review = |commands: &[RunnerCommand]| {
        let [found]: [&RunnerCommand; 1] = commands
            .iter()
            .filter(|c| c.id == review.id)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert_eq!(found.state, CommandState::Succeeded);
        let spec = found.agent_spec.as_ref().unwrap();
        assert_eq!(spec.role, "reviewer");
        assert_eq!(spec.review_of, Some(ticket.id));
        assert_eq!(spec.review_source, Some(implementer.id));
        assert!(
            spec.prompt.is_empty(),
            "Reviewer prompt is execution detail"
        );
    };
    let context = s.intent_context(ticket.id, None).unwrap();
    assert_review(&context.commands);
    assert!(context
        .streams
        .iter()
        .any(|stream| stream.id == review.stream_id));
    let view = |id| {
        s.desktop_view(&desktop_reads::ViewQuery {
            view: "intent".into(),
            project: Some(project.id),
            intent: Some(id),
            ..Default::default()
        })
        .unwrap()
    };
    assert_review(&view(ticket.id).snapshot.commands);
    assert!(!view(normal.id)
        .snapshot
        .commands
        .iter()
        .any(|c| c.id == review.id));
    assert!(!s
        .intent_context(normal.id, None)
        .unwrap()
        .commands
        .iter()
        .any(|c| c.id == review.id));
}

#[test]
pub(super) fn explicit_merge_uses_only_the_confirmed_snapshot_and_does_not_require_a_reviewer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Manual approval".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let ticket = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Change".into(),
            description: "Change".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let implementer = s.pending(runner).unwrap().pop().unwrap();
    let stale = s.task_payload(ticket.id).unwrap().revision;
    agent_reply(
        &s,
        &implementer,
        &format!("{PUBLICATION_PREPARED_PREFIX}\nImplementation report"),
    );
    blocked_review_fixture(&path, ticket.id);
    let current = s.task_payload(ticket.id).unwrap();
    let device = DeviceId::new();
    let merge = |revision| RunIntentAction {
        request_id: RequestId::new(),
        expected_revision: revision,
        action: IntentAction::Merge,
    };
    assert!(s
        .run_intent_action(ticket.id, merge(stale), Some(device))
        .is_err());
    let request = merge(current.revision);
    let queued = s
        .run_intent_action(ticket.id, request.clone(), Some(device))
        .unwrap();
    assert_eq!(
        s.run_intent_action(ticket.id, request.clone(), Some(device))
            .unwrap()
            .execution_command,
        queued.execution_command
    );
    let [merger]: [RunnerCommand; 1] = s.pending(runner).unwrap().try_into().unwrap();
    assert_eq!(merger.id, queued.execution_command.unwrap());
    assert_eq!(direct_merge_source(&merger), Some(implementer.id));
    assert_eq!(merger.workspace_spec, implementer.workspace_spec);
    let evidence = s
        .events(0, 500)
        .unwrap()
        .events
        .into_iter()
        .find(|e| e.kind == "publication.manually_approved")
        .unwrap()
        .payload;
    assert_eq!(evidence["device_id"], serde_json::json!(device));
    assert_eq!(
        evidence["request_id"],
        serde_json::json!(request.request_id)
    );
    assert_eq!(
        evidence["source_command_id"],
        serde_json::json!(implementer.id)
    );
    assert_eq!(evidence["command_id"], serde_json::json!(merger.id));
    assert!(s
        .task_history(ticket.id, None)
        .unwrap()
        .entries
        .iter()
        .any(|entry| entry
            .message
            .contains("ohne Reviewer-Freigabe manuell freigegeben")));
    agent_reply(
        &s,
        &merger,
        &format!("{PUBLICATION_BLOCKED_PREFIX}\nTemporary publication failure"),
    );
    s.merger_tick().unwrap();
    let [retry]: [RunnerCommand; 1] = s.pending(runner).unwrap().try_into().unwrap();
    assert_eq!(direct_merge_source(&retry), Some(implementer.id));
    assert_ne!(retry.id, merger.id);
    agent_reply(&s, &retry, PUBLICATION_CONFIRMED_PREFIX);
    let finished = s.task_payload(ticket.id).unwrap();
    assert_eq!(
        finished.status,
        TicketState::TargetMainPending,
        "An agent's publication marker is not a registered target-main receipt"
    );
    assert!(s
        .run_intent_action(ticket.id, merge(finished.revision), Some(device))
        .is_err());
}

#[tokio::test]
pub(super) async fn long_http_prompt_reaches_its_own_worker_without_truncation_or_routing() {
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
    let ticket = post_prompt(
        &store,
        "/v1/tasks/submit-with-model",
        &models::SubmitTaskWithModel {
            depends_on: None,
            message_id: None,
            reasoning: Default::default(),
            submission: SubmitTask {
                runner_selection: None,
                include_project_knowledge: Some(false),
                grill_me: None,
                task: SaveTask {
                    request_id: RequestId::new(),
                    id: None,
                    expected_revision: Revision(0),
                    project_id: project.id,
                    requested_session: None,
                    prompt: prompt.clone(),
                    images: vec![],
                },
                edit_token: None,
                draft: false,
                files: vec![],
            },
            implementer: None,
            local_mcps: None,
        },
    )
    .await;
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
