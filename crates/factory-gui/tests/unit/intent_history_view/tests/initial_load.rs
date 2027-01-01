#[test]
fn initial_document_waits_for_every_reader_in_any_completion_order() {
    for order in [[0, 1, 2, 3], [3, 2, 1, 0], [1, 3, 0, 2], [2, 0, 3, 1]] {
        let (mut app, _, root) = setup();
        app.tabs[0].intent_history.presented = false;
        app.tabs[0].intent_settings.value = Some(None);
        let payload = app.tabs[0].intent_history.payload.value.take().unwrap();
        app.tabs[0].intent_history.inputs_loaded = false;
        app.tabs[0].intent_history.events_loaded = false;
        app.tabs[0].initialized.remove(&root);
        app.tabs[0]
            .archives
            .insert(root, vec![message("initial-tail", 1, "Initial tail")]);
        for (n, part) in order.into_iter().enumerate() {
            let text = draw(&mut app, vec![]);
            assert!(
                !text.iter().any(|t| t.contains("Initial tail")
                    || t.contains("Abschnitt öffnen")
                    || t.contains("Open section")),
                "{text:?}"
            );
            assert!(
                !app.tabs[0].intent_history.presented,
                "published before reader {n}"
            );
            match part {
                0 => app.tabs[0].intent_history.payload.value = Some(payload.clone()),
                1 => app.tabs[0].intent_history.inputs_loaded = true,
                2 => app.tabs[0].intent_history.events_loaded = true,
                _ => {
                    app.tabs[0].initialized.insert(root);
                    app.tabs[0].loading.remove(&root);
                }
            }
        }
        let mut visible = false;
        for _ in 0..16 {
            let text = draw(&mut app, vec![]);
            if text.iter().any(|t| t == "Initial tail") {
                visible = true;
                break;
            }
            assert!(!text
                .iter()
                .any(|t| t.contains("Abschnitt öffnen") || t.contains("Open section")));
        }
        assert!(visible, "complete document did not become visible");
    }
}

#[test]
fn first_visible_frame_has_measured_the_tail_and_is_already_at_the_end() {
    for size in [egui::vec2(800., 600.), egui::vec2(1360., 900.)] {
        let (mut app, _, root) = setup();
        app.tabs[0].intent_history.presented = false;
        app.tabs[0].intent_settings.value = Some(None);
        app.tabs[0].follow = false;
        app.tabs[0].archives.insert(
            root,
            (1..=90)
                .map(|n| {
                    message(
                        &format!("initial-{n}"),
                        n,
                        &format!(
                            "Message {n}\n{}",
                            "wrapped history ".repeat((n % 7 + 1) as usize)
                        ),
                    )
                })
                .collect(),
        );
        let ctx = app.backend.context().clone();
        let mut visible = false;
        for _ in 0..40 {
            crate::tests::shell_frame(&mut app, size, vec![]);
            if ctx.data(|d| d.get_temp::<bool>(egui::Id::new("test-intent-history-visible")))
                == Some(true)
            {
                let (_, rect, offset) = ctx
                    .data(|d| {
                        d.get_temp::<(egui::Id, egui::Rect, f32)>(egui::Id::new(
                            "test-intent-history-scroll",
                        ))
                    })
                    .unwrap();
                let (size, rendered_offset, measured) = ctx
                    .data(|d| {
                        d.get_temp::<(egui::Vec2, f32, bool)>(egui::Id::new(
                            "test-intent-history-geometry",
                        ))
                    })
                    .unwrap();
                assert!(measured);
                assert!(
                    (rendered_offset - offset).abs() < 0.5,
                    "first visible frame still corrected its offset"
                );
                assert!(
                    offset + rect.height() >= size.y - 1.,
                    "not at end: {offset} / {size:?} / {rect:?}"
                );
                assert!(app.tabs[0].follow);
                visible = true;
                break;
            }
        }
        assert!(visible, "tail layout never completed");
    }
}

#[test]
fn unchanged_poll_pages_do_not_invalidate_measured_layout() {
    let mut entries = BTreeMap::new();
    assert!(initial_load::merge_page(
        &mut entries,
        [(1, "first"), (2, "second")].into_iter()
    ));
    assert!(!initial_load::merge_page(
        &mut entries,
        [(1, "first"), (2, "second")].into_iter()
    ));
    assert!(initial_load::merge_page(
        &mut entries,
        [(2, "updated")].into_iter()
    ));
    assert_eq!(entries[&1], "first");
    assert_eq!(entries[&2], "updated");
}

#[test]
fn repeated_reader_responses_keep_the_document_layout_revision() {
    let (mut app, _, root) = setup();
    let entry = TaskHistoryEntry {
        sequence: 1,
        created_unix_ms: 1,
        message: "Existing event".into(),
        level: factory_protocol::TaskHistoryLevel::Info,
        log: None,
        command_id: Some(root),
        factory_order: None,
        review_rework: false,
        command_state: None,
    };
    let input = Input {
        sequence: 1,
        request_id: RequestId::new(),
        command_id: Some(root),
        accepted_unix_ms: 1,
        delivered_unix_ms: None,
        processed_unix_ms: None,
        prompt: "Existing input".into(),
        attachments: vec![],
        images: vec![],
    };
    for pass in 0..4 {
        app.tabs[0].intent_history.event_read.value = Some(TaskHistoryPage {
            entries: vec![entry.clone()],
            next_before: None,
        });
        app.tabs[0].intent_history.input_read.value = Some(InputPage {
            entries: vec![input.clone()],
            next_before: None,
        });
        draw(&mut app, vec![]);
        assert_eq!(
            app.tabs[0].intent_history.revision, 2,
            "unchanged poll {pass} reset the layout"
        );
    }
}

#[test]
fn settings_are_loaded_before_the_document_is_prepared() {
    let (mut app, _, _) = setup();
    app.tabs[0].intent_history.presented = false;
    for _ in 0..4 {
        draw(&mut app, vec![]);
    }
    assert!(!app.tabs[0].intent_history.presented);
    assert!(app.tabs[0].intent_settings.is_pending());
    app.tabs[0].intent_settings.value = Some(None);
    for _ in 0..12 {
        draw(&mut app, vec![]);
    }
    assert!(app.tabs[0].intent_history.presented);
}

#[test]
fn initial_question_details_are_part_of_publication_and_failure_is_actionable() {
    let (mut app, _, root) = setup();
    app.tabs[0].intent_history.presented = false;
    app.tabs[0].intent_settings.value = Some(None);
    let mut full = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    full.command_id = root;
    full.session_id = agent_session_id(root);
    full.external.payload = json!({"title":"Initial question","fields":[{
        "key":"q0","type":"string","title":"Choose","options":[{"value":"yes","label":"Yes"}]
    }]});
    let mut metadata = full.clone();
    metadata.external.payload = json!({"_factory_metadata_only":true});
    app.fixture_snapshot_mut().questions = vec![metadata];
    for _ in 0..4 {
        draw(&mut app, vec![]);
    }
    assert!(!app.tabs[0].intent_history.presented);
    assert!(app.tabs[0].question_details_loading.contains(&full.id));
    app.backend
        .emit_for_test(crate::backend::Event::SessionQuestions(
            app.tabs[0].root,
            vec![full.id],
            Err("HTTP 503".into()),
        ));
    app.receive();
    let text = draw(&mut app, vec![]);
    assert!(
        text.iter().any(|t| t == crate::tr!("Erneut versuchen")),
        "{text:?}"
    );
    assert!(!app.tabs[0].intent_history.presented);
    app.backend
        .emit_for_test(crate::backend::Event::SessionQuestions(
            app.tabs[0].root,
            vec![full.id],
            Ok(vec![full]),
        ));
    app.receive();
    for _ in 0..12 {
        draw(&mut app, vec![]);
    }
    assert!(app.tabs[0].intent_history.presented);
}

#[test]
fn bootstrap_requires_every_source_including_older_runs() {
    let (mut app, _, root) = setup();
    app.tabs[0].intent_settings.value = Some(None);
    let mut oldest = app.tabs[0].intent_history.commands[&root].clone();
    oldest.created_unix_ms = 1;
    app.tabs[0]
        .intent_history
        .commands
        .insert(root, oldest.clone());
    let mut before = oldest.clone();
    before.id = CommandId::new();
    before.created_unix_ms = 0;
    let mut hole = oldest.clone();
    hole.id = CommandId::new();
    hole.created_unix_ms = 2;
    let mut newest = oldest.clone();
    newest.id = CommandId::new();
    newest.created_unix_ms = 3;
    for c in [&before, &hole, &newest] {
        app.tabs[0].intent_history.commands.insert(c.id, c.clone());
    }
    app.tabs[0].initialized.insert(newest.id);
    let state = std::mem::take(&mut app.tabs[0].intent_history);
    assert!(!initial_load::ready(&mut app, 0, &state));
    assert!(app.tabs[0].loading.contains_key(&hole.id));
    assert!(app.tabs[0].loading.contains_key(&before.id));
    app.tabs[0].initialized.insert(hole.id);
    assert!(!initial_load::ready(&mut app, 0, &state));
    app.tabs[0].initialized.insert(before.id);
    assert!(initial_load::ready(&mut app, 0, &state));
}

#[test]
fn initial_context_is_required_and_uses_the_existing_context_request() {
    let (mut app, intent, _) = setup();
    app.tabs[0].intent_history.presented = false;
    app.tabs[0].intent_settings.value = Some(None);
    app.indexed_contexts.remove(&intent);
    app.intent_context_pending.remove(&intent);
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    assert!(app.intent_context_pending.contains(&intent));
    assert!(!app.tabs[0].intent_history.presented);
    app.indexed_contexts.insert(intent);
    app.intent_context_pending.remove(&intent);
    for _ in 0..12 {
        draw(&mut app, vec![]);
    }
    assert!(app.tabs[0].intent_history.presented);
}

#[test]
fn unified_initial_poll_leaves_bootstrap_to_the_complete_document_read() {
    let (mut app, _, root) = setup();
    let mut newest = app.tabs[0].intent_history.commands[&root].clone();
    newest.created_unix_ms = 10;
    let mut older = newest.clone();
    older.id = CommandId::new();
    older.created_unix_ms = 1;
    app.tabs[0].intent_history.commands.insert(root, newest);
    app.tabs[0]
        .intent_history
        .commands
        .insert(older.id, older.clone());
    app.tabs[0].phase_log = Some("integrator");
    app.tabs[0].initialized.clear();
    app.tabs[0].intent_history.presented = false;
    app.poll_tabs();
    assert!(!app.tabs[0].loading.contains_key(&root));
    assert!(!app.tabs[0].loading.contains_key(&older.id));
}

#[test]
fn failed_initial_archive_shows_error_instead_of_partial_history() {
    let (mut app, _, root) = setup();
    app.tabs[0].intent_history.presented = false;
    app.tabs[0].initialized.remove(&root);
    app.tabs[0]
        .archive_errors
        .insert(root, "Initial archive failed".into());
    app.tabs[0].archives.insert(
        root,
        vec![message("hidden", 1, "Never show partial history")],
    );
    let text = draw(&mut app, vec![]);
    assert!(
        text.iter().any(|t| t.contains("Initial archive failed")),
        "{text:?}"
    );
    assert!(!text
        .iter()
        .any(|t| t.contains("Never show partial history")));
    assert!(!app.tabs[0].intent_history.presented);
}
