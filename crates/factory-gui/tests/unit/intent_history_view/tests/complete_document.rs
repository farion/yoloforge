#[test]
fn captured_complete_intent_meets_the_first_visible_frame_budget() {
    let Some(path) = std::env::var_os("YOLOFORGE_INTENT_DOCUMENT_FIXTURE") else {
        return;
    };
    let raw = std::fs::read(path).unwrap();
    let started = Instant::now();
    let document: factory_protocol::desktop_reads::IntentDocument =
        serde_json::from_slice(&raw).unwrap();
    assert_document_visible_within_budget(document, started);
}

#[test]
fn live_complete_intent_meets_the_request_to_visible_frame_budget() {
    let Some(connection) = std::env::var_os("YOLOFORGE_INTENT_LIVE_CONNECTION") else {
        return;
    };
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(connection).unwrap()).unwrap();
    let value = &value["data"];
    let token = std::fs::read_to_string(value["credential_file"].as_str().unwrap()).unwrap();
    let client = factory_protocol::client::FactoryClient::new(
        value["server"].as_str().unwrap(),
        token.trim(),
    )
    .unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    for raw in std::env::var("YOLOFORGE_INTENT_LIVE_ID")
        .unwrap()
        .split(',')
    {
        let id: TicketId = raw.trim().parse().unwrap();
        let started = Instant::now();
        let document = runtime.block_on(client.intent_document(id)).unwrap();
        assert_eq!(document.payload.id, id);
        eprintln!(
            "Complete Intent HTTP and decode: {} ms",
            started.elapsed().as_millis()
        );
        assert_document_visible_within_budget(document, started);
    }
}

fn assert_document_visible_within_budget(
    document: factory_protocol::desktop_reads::IntentDocument,
    started: Instant,
) {
    assert!(document.is_complete());
    let mut app = crate::tests::fixture();
    let id = document.payload.id;
    let snapshot = app.fixture_snapshot_mut();
    snapshot
        .server_capabilities
        .push(factory_protocol::intent_history::CAPABILITY.into());
    snapshot.tickets = vec![document.context.intent.list_ticket()];
    snapshot.commands = document.context.commands.clone();
    snapshot.streams = document.context.streams.clone();
    snapshot.questions = document.context.questions.clone();
    app.view_intent(id);
    app.backend
        .emit_for_test(crate::backend::Event::IntentDocument(
            id,
            Ok(Box::new(document)),
        ));
    app.receive();
    let mut frames = 0;
    while frames < 120 && !app.tabs[0].intent_history.presented {
        draw(&mut app, vec![]);
        frames += 1;
    }
    let elapsed = started.elapsed();
    eprintln!(
        "Complete Intent: {} frames, {} ms through first visible layout",
        frames,
        elapsed.as_millis()
    );
    assert!(
        app.tabs[0].intent_history.presented,
        "complete document never became visible"
    );
    assert!(elapsed+Duration::from_secs_f64(frames as f64/60.)<Duration::from_secs(1),
        "decoding and first visible layout exceed the one-second budget: {elapsed:?}, {frames} frames");
}

#[test]
fn complete_document_publishes_all_runs_and_subagents_without_scroll_reads() {
    let (mut app, intent, root) = setup();
    app.tabs[0].intent_history.presented = false;
    app.tabs[0].initialized.clear();
    let mut command = app.tabs[0].intent_history.commands[&root].clone();
    command.state = CommandState::Succeeded;
    let mut older = command.clone();
    older.id = CommandId::new();
    older.created_unix_ms = 0;
    let payload = app.tabs[0].intent_history.payload.value.clone().unwrap();
    let context = factory_protocol::desktop_reads::IntentContext {
        workspaces: [(root, "/worker".into()), (older.id, "/older-worker".into())]
            .into_iter()
            .collect(),
        review_outcomes: Default::default(),
        integration: None,
        integration_pending: false,
        problem: None,
        runner_offline: false,
        intent: factory_protocol::desktop_reads::IntentRow::from_ticket(&payload),
        streams: vec![],
        commands: vec![older.clone(), command],
        questions: vec![],
        next_before: None,
    };
    let result=message("subagent",2,
        "<background-result kind=\"subagent\" state=\"completed\">\nEntire subagent result\n</background-result>");
    let mut result = (*result).clone();
    result.message["type"] = json!("user");
    let window = |entries: Vec<ArchivedMessage>| factory_protocol::ArchiveWindow {
        entries,
        positions: Default::default(),
        next_before: None,
        next_after: 2,
        latest_sequence: 2,
        more_newer: false,
        status: None,
    };
    let mut document = factory_protocol::desktop_reads::IntentDocument {
        context,
        payload,
        archives: [
            (
                older.id,
                window(vec![
                    (*message("old-answer", 1, "Entire old answer")).clone()
                ]),
            ),
            (root, window(vec![result])),
        ]
        .into_iter()
        .collect(),
        inputs: InputPage {
            entries: vec![],
            next_before: None,
        },
        history: TaskHistoryPage {
            entries: vec![],
            next_before: None,
        },
        settings: factory_protocol::IntentSettings {
            dependencies: vec![],
            revision: Revision(1),
            include_project_knowledge: true,
            grill_me: false,
            local_mcps: vec![],
            models: None,
        },
    };
    assert!(document.is_complete());
    document.archives.get_mut(&older.id).unwrap().next_before = Some(1);
    assert!(
        !document.is_complete(),
        "historical archive pages must not be published"
    );
    document.archives.get_mut(&older.id).unwrap().next_before = None;
    let removed = document.archives.remove(&older.id).unwrap();
    assert!(
        !document.is_complete(),
        "missing older executions must not be published"
    );
    document.archives.insert(older.id, removed);
    receive_document(&mut app, intent, document);
    assert_eq!(
        app.session_workspaces.get(&root).map(String::as_str),
        Some("/worker")
    );
    assert_eq!(
        app.session_workspaces.get(&older.id).map(String::as_str),
        Some("/older-worker")
    );
    let started = Instant::now();
    for _ in 0..16 {
        draw(&mut app, vec![]);
        if app.tabs[0].intent_history.presented {
            break;
        }
    }
    assert!(app.tabs[0].intent_history.presented);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "complete document layout exceeded one second"
    );
    assert_eq!(app.tabs[0].archives[&root][0].message["text"],
        "<background-result kind=\"subagent\" state=\"completed\">\nEntire subagent result\n</background-result>");
    assert_eq!(app.tabs[0].archives[&older.id].len(), 1);
    let request = app.next_request;
    for _ in 0..3 {
        draw(
            &mut app,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., 100000.),
                modifiers: Default::default(),
            }],
        );
    }
    assert_eq!(
        app.next_request, request,
        "scrolling must not request historical data"
    );
    assert!(app.tabs[0].loading.is_empty());
}
