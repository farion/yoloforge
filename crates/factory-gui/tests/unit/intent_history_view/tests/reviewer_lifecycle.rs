#[test]
fn live_review_keeps_its_native_answer_when_merge_is_already_newer() {
    for final_delta in [false, true] {
        let (mut app, _, root) = setup();
        let tab = &mut app.tabs[0];
        let mut review = tab.intent_history.commands[&root].clone();
        review.id = CommandId::new();
        review.created_unix_ms += 1;
        review.state = CommandState::Succeeded;
        review.agent_spec.as_mut().unwrap().role = "reviewer".into();
        let mut merge = review.clone();
        merge.id = CommandId::new();
        merge.created_unix_ms += 1;
        merge.agent_spec.as_mut().unwrap().role = "merger".into();
        tab.intent_history.commands.insert(merge.id, merge.clone());
        tab.intent_history
            .commands
            .insert(review.id, review.clone());
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
            .commands
            .extend([review.clone(), merge.clone()]);
        let mut window = factory_protocol::ArchiveWindow {
            entries: vec![],
            positions: Default::default(),
            next_before: None,
            next_after: 0,
            latest_sequence: 0,
            more_newer: false,
            status: Some(ArchiveStatus {
                session_id: review.session_id(),
                revision: 2,
                captured_unix_ms: 3,
                final_scan_complete: true,
            }),
        };
        if final_delta {
            tab.merge_archive_window(review.id, &window, false);
        }
        app.poll_tabs();
        assert!(app.tabs[0].loading.contains_key(&merge.id));
        let (request, mode) = app.tabs[0].loading[&review.id];
        assert_eq!(mode, ArchiveRead::Latest);
        window.entries.push(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id":"review-order","type":"user","text":"Reviewauftrag"}),
        });
        window.entries.push(ArchivedMessage {
            sequence: 2,
            sample_revision: 2,
            captured_unix_ms: 2,
            message: json!({"id":"review-answer","type":"assistant",
                "content":[{"type":"text","text":"{\"action\":\"approve\"}"}],
                "finish":"stop","model":{"id":"review-model"},"time":{"created":1,"completed":1001},
                "tokens":{"output":12}}),
        });
        window.next_after = 2;
        window.latest_sequence = 2;
        app.backend.emit_for_test(crate::backend::Event::Archive(
            review.id,
            request,
            mode,
            Ok(Box::new(window)),
        ));
        app.receive();
        app.poll_tabs();
        assert!(!app.tabs[0].loading.contains_key(&review.id));
        let entries = &app.tabs[0].archives[&review.id];
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].message["text"], "Reviewauftrag");
        assert_eq!(
            entries[1].message["content"][0]["text"],
            "{\"action\":\"approve\"}"
        );
        let text = draw(&mut app, vec![]);
        assert_eq!(
            text.iter()
                .filter(|line| line.contains(crate::tr!("Freigegeben")))
                .count(),
            1,
            "{text:?}"
        );
        assert!(
            text.iter().any(|line| line.contains("review-model")),
            "{text:?}"
        );
    }
}

fn lifecycle_event(sequence: u64, time: u64, command: CommandId, state: CommandState) -> Row {
    let mut row = event(sequence, time, command);
    if let Row::Event(e) = &mut row {
        e.command_state = Some(state);
        e.level = match state {
            CommandState::Succeeded => factory_protocol::TaskHistoryLevel::Success,
            CommandState::Failed => factory_protocol::TaskHistoryLevel::Error,
            _ => factory_protocol::TaskHistoryLevel::Info,
        };
    }
    row
}

#[test]
fn reviewer_start_precedes_the_answer_even_when_receipt_clock_is_late() {
    let (app, _, root) = setup();
    let mut command = app.tabs[0].intent_history.commands[&root].clone();
    command.created_unix_ms = 50;
    let rows = merge_rows(
        vec![native(root, "prompt", 100), native(root, "rework", 200)],
        vec![
            Row::Section(command, 1),
            lifecycle_event(1, 90, root, CommandState::Pending),
            lifecycle_event(2, 500, root, CommandState::Accepted),
            event(3, 600, root),
        ],
    );
    assert_eq!(
        labels(&rows),
        [
            format!("section/{root}"),
            "event/1".into(),
            "event/2".into(),
            "prompt".into(),
            "rework".into(),
            "event/3".into()
        ]
    );
}

#[test]
fn reviewer_completion_uses_answer_footer_and_preserves_original_data() {
    let (_, _, root) = setup();
    let original = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"review","type":"assistant","text":"Nacharbeit erforderlich",
            "finish":"stop","model":{"id":"review-model"},
            "time":{"created":100,"completed":200},"tokens":{"output":12}}),
    });
    let completed = lifecycle_event(2, 300, root, CommandState::Succeeded);
    let rows = merge_rows(
        vec![conversation::TranscriptRow::Message(root, original.clone())],
        vec![completed, event(3, 400, root)],
    );
    assert_eq!(labels(&rows), ["review", "event/3"]);
    let Row::Native(conversation::TranscriptRow::Message(_, message)) = &rows[0] else {
        panic!()
    };
    assert_eq!(
        message.message["_factory_turn_marker"]["outcome"],
        "succeeded"
    );
    assert!(
        original.message["_factory_turn_marker"].is_null(),
        "archive must not be changed"
    );
    assert_eq!(message.message["text"], original.message["text"]);
}

#[test]
fn reviewer_completion_without_answer_and_failures_remain_visible() {
    let (_, _, root) = setup();
    let rows = merge_rows(
        vec![],
        vec![lifecycle_event(1, 300, root, CommandState::Succeeded)],
    );
    assert_eq!(labels(&rows), ["event/1"]);
    let rows = merge_rows(
        vec![native(root, "answer-without-metrics", 100)],
        vec![
            lifecycle_event(1, 300, root, CommandState::Succeeded),
            lifecycle_event(2, 400, root, CommandState::Failed),
        ],
    );
    assert_eq!(
        labels(&rows),
        ["answer-without-metrics", "event/1", "event/2"]
    );
}

#[test]
fn factory_review_completion_renders_on_the_model_footer_not_as_a_status_row() {
    let (mut app, _, root) = setup();
    let reply = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"review","type":"assistant","text":"Nacharbeit erforderlich",
            "finish":"stop","model":{"id":"review-model"},
            "time":{"created":1000,"completed":2000},"tokens":{"output":12}}),
    });
    app.tabs[0].archives.insert(root, vec![reply.clone()]);
    let Row::Event(mut completed) = lifecycle_event(2, 2100, root, CommandState::Succeeded) else {
        panic!()
    };
    completed.message = "Reviewer-Lauf abgeschlossen".into();
    app.tabs[0].intent_history.events.insert(2, completed);
    app.tabs[0].follow = false;
    let output = crate::tests::shell_frame(&mut app, egui::vec2(1360., 900.), vec![]);
    let text = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(text) => Some(text),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!text
        .iter()
        .any(|text| text.galley.text().contains("Reviewer-Lauf abgeschlossen")));
    let footer = text
        .iter()
        .find(|text| text.galley.text().starts_with("review-model"))
        .expect("model footer");
    assert!(
        text.iter().any(
            |text| text.galley.text() == egui_phosphor::regular::CHECK_CIRCLE
                && (text.pos.y - footer.pos.y).abs() <= 3.0
        ),
        "completion must share the footer baseline"
    );
    assert!(
        app.tabs[0].intent_history.events.contains_key(&2),
        "original Factory event is retained"
    );
    assert!(
        reply.message["_factory_turn_marker"].is_null(),
        "original native archive is retained"
    );
}

#[test]
fn yolo_739_places_review_activity_before_the_completed_approval() {
    let (_, _, root) = setup();
    let original = Arc::new(ArchivedMessage {
        sequence: 559909,
        sample_revision: 3,
        captured_unix_ms: 1798291528550,
        message: json!({"id":"approval","type":"assistant","text":"{\"action\":\"approve\"}",
            "finish":"stop","model":{"id":"review-model"},
            "time":{"created":1798291523722_u64,"completed":1798291526356_u64}}),
    });
    // Historical events may lack command_state. Ordering must use native
    // response availability, not depend on newly added lifecycle metadata.
    let rows = merge_rows(
        vec![
            native(root, "prompt", 1798291523702),
            conversation::TranscriptRow::Message(root, original.clone()),
        ],
        vec![
            event(645357, 1798291524001, root),
            event(645361, 1798291524931, root),
            event(645376, 1798291528684, root),
            event(645381, 1798291529362, root),
        ],
    );
    assert_eq!(
        labels(&rows),
        [
            "prompt",
            "event/645357",
            "event/645361",
            "approval",
            "event/645376",
            "event/645381"
        ]
    );
    assert_eq!(original.message["time"]["created"], 1798291523722_u64);
}

#[test]
fn fact_gaps_use_completed_assistant_time_but_preserve_streams_and_native_positions() {
    let (_, _, root) = setup();
    for (value, expected) in [
        (
            json!({"type":"assistant","time":{"created":100,"completed":300}}),
            vec!["event/1", "answer", "earlier-clock"],
        ),
        (
            json!({"info":{"role":"assistant","time":{"created":100,"completed":300}}}),
            vec!["event/1", "answer", "earlier-clock"],
        ),
        (
            json!({"type":"assistant","time":{"created":100}}),
            vec!["answer", "earlier-clock", "event/1"],
        ),
        (
            json!({"type":"assistant","time":{"created":100,"completed":0}}),
            vec!["answer", "earlier-clock", "event/1"],
        ),
        (
            json!({"type":"user","time":{"created":100,"completed":300}}),
            vec!["answer", "earlier-clock", "event/1"],
        ),
    ] {
        let mut value = value;
        value["id"] = json!("answer");
        let answer = Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 400,
            message: value,
        });
        let rows = merge_rows(
            vec![
                conversation::TranscriptRow::Message(root, answer),
                native(root, "earlier-clock", 50),
            ],
            vec![event(1, 200, root)],
        );
        assert_eq!(labels(&rows), expected);
    }
}
