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
        git_succeeded: false,
        git_summary: "No staged changes".into(),
    });
    let ticket = snapshot.tickets[0].clone();
    let mut dialog = Dialog::task_read_only(app.server.clone(), ticket.project_id, &ticket, true);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, dialog: &mut Dialog, events| {
        ctx.run(frame_input(egui::vec2(1200.0, 900.0), events), |ctx| {
            assert!(!dialog.show(ctx, app));
        })
    };
    for _ in 0..3 {
        let _ = render(&mut app, &mut dialog, vec![]);
    }
    let button: egui::Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("test-task-retry", ticket.id))))
        .unwrap();
    let _ = render(&mut app, &mut dialog, click_events(button.center()));
    let request = app.settings.pending.last().unwrap().clone();
    assert_eq!(request.path, format!("/v1/tasks/{}/retry", ticket.id));
    assert_eq!(request.body["expected_revision"], json!(ticket.revision));
    assert_eq!(
        request.body["previous_command"],
        json!(ticket.execution_command)
    );
    let count = app.settings.pending.len();
    app.requeue_task(&ticket);
    assert_eq!(app.settings.pending.len(), count);
    let mut requeued = ticket.clone();
    requeued.revision.0 += 1;
    requeued.execution_command = Some(CommandId::new());
    app.backend.emit_for_test(crate::backend::Event::Request(
        request.id,
        Ok(json!(requeued)),
    ));
    app.receive();
    assert_eq!(
        app.notices.last().unwrap().0,
        crate::tr!("Intent erneut eingereiht.")
    );
    assert_eq!(
        app.snapshot.as_ref().unwrap().tickets[0].execution_command,
        requeued.execution_command
    );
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
    app.backend.emit_for_test(crate::backend::Event::Request(
        request.id,
        Err(crate::backend::Failure {
            message: "HTTP diagnostic".into(),
            uncertain: false,
        }),
    ));
    app.receive();
    assert_eq!(
        app.notices.last().unwrap().0,
        crate::tr!("Intent konnte nicht erneut eingereiht werden. Details stehen im Log.")
    );
    assert!(app
        .action_errors
        .iter()
        .any(|(_, text)| text.contains("HTTP diagnostic")));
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
    app.backend.emit_for_test(crate::backend::Event::Request(
        request,
        Ok(serde_json::to_value(ticket).unwrap()),
    ));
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
    let mut text = vec![];
    for _ in 0..3 {
        let output = shell_frame(&mut app, egui::vec2(1100.0, 800.0), vec![]);
        text = frame_text(&output);
    }
    assert!(
        text.iter().any(|line| line == crate::tr!("Beantwortet")),
        "{text:?}"
    );
    assert!(text.iter().any(|line| line == "Blau"), "{text:?}");
    assert!(
        text.iter()
            .any(|line| line == &crate::tr!("Antwort (durch {agent})", agent = "Orchestrator")),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|line| line == &crate::tr!("Begründung: {reason}", reason = "automatic response")),
        "{text:?}"
    );
    assert!(!text
        .iter()
        .any(|line| line == crate::tr!("Starte mit prompten ...")));
}

#[test]
fn automatic_question_details_distinguish_agent_faq_and_manual_answers() {
    let app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    question.answer = Some(json!({"color":"blue"}));
    let reason = format!("Explicit selection: {}", "ü → ".repeat(120));
    question.orchestration_note = format!("answer queued: {reason}");
    assert_eq!(
        crate::model::automatic_answer_details(&question),
        Some(("Orchestrator", reason.trim()))
    );
    question.orchestration_note = "answer queued: approved project FAQ source revision 2".into();
    assert_eq!(
        crate::model::automatic_answer_details(&question),
        Some(("Factory", "approved project FAQ source revision 2"))
    );
    for note in [
        "",
        "automation pending",
        "human: requires a decision",
        "answer queued: ",
    ] {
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
    fn measure(
        shape: &egui::Shape,
        question_bottom: &mut Option<f32>,
        prompt_top: &mut Option<f32>,
    ) {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text == QUESTION_TEXT => {
                *question_bottom = Some(text.pos.y + text.galley.size().y);
            }
            egui::Shape::Rect(rect)
                if rect.fill == crate::app::BLUE && (rect.rect.width() - 6.0).abs() < 0.1 =>
            {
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
    assert!(
        (gap - line_height).abs() < 1.0,
        "Expected one blank line ({line_height} pt), got {gap} pt"
    );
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
    let detail =
        "Fetch the published project state in the background even if there is no queued task yet.";
    question.external.payload = json!({"fields":[{
        "key":"sync", "title":"Sync timing", "type":"string", "description":"When should the runner sync?",
        "options":[{"value":"now", "label":"Sync now", "description":detail},
                   {"value":"later", "label":"Sync later"}]
    }]});
    let mut followup = question.clone();
    followup.external.payload =
        json!({"fields":[{"key":"note", "title":"Follow-up details", "type":"string"}]});
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(420.0, 480.0), egui::vec2(900.0, 760.0)] {
        let mut followup_start = 0.0;
        let output = ctx.run(frame_input(size, vec![]), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::conversation::transcript_style(ui);
                ui.push_id("first question", |ui| {
                    crate::conversation::question(ui, &question, Some(&mut app))
                });
                followup_start = ui.next_widget_position().y;
                ui.push_id("next question", |ui| {
                    crate::conversation::question(ui, &followup, Some(&mut app))
                });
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
        let output = ctx.run(frame_input(egui::vec2(400.0, 160.0), vec![]), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let scroll = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show_viewport(ui, |ui, viewport| {
                        // Model an unstable estimate: at either offset the next
                        // virtual layout measures a different transcript height.
                        ui.set_min_height(height.unwrap_or(if viewport.top() > 230.0 {
                            300.0
                        } else {
                            500.0
                        }));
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
    for (size, from_intent) in [
        (egui::vec2(820.0, 560.0), true),
        (egui::vec2(1100.0, 800.0), false),
    ] {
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
        if from_intent {
            app.view_intent(ticket);
        } else {
            app.open_session(app.settings.project.unwrap(), root);
        }
        let message = |sequence, revision, text: String| {
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: revision,
                captured_unix_ms: sequence,
                message: json!({"id":format!("message-{sequence}"),"type":"assistant","text":text}),
            })
        };
        app.tabs[0].archives.insert(
            root,
            (1..=40)
                .map(|n| message(n, 1, format!("Antwort {n}")))
                .collect(),
        );
        complete_session_archive_reads(&mut app);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| shell_frame(app, size, events);
        let pane = || {
            ctx.data(|d| {
                d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))
            })
            .unwrap()
        };
        let answer_gap = |output: &egui::FullOutput| {
            let (_, viewport) = pane();
            let answer = ctx
                .data(|d| {
                    d.get_temp::<egui::Rect>(egui::Id::new((
                        "test-question-option",
                        "Second answer",
                    )))
                })
                .unwrap();
            let text = frame_text(&output);
            assert!(
                viewport.contains_rect(answer) && text.iter().any(|label| label == "Second answer"),
                "Question option {answer:?} must be visible in {viewport:?}"
            );
            viewport.bottom() - answer.bottom()
        };
        for _ in 0..4 {
            let _ = draw(&mut app, vec![]);
        }
        let gap = answer_gap(&draw(&mut app, vec![]));
        for revision in 2..6 {
            *app.tabs[0]
                .archives
                .get_mut(&root)
                .unwrap()
                .last_mut()
                .unwrap() = message(
                40,
                revision,
                "Zusätzliche Zeile\n\n".repeat(revision as usize),
            );
            let current = answer_gap(&draw(&mut app, vec![]));
            assert!(
                (current - gap).abs() <= 1.0,
                "The question jumped: {gap} -> {current} at {size:?}"
            );
        }

        let (id, viewport) = pane();
        let _ = draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(viewport.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 250.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        // Let egui's wheel smoothing finish before comparing the reading offset.
        for _ in 0..40 {
            let _ = draw(&mut app, vec![]);
        }
        assert!(
            !app.tabs[0].follow,
            "Scrolling back must stop following the question"
        );
        let reading_offset = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
        *app.tabs[0]
            .archives
            .get_mut(&root)
            .unwrap()
            .last_mut()
            .unwrap() = message(40, 6, "Neue Zeile\n\n".repeat(8));
        let _ = draw(&mut app, vec![]);
        assert_eq!(
            egui::scroll_area::State::load(&ctx, id).unwrap().offset.y,
            reading_offset
        );
    }
}
