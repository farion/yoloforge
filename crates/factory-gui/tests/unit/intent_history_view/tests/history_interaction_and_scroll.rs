#[test]
fn history_menu_jumps_to_the_exact_routing_run_in_the_loaded_document() {
    let (mut app, _, root) = setup();
    let mut first = app.tabs[0].intent_history.commands[&root].clone();
    first.created_unix_ms = 100;
    first.agent_spec.as_mut().unwrap().role = "orchestrator".into();
    let mut second = first.clone();
    second.id = CommandId::new();
    second.created_unix_ms = 200;
    let target = second.id;
    let tab = &mut app.tabs[0];
    tab.phase_commands.clear();
    tab.intent_history.commands = BTreeMap::from([(root, first), (target, second)]);
    tab.initialized.insert(target);
    tab.archives.insert(
        target,
        (1..=90)
            .map(|n| message(&format!("routing-{n}"), n, &format!("Routing answer {n}")))
            .collect(),
    );
    tab.follow = true;
    let ctx = app.backend.context().clone();
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let click = |app: &mut App, id| draw(app, crate::tests::click_events(rect(id).center()));
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let before = app.next_request;
    click(&mut app, egui::Id::new("test-session-more"));
    draw(&mut app, vec![]);
    click(&mut app, egui::Id::new("test-intent-history-button"));
    draw(&mut app, vec![]);
    assert!(app.dialog.is_none(), "History must not open a second view");
    click(
        &mut app,
        egui::Id::new(("test-intent-section-choice", target)),
    );
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.active_tab, 1);
    assert_eq!(app.tabs[0].root, root);
    assert_eq!(
        app.tabs[0].intent_history.anchor.map(|(key, _)| key),
        Some(egui::Id::new(("intent-section", target)))
    );
    assert_eq!(app.next_request, before);
    assert!(app.tabs[0].loading.is_empty());
}

#[test]
fn unified_history_shows_only_confirmed_merge_success_and_keeps_its_detail() {
    let (mut app, _, root) = setup();
    let command = app.tabs[0].intent_history.commands.get_mut(&root).unwrap();
    command.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    command.state = CommandState::Succeeded;
    let mut agent = command.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = "Model claimed success".into();
    command.result = Some(CommandOutput::Agent {
        agent: agent.clone(),
    });
    let success = crate::tr!("Merge erfolgreich durchgeführt.");
    assert!(!draw(&mut app, vec![]).iter().any(|text| text == success));
    agent.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}\nPublication detail");
    app.tabs[0]
        .intent_history
        .commands
        .get_mut(&root)
        .unwrap()
        .result = Some(CommandOutput::Agent { agent });
    let text = draw(&mut app, vec![]);
    assert!(text.iter().any(|text| text == success), "{text:?}");
    assert!(
        text.iter().any(|text| text.contains("Publication detail")),
        "{text:?}"
    );
}

#[test]
fn factory_actions_are_plain_icon_rows_not_prompt_blocks() {
    let (mut app, _, _) = setup();
    let event = TaskHistoryEntry {
        sequence: 1,
        created_unix_ms: 1798067298000,
        message: "Aufgabe eingereiht".into(),
        level: factory_protocol::TaskHistoryLevel::Info,
        log: Some("Original detail".into()),
        command_id: None,
        factory_order: None,
        review_rework: false,
        command_state: None,
    };
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            Row::Event(event.clone()).show(ui, &mut app, 0, None);
        });
    });
    let text = crate::tests::frame_text(&output);
    assert_eq!(
        text,
        vec![
            egui_phosphor::regular::FACTORY,
            "Aufgabe eingereiht",
            "Original detail"
        ]
    );
    assert!(!output
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Vec(_))));
}

#[test]
fn pending_native_form_in_unified_intent_can_be_selected_and_submitted_after_detail_load() {
    let (mut app, _, command) = setup();
    let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    question.command_id = command;
    question.session_id = agent_session_id(command);
    question.external.payload = json!({"title":"Questions","fields":[{
        "key":"q0","type":"string","title":"Quelldaten für YOLO-720","custom":true,
        "options":[{"label":"Quelldaten bereitstellen","value":"Quelldaten bereitstellen"},
            {"label":"Nur Worktree verfügbar","value":"Nur Worktree verfügbar"}]
    }]});
    let mut metadata = question.clone();
    metadata.external.payload = json!({"_factory_metadata_only":true});
    let snapshot = app.fixture_snapshot_mut();
    snapshot.tickets[0].status = TicketState::ImplementationNeedsReply;
    snapshot.questions = vec![metadata];
    app.tabs[0]
        .intent_history
        .payload
        .value
        .as_mut()
        .unwrap()
        .status = TicketState::ImplementationNeedsReply;
    draw(&mut app, vec![]);
    let root = app.tabs[0].root;
    app.backend
        .emit_for_test(crate::backend::Event::SessionQuestions(
            root,
            vec![question.id],
            Ok(vec![question.clone()]),
        ));
    app.receive();
    let mut text = vec![];
    for _ in 0..3 {
        text = draw(&mut app, vec![]);
    }
    assert!(
        text.iter().any(|text| text == "Quelldaten bereitstellen"),
        "A native form must offer its choices, not just a disabled answer editor: {text:?}"
    );
    let option = app
        .backend
        .context()
        .data(|data| {
            data.get_temp::<egui::Rect>(egui::Id::new((
                "test-question-option",
                "Quelldaten bereitstellen",
            )))
        })
        .unwrap();
    assert!(
        option.center().y < 900.0,
        "Choice must be on screen: {option:?}"
    );
    draw(
        &mut app,
        crate::tests::click_events(option.left_center() + egui::vec2(6.0, 0.0)),
    );
    draw(&mut app, vec![]);
    assert_eq!(
        app.settings
            .question_drafts
            .iter()
            .find(|draft| draft.question == question.id)
            .map(|draft| &draft.values["q0"]),
        Some(&json!("Quelldaten bereitstellen")),
        "Selecting a visible choice must preserve the answer draft"
    );
    assert!(
        app.backend
            .context()
            .data(|data| data
                .get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", command))))
            .unwrap(),
        "A valid selected answer must enable submit"
    );
    let submit = app
        .backend
        .context()
        .data(|data| {
            data.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", command)))
        })
        .unwrap();
    draw(&mut app, crate::tests::click_events(submit.center()));
    let request = app
        .settings
        .pending
        .iter()
        .find(|request| request.path == format!("/v1/questions/{}/answer", question.id))
        .expect("Answer must be queued");
    assert_eq!(
        request.body["answer"],
        json!({"q0":"Quelldaten bereitstellen"})
    );
}

#[test]
fn stale_form_details_reload_once_and_failed_loads_do_not_loop_or_render_an_invalid_form() {
    let (mut app, _, command) = setup();
    let mut old = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    old.command_id = command;
    old.session_id = agent_session_id(command);
    let mut current = old.clone();
    current.update_seq = Revision(old.update_seq.0 + 1);
    current.external.payload = json!({"_factory_metadata_only":true});
    app.fixture_snapshot_mut().questions = vec![current.clone()];
    app.tabs[0].question_details.insert(old.id, old);
    draw(&mut app, vec![]);
    assert!(
        app.tabs[0].question_details_loading.contains(&current.id),
        "An old cached revision must not suppress the current form request"
    );
    let root = app.tabs[0].root;
    app.backend
        .emit_for_test(crate::backend::Event::SessionQuestions(
            root,
            vec![current.id],
            Err("HTTP 503".into()),
        ));
    app.receive();
    for _ in 0..3 {
        let text = draw(&mut app, vec![]);
        assert!(
            app.tabs[0].question_details_loading.is_empty(),
            "A failed read must not be re-enqueued on each render frame"
        );
        assert!(text
            .iter()
            .any(|text| text == crate::tr!("Erneut versuchen")));
        assert!(!text.iter().any(|text| text.contains("Frageformat")));
    }
}

#[test]
fn unified_phase_composer_locks_only_sending_and_keeps_one_draft() {
    for language in [
        crate::i18n::Language::German,
        crate::i18n::Language::English,
    ] {
        crate::i18n::set_language(language);
        let (mut app, intent, _) = setup();
        crate::i18n::set_language(language);
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        let stable = CommandId(intent.0);
        app.session_prompts.get_mut(&stable).unwrap().draft.prompt =
            "Entwurf über alle Phasen".into();
        for (phase, label, enabled, menu) in [
            (TicketState::Ready, crate::tr!("Ergänzen"), true, false),
            (
                TicketState::ImplementationPreparing,
                crate::tr!("Ergänzen"),
                true,
                false,
            ),
            (TicketState::InProgress, crate::tr!("Reinrufen"), true, true),
            (TicketState::Validating, crate::tr!("Senden"), false, false),
            (
                TicketState::IntegrationQueued,
                crate::tr!("Senden"),
                false,
                false,
            ),
            (
                TicketState::TargetMainPending,
                crate::tr!("Senden"),
                false,
                false,
            ),
            (
                TicketState::WaitingAcceptance,
                crate::tr!("Nacharbeit anfordern"),
                true,
                false,
            ),
        ] {
            app.fixture_snapshot_mut().tickets[0].status = phase;
            let text = draw(&mut app, vec![]);
            assert!(text.iter().any(|t| t == label), "{phase:?}: {text:?}");
            let ctx = app.backend.context();
            assert_eq!(
                ctx.data(
                    |d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", stable)))
                )
                .unwrap(),
                enabled,
                "{phase:?}"
            );
            assert_eq!(
                app.session_prompts[&stable].draft.prompt,
                "Entwurf über alle Phasen"
            );
            assert!(!text
                .iter()
                .any(|t| t == crate::tr!("Nach Abschluss senden")));
            assert_eq!(app.session_prompts.len(), 1);
            if menu {
                let rect = ctx
                    .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-delivery-menu")))
                    .unwrap();
                draw(&mut app, crate::tests::click_events(rect.center()));
                let text = draw(&mut app, vec![]);
                assert!(!text
                    .iter()
                    .any(|t| t == crate::tr!("Nach Abschluss senden")));
                assert!(text
                    .iter()
                    .any(|t| t == crate::tr!("Beim nächsten Schritt senden")));
                assert!(text
                    .iter()
                    .any(|t| t == crate::tr!("Unterbrechen und sofort senden")));
                draw(
                    &mut app,
                    vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
        }
        app.fixture_snapshot_mut().tickets[0].status = TicketState::Validating;
        draw(&mut app, vec![]);
        let rect = app
            .backend
            .context()
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-prompt")))
            .unwrap();
        draw(&mut app, crate::tests::click_events(rect.center()));
        draw(
            &mut app,
            vec![egui::Event::Text(" Zusätzlicher Entwurf".into())],
        );
        assert!(app.session_prompts[&stable]
            .draft
            .prompt
            .contains("Zusätzlicher Entwurf"));
        assert!(app.settings.pending.is_empty());
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn supplement_before_any_native_session_has_a_durable_intent_target() {
    let (mut app, intent, _) = setup();
    let s = app.fixture_snapshot_mut();
    s.tickets[0].status = TicketState::Ready;
    s.tickets[0].execution_command = None;
    s.commands.clear();
    app.tabs[0].intent_history.commands.clear();
    app.tabs[0].phase_commands.clear();
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let stable = CommandId(intent.0);
    app.session_prompts.get_mut(&stable).unwrap().draft.prompt = "Zusatz vor dem Start".into();
    draw(&mut app, vec![]);
    let rect = app
        .backend
        .context()
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", stable))))
        .unwrap();
    draw(&mut app, crate::tests::click_events(rect.center()));
    let [request] = app.settings.pending.as_slice() else {
        panic!("one durable input expected")
    };
    assert_eq!(request.path, format!("/v1/tasks/{intent}/inputs"));
    assert_eq!(request.body["delivery"], "steer");
    let request = request.clone();
    let request_id = serde_json::from_value(request.body["request_id"].clone()).unwrap();
    app.backend.emit_for_test(crate::backend::Event::Request(
        request.id,
        Ok(json!(factory_protocol::intent_history::InputReceipt {
            sequence: 1,
            request_id,
            ticket_id: intent,
            accepted_unix_ms: 100,
        })),
    ));
    app.receive();
    draw(&mut app, vec![]);
    let input = &app.tabs[0].intent_history.inputs[&1];
    assert_eq!(input.prompt, "Zusatz vor dem Start");
    assert_eq!(input.delivered_unix_ms, None);
    assert_eq!(input.processed_unix_ms, None);
    assert!(app.snapshot.as_ref().unwrap().manual_sessions.is_empty());
}

#[test]
fn history_prepend_and_live_tail_preserve_the_readers_native_anchor() {
    let (mut app, _, root) = setup();
    for n in 1..=100 {
        let id = format!("native-{n}");
        app.tabs[0].message_positions.insert(id.clone(), 100 + n);
        app.tabs[0].archives.get_mut(&root).unwrap().push(message(
            &id,
            n,
            &format!("Native message {n}"),
        ));
    }
    for _ in 0..5 {
        draw(&mut app, vec![]);
    }
    let ctx = app.backend.context().clone();
    let (scroll, _, _) = ctx
        .data(|d| {
            d.get_temp::<(egui::Id, egui::Rect, f32)>(egui::Id::new("test-intent-history-scroll"))
        })
        .unwrap();
    let mut saved = egui::scroll_area::State::load(&ctx, scroll).unwrap();
    saved.offset.y = 800.;
    saved.store(&ctx, scroll);
    app.tabs[0].follow = false;
    for _ in 0..5 {
        draw(&mut app, vec![]);
    }
    let prior = app.tabs[0].intent_history.anchor.unwrap();
    for n in 1..=20 {
        let id = format!("older-{n}");
        app.tabs[0].message_positions.insert(id.clone(), n);
        app.tabs[0].archives.get_mut(&root).unwrap().push(message(
            &id,
            100 + n,
            &format!("Older native {n}"),
        ));
    }
    app.tabs[0].history_prepended = true;
    for _ in 0..8 {
        draw(&mut app, vec![]);
    }
    let after = app.tabs[0].intent_history.anchor.unwrap();
    assert_eq!(after.0, prior.0);
    assert!(
        (after.1 - prior.1).abs() < 2.,
        "before={prior:?} after={after:?}"
    );
    assert!(!app.tabs[0].follow);
    app.tabs[0]
        .message_positions
        .insert("live-tail".into(), 10000);
    app.tabs[0].archives.get_mut(&root).unwrap().push(message(
        "live-tail",
        200,
        "New live message",
    ));
    for _ in 0..5 {
        draw(&mut app, vec![]);
    }
    let tail = app.tabs[0].intent_history.anchor.unwrap();
    assert_eq!(tail.0, prior.0);
    assert!((tail.1 - prior.1).abs() < 2.);
    assert!(!app.tabs[0].follow);
}

#[test]
fn prepending_tools_preserves_the_visible_call_inside_an_expanded_shared_group() {
    let (mut app, _, root) = setup();
    let tool = |id: &str, sequence| {
        Arc::new(ArchivedMessage {
            sequence,
            sample_revision: 1,
            captured_unix_ms: sequence,
            message: json!({"id":id,"type":"assistant","content":[{"type":"tool","id":format!("call-{id}"),"name":"read",
            "state":{"status":"completed","input":{"path":id},"output":"Full native tool output"}}]}),
        })
    };
    for n in 1..=30 {
        let id = format!("tool-{n}");
        app.tabs[0].message_positions.insert(id.clone(), 100 + n);
        app.tabs[0]
            .archives
            .get_mut(&root)
            .unwrap()
            .push(tool(&id, n));
    }
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let ctx = app.backend.context().clone();
    let frame = crate::tests::shell_frame(&mut app, egui::vec2(1360., 900.), vec![]);
    let group = frame
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text().starts_with("+ ") => {
                Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
            }
            _ => None,
        })
        .expect("shared collapsed tool group");
    draw(&mut app, crate::tests::click_events(group.center()));
    for _ in 0..4 {
        draw(&mut app, vec![]);
    }
    let (scroll, _, _) = ctx
        .data(|d| {
            d.get_temp::<(egui::Id, egui::Rect, f32)>(egui::Id::new("test-intent-history-scroll"))
        })
        .unwrap();
    let mut saved = egui::scroll_area::State::load(&ctx, scroll).unwrap();
    saved.offset.y = 800.;
    saved.store(&ctx, scroll);
    app.tabs[0].follow = false;
    for _ in 0..5 {
        draw(&mut app, vec![]);
    }
    let prior = app.tabs[0].intent_history.anchor.unwrap();
    for n in 1..=5 {
        let id = format!("older-tool-{n}");
        app.tabs[0].message_positions.insert(id.clone(), n);
        app.tabs[0]
            .archives
            .get_mut(&root)
            .unwrap()
            .push(tool(&id, 100 + n));
    }
    app.tabs[0].history_prepended = true;
    for _ in 0..8 {
        draw(&mut app, vec![]);
    }
    let after = app.tabs[0].intent_history.anchor.unwrap();
    assert_eq!(prior.0, after.0);
    assert!(
        (prior.1 - after.1).abs() < 2.,
        "before={prior:?} after={after:?}"
    );
}

#[test]
fn a_revised_message_above_the_viewport_preserves_native_identity_order_and_scroll() {
    let (mut app, _, root) = setup();
    for n in 1..=80 {
        let id = format!("native-{n}");
        app.tabs[0].message_positions.insert(id.clone(), n);
        app.tabs[0].archives.get_mut(&root).unwrap().push(message(
            &id,
            n,
            &format!("Original {n}"),
        ));
    }
    for _ in 0..4 {
        draw(&mut app, vec![]);
    }
    let ctx = app.backend.context().clone();
    let (scroll, _, _) = ctx
        .data(|d| {
            d.get_temp::<(egui::Id, egui::Rect, f32)>(egui::Id::new("test-intent-history-scroll"))
        })
        .unwrap();
    let mut saved = egui::scroll_area::State::load(&ctx, scroll).unwrap();
    saved.offset.y = 800.;
    saved.store(&ctx, scroll);
    app.tabs[0].follow = false;
    for _ in 0..5 {
        draw(&mut app, vec![]);
    }
    let prior = app.tabs[0].intent_history.anchor.unwrap();
    let order = app.tabs[0].intent_history.layout.clone();
    let entry = &mut app.tabs[0].archives.get_mut(&root).unwrap()[0];
    let revision = Arc::make_mut(entry);
    revision.sample_revision += 1;
    revision.message["text"] = json!("Revised native output\n\n".repeat(25));
    for _ in 0..8 {
        draw(&mut app, vec![]);
    }
    let after = app.tabs[0].intent_history.anchor.unwrap();
    assert_eq!(app.tabs[0].intent_history.layout, order);
    assert_eq!(prior.0, after.0);
    assert!(
        (prior.1 - after.1).abs() < 2.,
        "before={prior:?} after={after:?}"
    );
    let (_, _, offset) = ctx
        .data(|d| {
            d.get_temp::<(egui::Id, egui::Rect, f32)>(egui::Id::new("test-intent-history-scroll"))
        })
        .unwrap();
    assert!(
        offset > 900.,
        "the revised prefix changed height, rather than only its text"
    );
}

#[test]
fn repeated_native_archives_keep_the_original_turn_owner_and_full_text() {
    let (app, _, root) = setup();
    let original = app.snapshot.as_ref().unwrap().commands[0].clone();
    let mut next = original.clone();
    next.id = CommandId::new();
    next.created_unix_ms = original.created_unix_ms + 1;
    next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root,
        previous_command_id: root,
    });
    let commands = BTreeMap::from([(root, original), (next.id, next.clone())]);
    let mut entries = vec![
        (
            next.id,
            message(&agent_message_id(root), 1, "Original input"),
        ),
        (
            next.id,
            message("first-answer", 2, "Keep the complete first answer"),
        ),
        (
            next.id,
            message(&agent_message_id(next.id), 3, "Rework input"),
        ),
        (
            next.id,
            message("second-answer", 4, "Keep the complete next answer"),
        ),
    ];
    let bodies = entries
        .iter()
        .map(|(_, m)| m.message.clone())
        .collect::<Vec<_>>();
    order_runs(&commands, &mut entries);
    assert_eq!(
        entries.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
        vec![root, root, next.id, next.id]
    );
    assert_eq!(
        entries
            .iter()
            .map(|(_, m)| m.message.clone())
            .collect::<Vec<_>>(),
        bodies
    );
}

#[test]
fn section_menu_scrolls_within_the_complete_document_without_archive_requests() {
    let (mut app, _, root) = setup();
    let mut target = app.tabs[0].intent_history.commands[&root].clone();
    target.id = CommandId::new();
    target.created_unix_ms = target.created_unix_ms.saturating_sub(100);
    let mut gap = target.clone();
    gap.id = CommandId::new();
    gap.created_unix_ms += 50;
    target.state = CommandState::Pending;
    app.tabs[0]
        .intent_history
        .commands
        .insert(target.id, target.clone());
    app.tabs[0]
        .intent_history
        .commands
        .insert(gap.id, gap.clone());
    app.tabs[0].initialized.insert(gap.id);
    app.tabs[0]
        .archives
        .insert(gap.id, vec![message("gap-answer", 2, "Gap answer")]);
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let ctx = app.backend.context().clone();
    let menu = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-jump-menu")))
        .unwrap();
    draw(&mut app, crate::tests::click_events(menu.center()));
    draw(&mut app, vec![]);
    let option = ctx
        .data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new(("test-intent-section-choice", target.id)))
        })
        .unwrap();
    let request = app.next_request;
    draw(&mut app, crate::tests::click_events(option.center()));
    for _ in 0..5 {
        draw(&mut app, vec![]);
    }
    assert_eq!(app.next_request, request);
    assert!(app.tabs[0].loading.is_empty());
    assert_eq!(app.tabs[0].intent_history.jump, None);
    assert!(!app.tabs[0].follow);
    assert!(app.tabs[0].initialized.contains(&gap.id));
}

#[test]
fn full_history_keeps_factory_events_before_the_first_execution() {
    let (mut app, _, root) = setup();
    let created = app.tabs[0].intent_history.commands[&root].created_unix_ms;
    app.tabs[0].intent_history.events.insert(
        1,
        TaskHistoryEntry {
            sequence: 1,
            created_unix_ms: created.saturating_sub(1),
            message: "Factory admission before native execution".into(),
            level: factory_protocol::TaskHistoryLevel::Info,
            log: Some("Full original Factory detail".into()),
            command_id: None,
            factory_order: None,
            review_rework: false,
            command_state: None,
        },
    );
    let mut text = vec![];
    for _ in 0..4 {
        text = draw(&mut app, vec![]);
    }
    assert!(text
        .iter()
        .any(|t| t == "Factory admission before native execution"));
    assert!(text.iter().any(|t| t == "Full original Factory detail"));
}

#[test]
fn unified_history_keeps_intent_settings_and_recovery_controls() {
    let (mut app, intent, command) = setup();
    let s = app.fixture_snapshot_mut();
    s.commands[0].agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    s.commands[0].state = CommandState::Failed;
    s.tickets[0].status = TicketState::MergerExhausted;
    s.intent_problems.push(factory_protocol::IntentProblem {
        ticket_id: intent,
        command_id: command,
        reason: "Merge fixture failed".into(),
        solution: None,
        mcp: None,
    });
    app.tabs[0].intent_settings.value = Some(None);
    let mut text = vec![];
    for _ in 0..4 {
        text = draw(&mut app, vec![]);
    }
    assert!(text.iter().any(|t| t == "Merge fixture failed"), "{text:?}");
    assert!(text.iter().any(|t| t == "Settings"), "{text:?}");
    assert!(
        app.backend
            .context()
            .data(|d| d
                .get_temp::<egui::Rect>(egui::Id::new(("test-intent-recovery-complete", intent))))
            .is_some()
    );
}

#[test]
fn unified_history_shows_native_archive_failures_inside_the_document() {
    let (mut app, _, command) = setup();
    app.tabs[0]
        .archive_errors
        .insert(command, "Native archive fixture unavailable".into());
    let mut text = vec![];
    for _ in 0..4 {
        text = draw(&mut app, vec![]);
    }
    assert!(
        text.iter()
            .any(|t| t == "Native archive fixture unavailable"),
        "{text:?}"
    );
    assert!(
        text.iter().any(|t| t == crate::tr!("Erneut versuchen")),
        "{text:?}"
    );
}

#[test]
fn original_order_and_settings_do_not_require_loading_all_native_history() {
    let (mut app, intent, command) = setup();
    let payload = app.tabs[0].intent_history.payload.value.as_mut().unwrap();
    payload.prompt = Some("Complete original order with older sessions still unloaded".into());
    app.tabs[0].older_cursors.insert(command, 10);
    app.intent_context_next.insert(intent, 123);
    app.tabs[0].intent_settings.value = Some(None);
    let mut text = vec![];
    for _ in 0..4 {
        text = draw(&mut app, vec![]);
    }
    assert!(
        text.iter()
            .any(|t| t == "Complete original order with older sessions still unloaded"),
        "{text:?}"
    );
    assert!(text.iter().any(|t| t == "Settings"), "{text:?}");
}
