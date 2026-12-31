#[test]
fn indexed_intent_opens_before_targeted_context_and_survives_small_state_updates() {
    let mut app = crate::tests::fixture();
    let original = app.snapshot.as_ref().unwrap().as_ref().clone();
    let id = original.tickets[0].id;
    let root = original.commands[0].session_root();
    let mut list = original.clone();
    list.server_capabilities
        .push(desktop_reads::CAPABILITY.into());
    list.payloads_deferred = true;
    list.tickets[0].description = "Only a list preview".into();
    list.commands.clear();
    list.streams.clear();
    list.questions.clear();
    app.tabs.clear();
    app.active_tab = 0;
    app.snapshot = Some(std::sync::Arc::new(list.clone()));
    app.view_intent(id);
    assert!(app.intent_context_pending.contains(&id));
    assert_eq!(
        app.tabs.len(),
        1,
        "Navigation must not wait for the context response"
    );
    assert!(
        !app.indexed_contexts.contains(&id),
        "A list row is not loaded context"
    );
    assert_eq!(app.active_tab, 1);
    app.backend.emit_for_test(Event::IntentContext(
        id,
        Ok(desktop_reads::IntentContext {
            workspaces: Default::default(),
            integration_pending: false,
            review_outcomes: Default::default(),
            integration: None,
            intent: desktop_reads::IntentRow::from_ticket(&original.tickets[0]),
            commands: original.commands,
            streams: original.streams,
            questions: original.questions,
            next_before: Some(100),
            problem: None,
            runner_offline: false,
        }),
    ));
    app.receive();
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].intent, Some(id));
    assert_eq!(app.tabs[0].root, root);
    assert_eq!(app.intent_context_next.get(&id), Some(&100));
    list.tickets.clear();
    app.backend.emit_for_test(Event::Snapshot(Ok(list)));
    app.receive();
    let snapshot = app.snapshot.as_ref().unwrap();
    assert!(snapshot.tickets.iter().any(|ticket| ticket.id == id));
    assert!(snapshot
        .commands
        .iter()
        .any(|command| command.session_root() == root));
}

#[test]
fn acceptance_intent_opens_from_overview_when_phase_context_fails() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(desktop_reads::CAPABILITY.into());
    snapshot.payloads_deferred = true;
    snapshot.tickets[0].status = TicketState::WaitingAcceptance;
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    snapshot.questions.clear();
    let id = snapshot.tickets[0].id;
    let root = snapshot.commands[0].session_root();

    let ctx = app.backend.context().clone();
    let draw =
        |app: &mut App, events| crate::tests::shell_frame(app, egui::vec2(1340.0, 900.0), events);
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let card = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-flow-task", id))))
        .unwrap();
    draw(&mut app, crate::tests::click_events(card.center()));
    assert_eq!(
        app.active_tab, 1,
        "The click frame already selects the destination"
    );
    assert!(app.intent_context_pending.contains(&id));
    app.backend
        .emit_for_test(Event::IntentContext(id, Err("Request timed out".into())));
    app.receive();

    assert_eq!(app.active_tab, 1);
    assert_eq!(app.tabs[0].intent, Some(id));
    assert_eq!(app.tabs[0].root, root);
    assert!(!app.tabs[0].awaiting_session);
    assert!(!app.intent_context_pending.contains(&id));
    assert!(
        !app.indexed_contexts.contains(&id),
        "A partial view must not prevent a retry"
    );
    app.poll_tabs();
    assert_eq!(app.tabs[0].loading[&root].1, ArchiveRead::Latest);
}

#[test]
fn failed_intent_context_does_not_open_a_different_explicit_execution() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(desktop_reads::CAPABILITY.into());
    let id = snapshot.tickets[0].id;

    app.view_intent_run(id, Some(CommandId::new()));
    app.backend
        .emit_for_test(Event::IntentContext(id, Err("Request timed out".into())));
    app.receive();

    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].intent, Some(id));
    assert!(app.tabs[0].awaiting_session);
    assert!(app.intent_context_errors.contains_key(&id));
}

#[test]
fn completed_reviewer_from_compact_poll_remains_selectable_in_opencode() {
    let mut app = crate::tests::fixture();
    let original = app.snapshot.as_deref().unwrap().clone();
    let intent = &original.tickets[0];
    let implementation = &original.commands[0];
    let mut compact = original.clone();
    compact.questions.clear();
    compact
        .server_capabilities
        .push(desktop_reads::CAPABILITY.into());
    app.snapshot = Some(std::sync::Arc::new(compact.clone()));
    app.view_intent_run(intent.id, Some(implementation.id));
    app.backend.emit_for_test(Event::IntentContext(
        intent.id,
        Ok(desktop_reads::IntentContext {
            workspaces: Default::default(),
            integration_pending: false,
            review_outcomes: Default::default(),
            integration: None,
            intent: desktop_reads::IntentRow::from_ticket(intent),
            commands: compact.commands.clone(),
            streams: compact.streams.clone(),
            questions: vec![],
            next_before: None,
            problem: None,
            runner_offline: false,
        }),
    ));
    app.receive();
    assert_eq!(
        app.tabs[app.active_tab - 1].selected_execution,
        Some(implementation.id)
    );

    let mut review = implementation.clone();
    review.id = CommandId::new();
    review.created_unix_ms += 1;
    review.state = CommandState::Succeeded;
    review.agent_progress = None;
    let mut controller = original
        .streams
        .iter()
        .find(|s| s.id == implementation.stream_id)
        .unwrap()
        .clone();
    controller.id = StreamId::new();
    controller.ticket_ids.clear();
    review.stream_id = controller.id;
    let spec = review.agent_spec.as_mut().unwrap();
    spec.role = "reviewer".into();
    spec.read_only = true;
    spec.review_of = Some(intent.id);
    spec.review_source = Some(implementation.id);
    let mut with_review = compact.clone();
    with_review.streams.push(controller);
    with_review.commands.push(review.clone());
    app.backend.emit_for_test(Event::Snapshot(Ok(with_review)));
    app.receive();
    app.backend.emit_for_test(Event::Snapshot(Ok(compact)));
    app.receive();

    let ctx = app.backend.context().clone();
    let draw =
        |app: &mut App, events| crate::tests::shell_frame(app, egui::vec2(820.0, 560.0), events);
    let _ = draw(&mut app, vec![]);
    let text = crate::tests::frame_text(&draw(&mut app, vec![]));
    assert!(text.iter().any(|line| line == "Reviewer"));
    let rect = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", "Reviewer"))))
        .unwrap();
    let _ = draw(&mut app, crate::tests::click_events(rect.center()));
    assert_eq!(app.tabs.len(), 1);
    let tab = &app.tabs[app.active_tab - 1];
    assert_eq!(tab.intent, Some(intent.id));
    assert_eq!(tab.root, review.session_root());
    // The Reviewer phase opens its whole session, so follow-up reviews
    // are visible instead of filtering the transcript to a single turn.
    assert_eq!(tab.selected_execution, None);
}

#[test]
fn indexed_list_preview_without_attachments_still_requires_full_intent_read() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(desktop_reads::CAPABILITY.into());
    snapshot.payloads_deferred = true;
    let ticket = snapshot.tickets[0].clone();
    assert!(app.task_data(&ticket).is_none());
    assert!(app.task_loading.contains_key(&ticket.id));
    assert!(!app.task_payloads.contains_key(&ticket.id));
}
