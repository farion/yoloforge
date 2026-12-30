#[test]
fn failed_intent_can_be_requeued_from_its_dialog_without_duplicate_writes() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.tickets[0].status = TicketState::RecoveryQueued;
    snapshot.commands[0].kind = CommandKind::TargetGit;
    snapshot.commands[0].state = CommandState::Failed;
    snapshot.commands[0].agent_spec = None;
    snapshot.commands[0].agent_progress = None;
    snapshot.commands[0].result = Some(CommandOutput::TargetGit {
        git_succeeded: false, git_summary: "No staged changes".into(),
    });
    let ticket = snapshot.tickets[0].clone();
    let mut dialog = Dialog::task_read_only(app.server.clone(), ticket.project_id, &ticket, true);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, dialog: &mut Dialog, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))),
        events, ..Default::default()
    }, |ctx| { assert!(!dialog.show(ctx, app)); });
    for _ in 0..3 { let _ = render(&mut app, &mut dialog, vec![]); }
    let button: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-task-retry", ticket.id)))).unwrap();
    let _ = render(&mut app, &mut dialog, click_events(button.center()));
    let request = app.settings.pending.last().unwrap().clone();
    assert_eq!(request.path, format!("/v1/tasks/{}/retry", ticket.id));
    assert_eq!(request.body["expected_revision"], json!(ticket.revision));
    assert_eq!(request.body["previous_command"], json!(ticket.execution_command));
    let count = app.settings.pending.len();
    app.requeue_task(&ticket);
    assert_eq!(app.settings.pending.len(), count);
    let mut requeued = ticket.clone();
    requeued.revision.0 += 1;
    requeued.execution_command = Some(CommandId::new());
    app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(requeued))));
    app.receive();
    assert_eq!(app.notices.last().unwrap().0, crate::tr!("Intent erneut eingereiht."));
    assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].execution_command, requeued.execution_command);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn retry_failures_are_toasts_and_active_or_offline_intents_are_not_requeued() {
    let mut app = fixture();
    let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
    assert!(!retryable_task(app.snapshot.as_ref().unwrap(), &ticket));
    app.requeue_task(&ticket);
    assert!(app.settings.pending.is_empty());
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Failed;
    ticket.status = TicketState::RecoveryQueued;
    app.online = false;
    app.requeue_task(&ticket);
    assert!(app.settings.pending.is_empty());
    app.online = true;
    app.requeue_task(&ticket);
    let request = app.settings.pending.last().unwrap().clone();
    app.backend.emit_for_test(crate::backend::Event::Request(request.id, Err(crate::backend::Failure {
        message: "HTTP diagnostic".into(), uncertain: false,
    })));
    app.receive();
    assert_eq!(app.notices.last().unwrap().0, crate::tr!("Intent konnte nicht erneut eingereiht werden. Details stehen im Log."));
    assert!(app.action_errors.iter().any(|(_, text)| text.contains("HTTP diagnostic")));
}

#[test]
fn fresh_retry_receipt_replaces_the_failed_preview_with_the_queue() {
    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands[0].state = CommandState::Failed;
    snapshot.tickets[0].status = TicketState::RecoveryQueued;
    let mut ticket = snapshot.tickets[0].clone();
    app.view_intent(ticket.id);
    app.requeue_task(&ticket);
    let request = app.settings.pending.last().unwrap().id;
    ticket.revision.0 += 1;
    ticket.status = TicketState::Backlog;
    ticket.execution_command = None;
    ticket.requested_session = None;
    ticket.routing_note = "Wartet auf Orchestrator".into();
    app.backend.emit_for_test(crate::backend::Event::Request(request,
        Ok(serde_json::to_value(ticket).unwrap())));
    app.receive();
    assert!(app.settings.pending.is_empty());
    assert!(app.dialog.is_none());
    assert!(app.tabs[app.active_tab - 1].awaiting_session);
}

#[test]
fn opencode_session_view_shows_automatic_answers_without_native_messages() {
    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.questions.truncate(1);
    snapshot.questions[0].state = QuestionState::Answered;
    snapshot.questions[0].answer = Some(json!({"color":"blue"}));
    snapshot.questions[0].orchestration_note = "answer queued: automatic response".into();
    app.open_session(app.settings.project.unwrap(), root);
    assert!(app.tabs[0].archives.is_empty());
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let mut text = vec![];
    for _ in 0..3 {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        text.clear();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    }
    assert!(text.iter().any(|line| line == crate::tr!("Beantwortet")), "{text:?}");
    assert!(text.iter().any(|line| line == "Blau"), "{text:?}");
    assert!(text.iter().any(|line| line == &crate::tr!("Antwort (durch {agent})",agent="Orchestrator")), "{text:?}");
    assert!(text.iter().any(|line| line == &crate::tr!("Begründung: {reason}",reason="automatic response")), "{text:?}");
    assert!(!text.iter().any(|line| line == crate::tr!("Starte mit prompten ...")));
}

#[test]
fn automatic_question_details_distinguish_agent_faq_and_manual_answers() {
    let app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    question.answer = Some(json!({"color":"blue"}));
    let reason = format!("Explicit selection: {}", "ü → ".repeat(120));
    question.orchestration_note = format!("answer queued: {reason}");
    assert_eq!(crate::model::automatic_answer_details(&question), Some(("Orchestrator", reason.trim())));
    question.orchestration_note = "answer queued: approved project FAQ source revision 2".into();
    assert_eq!(crate::model::automatic_answer_details(&question),
        Some(("Factory", "approved project FAQ source revision 2")));
    for note in ["", "automation pending", "human: requires a decision", "answer queued: "] {
        question.orchestration_note = note.into();
        assert!(crate::model::automatic_answer_details(&question).is_none());
    }
    question.orchestration_note = "answer queued: explicit selection".into();
    question.answer = None;
    assert!(crate::model::automatic_answer_details(&question).is_none());
}

#[test]
fn opencode_prompt_only_question_leaves_a_blank_line_before_the_editor() {
    const QUESTION_TEXT: &str = "What should happen next?";
    fn measure(shape: &egui::Shape, question_bottom: &mut Option<f32>, prompt_top: &mut Option<f32>) {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text == QUESTION_TEXT => {
                *question_bottom = Some(text.pos.y + text.galley.size().y);
            }
            egui::Shape::Rect(rect) if rect.fill == crate::app::BLUE && (rect.rect.width() - 6.0).abs() < 0.1 => {
                *prompt_top = Some(rect.rect.top());
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    measure(shape, question_bottom, prompt_top);
                }
            }
            _ => {}
        }
    }

    let mut app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    question.external.payload = json!({"fields":[{
        "key":"response", "type":"string", "required":true, "description":QUESTION_TEXT
    }]});
    let ctx = app.backend.context().clone();
    let mut line_height = 0.0;
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            line_height = crate::conversation::line_height(ui);
            crate::conversation::question(ui, &question, Some(&mut app));
        });
    });
    let (mut question_bottom, mut prompt_top) = (None, None);
    for shape in &output.shapes {
        measure(&shape.shape, &mut question_bottom, &mut prompt_top);
    }
    let gap = prompt_top.unwrap() - question_bottom.unwrap();
    assert!((gap - line_height).abs() < 1.0, "Expected one blank line ({line_height} pt), got {gap} pt");
}

#[test]
fn opencode_question_layout_separates_headings_options_and_followup_questions() {
    fn text_rects(shape: &egui::Shape, text: &str, rects: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Text(shape) if shape.galley.job.text == text => {
                rects.push(egui::Rect::from_min_size(shape.pos, shape.galley.size()));
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    text_rects(shape, text, rects);
                }
            }
            _ => {}
        }
    }

    let mut app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    let detail = "Fetch the published project state in the background even if there is no queued task yet.";
    question.external.payload = json!({"fields":[{
        "key":"sync", "title":"Sync timing", "type":"string", "description":"When should the runner sync?",
        "options":[{"value":"now", "label":"Sync now", "description":detail},
                   {"value":"later", "label":"Sync later"}]
    }]});
    let mut followup = question.clone();
    followup.external.payload = json!({"fields":[{"key":"note", "title":"Follow-up details", "type":"string"}]});
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(420.0, 480.0), egui::vec2(900.0, 760.0)] {
        let mut followup_start = 0.0;
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::conversation::transcript_style(ui);
                ui.push_id("first question", |ui| crate::conversation::question(ui, &question, Some(&mut app)));
                followup_start = ui.next_widget_position().y;
                ui.push_id("next question", |ui| crate::conversation::question(ui, &followup, Some(&mut app)));
            });
        });
        let rects = |text| {
            let mut rects = vec![];
            for shape in &output.shapes {
                text_rects(&shape.shape, text, &mut rects);
            }
            rects
        };
        let rect = |text| rects(text)[0];
        let title = rect("Sync timing");
        let description = rect("When should the runner sync?");
        let first = rect("Sync now");
        let detail = rect(detail);
        let second = rect("Sync later");
        let captions = rects(crate::tr!("Frage"));
        let [first_caption, second_caption] = captions.as_slice() else {
            panic!("Expected two question captions at {size:?}, first found at {captions:?}, follow-up starts at {followup_start}");
        };
        assert!(title.top() - first_caption.bottom() >= 19.0);
        assert!(description.top() - title.bottom() >= 9.0);
        assert!(first.top() - description.bottom() >= 13.0);
        assert!(detail.top() - first.bottom() >= 3.0);
        assert!((detail.left() - first.left()).abs() < 1.0);
        assert!(second.top() - detail.bottom() >= 13.0);
        assert!(second_caption.top() - followup_start >= 9.0);
    }
}

#[test]
fn opencode_bounds_extra_layout_passes_while_the_transcript_end_moves() {
    let ctx = egui::Context::default();
    let draw = |height: Option<f32>| {
        let mut offset_delta = 0.0;
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 160.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let scroll = egui::ScrollArea::vertical().auto_shrink([false, false])
                    .stick_to_bottom(true).show_viewport(ui, |ui, viewport| {
                        // Model an unstable estimate: at either offset the next
                        // virtual layout measures a different transcript height.
                        ui.set_min_height(height.unwrap_or(if viewport.top() > 230.0 { 300.0 } else { 500.0 }));
                        viewport.top()
                    });
                offset_delta = (scroll.inner - scroll.state.offset.y).abs();
                crate::conversation::settle_transcript_end(ctx, &scroll, true, true);
            });
        });
        (output.platform_output, offset_delta)
    };

    assert_eq!(draw(None).0.num_completed_passes, 2);
    for _ in 0..8 {
        let (output, offset_delta) = draw(None);
        assert!(offset_delta > 0.5, "The layout must still be unstable");
        assert_eq!(output.num_completed_passes, 1);
        assert!(output.request_discard_reasons.is_empty());
    }
    draw(Some(500.0));
    draw(Some(500.0));
    // After a stable frame, legitimate growth can be corrected immediately again.
    let (output, offset_delta) = draw(Some(600.0));
    assert_eq!(output.num_completed_passes, 2);
    assert!(offset_delta <= 0.5);
}

#[test]
fn opencode_keeps_an_open_question_pinned_during_archive_updates() {
    for (size, from_intent) in [(egui::vec2(820.0, 560.0), true), (egui::vec2(1100.0, 800.0), false)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let root = snapshot.commands[0].session_root();
        let ticket = snapshot.tickets[0].id;
        snapshot.tickets[0].execution_command = Some(root);
        snapshot.questions.truncate(1);
        snapshot.questions[0].external.payload = json!({"fields":[{
            "key":"response", "title":"Pick an answer", "type":"string",
            "options":[{"value":"first", "label":"First answer"}, {"value":"second", "label":"Second answer"}]
        }]});
        if from_intent { app.view_intent(ticket); } else { app.open_session(app.settings.project.unwrap(), root); }
        let message = |sequence, revision, text: String| Arc::new(ArchivedMessage {
            sequence, sample_revision: revision, captured_unix_ms: sequence,
            message: json!({"id":format!("message-{sequence}"),"type":"assistant","text":text}),
        });
        app.tabs[0].archives.insert(root, (1..=40).map(|n| message(n, 1, format!("Antwort {n}"))).collect());
        complete_session_archive_reads(&mut app);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let pane = || ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let answer_gap = |output: &egui::FullOutput| {
            let (_, viewport) = pane();
            let answer = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option", "Second answer")))).unwrap();
            let mut text = vec![];
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            assert!(viewport.contains_rect(answer) && text.iter().any(|label| label == "Second answer"),
                "Question option {answer:?} must be visible in {viewport:?}");
            viewport.bottom() - answer.bottom()
        };
        for _ in 0..4 { let _ = draw(&mut app, vec![]); }
        let gap = answer_gap(&draw(&mut app, vec![]));
        for revision in 2..6 {
            *app.tabs[0].archives.get_mut(&root).unwrap().last_mut().unwrap() =
                message(40, revision, "Zusätzliche Zeile\n\n".repeat(revision as usize));
            let current = answer_gap(&draw(&mut app, vec![]));
            assert!((current - gap).abs() <= 1.0, "The question jumped: {gap} -> {current} at {size:?}");
        }

        let (id, viewport) = pane();
        let _ = draw(&mut app, vec![egui::Event::PointerMoved(viewport.center()), egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 250.0), modifiers: egui::Modifiers::NONE,
        }]);
        // Let egui's wheel smoothing finish before comparing the reading offset.
        for _ in 0..40 { let _ = draw(&mut app, vec![]); }
        assert!(!app.tabs[0].follow, "Scrolling back must stop following the question");
        let reading_offset = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
        *app.tabs[0].archives.get_mut(&root).unwrap().last_mut().unwrap() = message(40, 6, "Neue Zeile\n\n".repeat(8));
        let _ = draw(&mut app, vec![]);
        assert_eq!(egui::scroll_area::State::load(&ctx, id).unwrap().offset.y, reading_offset);
    }
}

#[test]
fn opencode_question_controls_follow_the_whole_virtual_history() {
    for from_intent in [false, true] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let root = snapshot.commands[0].session_root();
        let ticket = snapshot.tickets[0].id;
        snapshot.tickets[0].execution_command = Some(root);
        snapshot.questions.truncate(1);
        snapshot.questions[0].external.payload = json!({"title":"Android-SDK","fields":[{
            "key":"response","title":"Android-SDK","description":"Wo liegt das Android SDK auf diesem Runner?",
            "type":"string","required":true,"custom":true,"options":[
                {"value":"install","label":"SDK im Worktree bereitstellen","description":"SDK unter .test-toolchain einrichten; erforderliche Lizenzannahmen vorher konkret abfragen."},
                {"value":"skip","label":"Kein SDK installieren","description":"Android-Prüfung bleibt mit SDK location not found blockiert."}
            ]
        }]});
        if from_intent { app.view_intent(ticket); }
        else { app.open_session(app.settings.project.unwrap(), root); }
        app.tabs[0].archives.insert(root, (1..=100).map(|sequence| Arc::new(ArchivedMessage {
            sequence, sample_revision:1, captured_unix_ms:sequence,
            message:json!({"id":format!("history-{sequence}"),"type":"assistant",
                "text":"Historie\n".repeat(if sequence > 95 { 1 } else { 10 })}),
        })).collect());
        complete_session_archive_reads(&mut app);
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.0,650.0))),
            events,..Default::default()
        }, |ctx| app.draw_shell(ctx));
        for _ in 0..5 { render(&mut app,vec![]); }
        let own = crate::tr!("Eigene Antwort");
        let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option",own)))).unwrap();
        let (_, viewport) = ctx.data(|d| d.get_temp::<(egui::Id,egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        assert!(viewport.contains_rect(rect), "Custom answer must be reachable: {rect:?} in {viewport:?}");
        render(&mut app,click_events(rect.left_center()+egui::vec2(6.0,0.0)));
        render(&mut app,vec![]);
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-radio-editor-enabled",root)))),Some(true));
        app.tabs[0].follow = false;
        let (scroll, _) = ctx.data(|d| d.get_temp::<(egui::Id,egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let mut state = egui::scroll_area::State::load(&ctx,scroll).unwrap();
        state.offset.y = 0.0;
        state.store(&ctx,scroll);
        render(&mut app,vec![]);
        let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option",own)))).unwrap();
        let history = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-history-layout",root)))).unwrap();
        assert!(history.bottom() > viewport.bottom() && rect.top() >= history.bottom(),
            "The question belongs after the entire reserved history: {rect:?} after {history:?}");
        app.tabs[0].follow = true;
        app.tabs[0].scroll_to_end = true;
        for _ in 0..5 { render(&mut app,vec![]); }
        let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option",own)))).unwrap();
        assert!(viewport.contains_rect(rect), "Returning to the end must reveal the question");
        let editor = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-radio-editor",root)))).unwrap();
        render(&mut app,click_events(editor.center()));
        render(&mut app,vec![egui::Event::Text("C:\\SDK".into())]);
        render(&mut app,enter_events(egui::Modifiers::NONE));
        let [pending] = app.settings.pending.as_slice() else { panic!("Expected one custom answer"); };
        assert_eq!(pending.body["answer"],json!({"response":"C:\\SDK"}));
    }
}

#[test]
fn opencode_radio_question_previews_choices_and_keeps_a_separate_custom_draft() {
    for (size, submit_custom) in [(egui::vec2(620.0, 570.0), true), (egui::vec2(1100.0, 800.0), false)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let root = snapshot.commands[0].session_root();
        snapshot.manual_sessions.push(root);
        snapshot.questions.truncate(1);
        let profile = &mut snapshot.commands[0].agent_spec.as_mut().unwrap().profile;
        profile.model_id = "test-model".into();
        profile.provider_id = "test-provider".into();
        let question = &mut snapshot.questions[0];
        question.external.payload = json!({"fields":[{
            "key":"response", "title":"Pick an answer", "type":"string", "required":true, "custom":true,
            "options":[{"value":"first", "label":"First answer"}, {"value":"second", "label":"Second answer"}]
        }]});
        let mut question = question.clone();
        let project = app.settings.project.unwrap();
        let mut composer = crate::dialogs::TaskDialog::session(&app, project, root);
        composer.draft.prompt = "Unsent session prompt".into();
        app.session_prompts.insert(root, composer);
        app.navigate(Target::Questions(project, question.session_id.clone()));
        complete_session_archive_reads(&mut app);
        let ctx = app.backend.context().clone();
        let submit_rect = egui::Id::new(("test-session-prompt-submit", root));
        let editor_rect = egui::Id::new(("test-session-radio-editor", root));
        let panel_id = egui::Id::new(("test-session-prompt-panel", root));
        let inline_submit = egui::Id::new(("test-inline-question-submit", question.id));
        let render = |app: &mut App, events| {
            ctx.data_mut(|d| d.remove::<egui::Rect>(editor_rect));
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            let mut text = vec![];
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
        let choose = |app: &mut App, label| {
            let point = rect(egui::Id::new(("test-question-option", label))).left_center() + egui::vec2(6.0, 0.0);
            render(app, click_events(point));
            render(app, vec![])
        };
        let enabled = || ctx.data(|d| (
            d.get_temp::<bool>(egui::Id::new(("test-session-radio-editor-enabled", root))).unwrap(),
            d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root))).unwrap(),
        ));
        for _ in 0..3 { render(&mut app, vec![]); }
        let text = render(&mut app, vec![]);
        assert_eq!(enabled(), (false, false));
        assert_eq!(text.iter().filter(|line| *line == "First answer").count(), 1, "At {size:?}: {text:?}");
        assert!(!text.iter().any(|line| line == "Unsent session prompt"));
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(inline_submit)).is_none());
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-question-text-editor"))).is_none());
        let panel = rect(panel_id);
        assert!(panel.contains_rect(rect(editor_rect)) && panel.contains_rect(rect(submit_rect)));
        let (dots, active) = opencode_indicator(&ctx);
        assert!(!active);
        assert!(rect(editor_rect).bottom() <= rect(submit_rect).top());
        assert!((panel.left() + f32::from(crate::conversation::SURFACE_INSET.left) - dots.left()).abs() <= 1.0);
        assert!(dots.y_range().intersects(rect(submit_rect).y_range()));
        let details = format!("test-model / {} / test-provider · Test-Runner", crate::tr!("Modellstandard"));
        assert!(text.contains(&details), "At {size:?}: {text:?}");
        assert!(rect(egui::Id::new(("test-question-option", "Second answer"))).bottom() < panel.top());
        assert!(app.clipboard_image_target().is_none());
        render(&mut app, click_events(rect(submit_rect).center()));
        assert!(app.settings.pending.is_empty());
        assert!(app.settings.question_drafts.is_empty());

        let text = choose(&mut app, "First answer");
        assert_eq!(enabled(), (false, true));
        assert_eq!(text.iter().filter(|line| *line == "First answer").count(), 2);
        assert!(app.settings.pending.is_empty(), "Selection must not submit an answer");
        render(&mut app, click_events(rect(editor_rect).center()));
        render(&mut app, vec![egui::Event::Text("Ignored input".into())]);
        assert_eq!(app.settings.question_drafts[0].values["response"], "first");

        let own = crate::tr!("Eigene Antwort");
        choose(&mut app, own);
        assert_eq!(enabled(), (true, false));
        assert_eq!(app.settings.question_drafts[0].values["response"], "");
        render(&mut app, click_events(rect(editor_rect).center()));
        // A custom answer equal to an option value must still be editable after switching back.
        render(&mut app, vec![egui::Event::Text("first".into())]);
        let text = choose(&mut app, "Second answer");
        assert_eq!(enabled(), (false, true));
        assert_eq!(text.iter().filter(|line| *line == "Second answer").count(), 2);

        let text = choose(&mut app, own);
        assert_eq!(enabled(), (true, true));
        assert!(text.iter().any(|line| line == "first"));
        if submit_custom {
            render(&mut app, click_events(rect(editor_rect).center()));
            render(&mut app, enter_events(egui::Modifiers::NONE));
        } else {
            choose(&mut app, "Second answer");
            render(&mut app, click_events(rect(submit_rect).center()));
        }
        let [pending] = app.settings.pending.as_slice() else { panic!("Expected one answer request"); };
        assert_eq!(opencode_indicator(&ctx), (dots, true), "Animate in the frame that sends the answer");
        assert_eq!(pending.path, format!("/v1/questions/{}/answer", question.id));
        assert_eq!(pending.body["answer"], json!({"response": if submit_custom { "first" } else { "second" }}));
        let pending = pending.clone();
        render(&mut app, vec![]);
        assert_eq!(enabled(), (false, false));
        render(&mut app, click_events(rect(submit_rect).center()));
        assert_eq!(app.settings.pending.len(), 1);

        question.state = QuestionState::Answered;
        question.update_seq.0 += 1;
        question.answer = Some(pending.body["answer"].clone());
        question.answer_request = serde_json::from_value(pending.body["request_id"].clone()).ok();
        app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Ok(json!(question))));
        app.receive();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
        let text = render(&mut app, vec![]);
        assert!(!opencode_indicator(&ctx).1);
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(editor_rect)).is_none());
        assert!(text.iter().any(|line| line == "Unsent session prompt"));
        assert_eq!(app.session_prompts[&root].draft.prompt, "Unsent session prompt");
    }
}

#[test]
fn opencode_custom_answer_enter_submits_and_shift_enter_inserts_a_line() {
    fn answer_enter(modifiers: egui::Modifiers) -> Vec<egui::Event> {
        [true, false].into_iter().map(|pressed| egui::Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers,
        }).collect()
    }
    let mut app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    question.external.payload = json!({"fields":[{"key":"response","type":"string","required":true}]});
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::conversation::question(ui, &question, Some(app));
            });
        })
    };
    app.online = false;
    let _ = render(&mut app, vec![]);
    let input = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-question-text-editor"))).unwrap();
    let _ = render(&mut app, click_events(input.center()));
    let _ = render(&mut app, [vec![egui::Event::Text("Erste Zeile".into())], answer_enter(egui::Modifiers::SHIFT)].concat());
    let _ = render(&mut app, [vec![egui::Event::Text("Zweite Zeile".into())], answer_enter(egui::Modifiers::NONE)].concat());
    assert!(app.settings.pending.is_empty(), "Enter cannot send while offline");
    assert_eq!(app.settings.question_drafts[0].values["response"], "Erste Zeile\nZweite Zeile");

    app.online = true;
    let _ = render(&mut app, vec![egui::Event::Ime(egui::ImeEvent::Enabled)]);
    let _ = render(&mut app, answer_enter(egui::Modifiers::NONE));
    let mut events = answer_enter(egui::Modifiers::NONE);
    events.push(egui::Event::Ime(egui::ImeEvent::Disabled));
    let _ = render(&mut app, events);
    assert!(app.settings.pending.is_empty(), "Enter during IME composition must not send");
    let _ = render(&mut app, answer_enter(egui::Modifiers::NONE));
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].body["answer"]["response"], "Erste Zeile\nZweite Zeile");
}

#[test]
fn opencode_session_answers_multiple_tabs_together_and_keeps_the_prompt_blocked_until_confirmation() {
    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(factory_protocol::QUESTION_ANSWER_IMAGES_CAPABILITY.into());
    let root = snapshot.commands[0].session_root();
    snapshot.manual_sessions.push(root);
    snapshot.commands[0].agent_spec.as_mut().unwrap().read_only = false;
    snapshot.questions.truncate(1);
    let mut question = snapshot.questions[0].clone();
    question.external.payload = json!({"title":"Questions","fields":[
        {"key":"color","title":"Pick a color","type":"string","required":true,
            "options":[{"value":"blue","label":"Blue option"}]},
        {"key":"size","title":"Pick a size","type":"multiselect","required":true,"custom":true,
            "options":[{"value":"small","label":"Small option"}]},
        {"key":"note","title":"Add a note","type":"string","required":true}
    ]});
    snapshot.questions[0] = question.clone();
    let project = app.settings.project.unwrap();
    let mut composer = crate::dialogs::TaskDialog::session(&app, project, root);
    composer.draft.prompt = "Nicht gesendeter Prompt".into();
    app.session_prompts.insert(root, composer);
    app.navigate(Target::Questions(project, question.session_id.clone()));
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let submit_id = egui::Id::new(("test-session-prompt-submit", root));
    let inline_id = egui::Id::new(("test-inline-question-submit", question.id));
    let editor_id = egui::Id::new(("test-session-radio-editor", root));
    let enabled_id = egui::Id::new(("test-session-prompt-enabled", root));
    let prompt_id = egui::Id::new(("test-session-prompt-panel", root));
    let frame = |app: &mut App, events| {
        ctx.data_mut(|d| {
            d.remove::<egui::Rect>(submit_id);
            d.remove::<egui::Rect>(prompt_id);
        });
        ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx))
    };
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    for _ in 0..3 { let _ = frame(&mut app, vec![]); }
    assert!(app.dialog.is_none());
    assert!(!opencode_indicator(&ctx).1);
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(prompt_id)).is_some());
    assert!(rect(prompt_id).contains_rect(rect(submit_id)));
    assert!(rect(prompt_id).contains_rect(rect(editor_id)));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(inline_id)).is_none());
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-question-text-editor"))).is_none());
    assert!(app.clipboard_image_target().is_none());
    assert!(app.settings.question_drafts.is_empty(), "Reading must not create an empty draft");
    assert!(app.native_attachment_target().is_none(), "Predefined answers cannot receive pasted images");
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    let output = frame(&mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line.contains(crate::tr!("Antwort fehlt"))));
    assert!(text.iter().any(|line| line == egui_phosphor::regular::PAPERCLIP));
    assert!(app.settings.pending.is_empty(), "Opening the summary must not send");
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(false));

    let tab = |index: usize| rect(egui::Id::new(("test-inline-question-tab", question.id, index)));
    let _ = frame(&mut app, click_events(tab(0).center()));
    let option = rect(egui::Id::new(("test-question-option", "Blue option")));
    let _ = frame(&mut app, click_events(option.left_center() + egui::vec2(6.0, 0.0)));
    assert_eq!(app.settings.question_drafts[0].values["color"], "blue");
    let image = PromptImage::from_bytes("answer.png".into(), b"\x89PNG\r\n\x1a\n").unwrap();
    let _ = frame(&mut app, click_events(tab(1).center()));
    assert!(app.settings.pending.is_empty(), "Tab changes must not send a partial reply");
    let option = rect(egui::Id::new(("test-question-option", "Small option")));
    let _ = frame(&mut app, click_events(option.left_center() + egui::vec2(6.0, 0.0)));
    let own = rect(egui::Id::new(("test-question-option", crate::tr!("Eigene Antwort"))));
    let _ = frame(&mut app, click_events(own.left_center() + egui::vec2(6.0, 0.0)));
    let _ = frame(&mut app, vec![]);
    let target = app.native_attachment_target().expect("Custom answers accept clipboard images");
    assert_eq!(target, crate::backend::AttachmentTarget::Question(question.id));
    app.backend.emit_for_test(target.event(app.server.clone(),
        Ok(crate::backend::InputAttachment::Image(image.clone()))));
    app.receive();
    assert_eq!(app.settings.question_drafts[0].images, vec![image.clone()]);
    app.online = false;
    assert!(app.native_attachment_target().is_none());
    app.online = true;
    let _ = frame(&mut app, click_events(rect(editor_id).center()));
    let _ = frame(&mut app, vec![egui::Event::Text("Medium".into())]);
    let _ = frame(&mut app, click_events(tab(2).center()));
    let _ = frame(&mut app, vec![]);
    let _ = frame(&mut app, click_events(rect(editor_id).center()));
    let _ = frame(&mut app, vec![egui::Event::Text("Third answer".into())]);
    let _ = frame(&mut app, click_events(tab(0).center()));
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    let output = frame(&mut app, vec![]);
    assert!(app.native_attachment_target().is_none(), "The summary must not accept clipboard images");
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line.contains("Add a note: Third answer")), "{text:?}");
    assert!(app.settings.pending.is_empty());
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    assert!(app.dialog.is_none(), "Submitting must not open a separate dialog");
    assert!(opencode_indicator(&ctx).1, "The shared action starts the animation in the same frame");
    let [pending] = app.settings.pending.as_slice() else { panic!("Expected one answer request"); };
    let pending = pending.clone();
    assert_eq!(pending.path, format!("/v1/questions/{}/answer", question.id));
    assert_eq!(pending.body["answer"], json!({"color":"blue","size":["small","Medium"],"note":"Third answer"}));
    assert_eq!(pending.body["images"], json!([image.clone()]));
    assert!(app.native_attachment_target().is_none(), "Never append images to a submitted answer");
    assert!(app.session_prompts[&root].draft.images.is_empty());
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    assert_eq!(app.settings.pending.len(), 1, "Do not submit twice while awaiting confirmation");

    app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Err(crate::backend::Failure {
        message: "HTTP technical diagnostic".into(), uncertain: false,
    })));
    app.receive();
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.settings.question_drafts[0].values["color"], "blue");
    let _ = frame(&mut app, vec![]);
    assert!(!opencode_indicator(&ctx).1, "A rejected request returns to waiting for the user");
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    let [pending] = app.settings.pending.as_slice() else { panic!("Expected one retried answer"); };
    assert_eq!(pending.body["answer"], json!({"color":"blue","size":["small","Medium"],"note":"Third answer"}));
    assert_eq!(pending.body["images"], json!([image]));

    question.state = QuestionState::AnswerQueued;
    question.update_seq.0 += 1;
    question.answer_request = serde_json::from_value(pending.body["request_id"].clone()).ok();
    question.answer = Some(pending.body["answer"].clone());
    app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Ok(json!(question))));
    app.receive();
    let output = frame(&mut app, vec![]);
    assert!(opencode_indicator(&ctx).1, "A queued answer stays working even while the runner still reports WaitingInput");
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line == "Blue option"));
    assert!(text.iter().any(|line| line == question_status(QuestionState::AnswerQueued)));
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(false));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(prompt_id)).is_some());
    assert!(visible_question(&app.snapshot.as_ref().unwrap().questions[0]));
    assert_eq!(app.settings.question_drafts.len(), 1);

    let mut snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    snapshot.questions[0].state = QuestionState::Answered;
    snapshot.questions[0].update_seq.0 += 1;
    snapshot.commands[0].state = CommandState::Succeeded;
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
    app.receive();
    let _ = frame(&mut app, vec![]);
    assert!(!opencode_indicator(&ctx).1);
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(prompt_id)).is_some());
    assert_eq!(app.session_prompts[&root].draft.prompt, "Nicht gesendeter Prompt");
    assert!(!visible_question(&app.snapshot.as_ref().unwrap().questions[0]));
    assert!(app.settings.question_drafts.is_empty());
}

#[test]
fn opencode_transcript_always_contains_human_and_automatic_question_answers_without_archives() {
    let mut app = fixture();
    app.online = false;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.questions.truncate(2);
    for (index, q) in snapshot.questions.iter_mut().enumerate() {
        q.state = QuestionState::Answered;
        q.answer = Some(json!({"color": if index == 0 { "blue" } else { "green" }}));
        q.orchestration_note = if index == 0 { String::new() } else { "answer queued: model selected green".into() };
    }
    let rows = crate::conversation::transcript_rows(vec![], Some(snapshot), root, None);
    assert_eq!(rows.len(), 2, "Snapshot questions must not depend on native archive output");
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for row in &rows {
                let crate::conversation::TranscriptRow::Question(q) = row else { panic!("Expected a question"); };
                crate::conversation::question(ui, q, None);
            }
        });
    });
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert_eq!(text.iter().filter(|line| line.as_str() == crate::tr!("Frage")).count(), 2);
    assert_eq!(text.iter().filter(|line| line.as_str() == crate::tr!("Beantwortet")).count(), 2);
    assert!(text.iter().any(|line| line == "Blau"), "{text:?}");
    assert!(text.iter().any(|line| line == "green"), "{text:?}");
    assert!(!text.iter().any(|line| line.contains("answer queued:") || line.contains("external_id")));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn opencode_keeps_answered_forms_before_the_response_even_when_tool_and_form_ids_differ() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = &snapshot.commands[0];
    let root = command.session_root();
    snapshot.questions.truncate(1);
    let question = &mut snapshot.questions[0];
    question.command_id = command.id;
    question.session_id = command.session_id();
    question.state = QuestionState::Answered;
    question.external.kind = QuestionKind::Form;
    question.external.external_id = "form_start".into();
    question.external.payload = json!({"title":"Questions","fields":[{"title":"Startordner"}]});
    let entry = |sequence, message| (command.id, Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence, message,
    }));
    let rows = crate::conversation::transcript_rows(vec![
        entry(1, json!({"id":"msg_question","type":"assistant","content":[
            {"id":"call_other_id","type":"tool","name":"question","state":{"input":{"questions":[{"header":"Startordner"}]}}}
        ]})),
        entry(2, json!({"id":"msg_reply","type":"assistant","text":"Jetzt geht es weiter."})),
    ], Some(snapshot), root, None);
    use crate::conversation::TranscriptRow;
    assert!(matches!(rows.as_slice(), [TranscriptRow::Message(_, _), TranscriptRow::Question(_), TranscriptRow::Message(_, _)]));
}
