#[test]
fn queued_answers_do_not_hide_the_next_open_question() {
    let app = crate::tests::fixture();
    let mut queued = app.snapshot.as_ref().unwrap().questions[0].clone();
    queued.id = "00000000-0000-0000-0000-000000000001".parse().unwrap();
    queued.state = QuestionState::AnswerQueued;
    let mut pending = queued.clone();
    pending.id = "00000000-0000-0000-0000-000000000002".parse().unwrap();
    pending.state = QuestionState::Pending;
    assert_eq!(
        question_for_composer([&queued, &pending].into_iter())
            .unwrap()
            .id,
        pending.id
    );
    assert_eq!(
        question_for_composer([&pending, &queued].into_iter())
            .unwrap()
            .id,
        pending.id
    );
}

#[test]
fn historical_execution_details_belong_to_the_intent_not_only_its_current_session() {
    let (mut app, _, root) = setup();
    let mut historical = app.tabs[0].intent_history.commands[&root].clone();
    historical.id = CommandId::new();
    historical.agent_spec = None;
    historical.agent_progress = None;
    historical.kind = CommandKind::TargetGit;
    historical.state = CommandState::Succeeded;
    historical.result = Some(CommandOutput::TargetGit {
        git_summary: "Complete historical Git output".into(),
        git_succeeded: true,
    });
    let mut header = historical.clone();
    header.result = None;
    app.tabs[0]
        .intent_history
        .commands
        .insert(header.id, header.clone());
    app.backend
        .emit_for_test(crate::backend::Event::SessionExecution(
            app.tabs[0].root,
            historical.id,
            Ok(historical.clone()),
        ));
    app.receive();
    assert!(app.tabs[0].execution_details.contains_key(&historical.id));
    app.backend
        .emit_for_test(crate::backend::Event::IntentPhaseRefresh(
            app.tabs[0].intent.unwrap(),
            Ok(Box::new(factory_protocol::desktop_reads::IntentContext {
                workspaces: Default::default(),
                integration_pending: false,
                intent: factory_protocol::desktop_reads::IntentRow::from_ticket(
                    &app.snapshot.as_ref().unwrap().tickets[0],
                ),
                commands: vec![header],
                streams: vec![],
                questions: vec![],
                next_before: None,
                problem: None,
                runner_offline: false,
                integration: None,
                review_outcomes: Default::default(),
            })),
        ));
    app.receive();
    assert!(
        app.tabs[0].intent_history.commands[&historical.id]
            .result
            .is_some(),
        "A compact phase refresh must not erase the full output"
    );
    let unrelated = CommandId::new();
    historical.id = unrelated;
    app.backend
        .emit_for_test(crate::backend::Event::SessionExecution(
            app.tabs[0].root,
            unrelated,
            Ok(historical),
        ));
    app.receive();
    assert!(
        !app.tabs[0].execution_details.contains_key(&unrelated),
        "An unrelated execution must not enter this Intent"
    );
}

#[test]
fn archive_retry_resumes_from_the_existing_cursor_without_erasing_history() {
    let (mut app, _, command) = setup();
    let entry = message("keep-this-message", 1, "Retained native history");
    app.tabs[0].archives.get_mut(&command).unwrap().push(entry);
    app.tabs[0].cursors.insert(command, 42);
    app.tabs[0]
        .archive_errors
        .insert(command, "Native archive fixture unavailable".into());
    app.tabs[0].follow = false;
    for _ in 0..4 {
        draw(&mut app, vec![]);
    }
    let rect = app
        .backend
        .context()
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-intent-archive-retry", command))))
        .unwrap();
    draw(&mut app, crate::tests::click_events(rect.center()));
    assert_eq!(app.tabs[0].loading[&command].1, ArchiveRead::Newer(42));
    assert_eq!(
        app.tabs[0].archives[&command][0].message["id"],
        "keep-this-message"
    );
}

#[test]
fn failed_question_detail_read_is_retryable_without_requesting_on_every_frame() {
    let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    let (mut app, _, command) = setup();
    question.command_id = command;
    question.session_id = app.tabs[0].intent_history.commands[&command].session_id();
    question.state = QuestionState::Pending;
    question.external.payload = json!({"_factory_metadata_only":true});
    let id = question.id;
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .questions
        .push(question);
    app.tabs[0].question_details_failed = true;
    for _ in 0..4 {
        draw(&mut app, vec![]);
    }
    assert!(app.tabs[0].question_details_loading.is_empty());
    let rect = app
        .backend
        .context()
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-intent-question-retry", id))))
        .unwrap();
    draw(&mut app, crate::tests::click_events(rect.center()));
    assert!(!app.tabs[0].question_details_failed);
    assert!(app.tabs[0].question_details_loading.contains(&id));
}
