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
        if from_intent {
            app.view_intent(ticket);
        } else {
            app.open_session(app.settings.project.unwrap(), root);
        }
        app.tabs[0].archives.insert(
            root,
            (1..=100)
                .map(|sequence| {
                    Arc::new(ArchivedMessage {
                        sequence,
                        sample_revision: 1,
                        captured_unix_ms: sequence,
                        message: json!({"id":format!("history-{sequence}"),"type":"assistant",
                "text":"Historie\n".repeat(if sequence > 95 { 1 } else { 10 })}),
                    })
                })
                .collect(),
        );
        complete_session_archive_reads(&mut app);
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| shell_frame(app, egui::vec2(1000.0, 650.0), events);
        for _ in 0..5 {
            render(&mut app, vec![]);
        }
        let own = crate::tr!("Eigene Antwort");
        let rect = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option", own))))
            .unwrap();
        let (_, viewport) = ctx
            .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")))
            .unwrap();
        assert!(
            viewport.contains_rect(rect),
            "Custom answer must be reachable: {rect:?} in {viewport:?}"
        );
        render(
            &mut app,
            click_events(rect.left_center() + egui::vec2(6.0, 0.0)),
        );
        render(&mut app, vec![]);
        assert_eq!(
            ctx.data(
                |d| d.get_temp::<bool>(egui::Id::new(("test-session-radio-editor-enabled", root)))
            ),
            Some(true)
        );
        app.tabs[0].follow = false;
        let (scroll, _) = ctx
            .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")))
            .unwrap();
        let mut state = egui::scroll_area::State::load(&ctx, scroll).unwrap();
        state.offset.y = 0.0;
        state.store(&ctx, scroll);
        render(&mut app, vec![]);
        let rect = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option", own))))
            .unwrap();
        let history = ctx
            .data(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new(("test-session-history-layout", root)))
            })
            .unwrap();
        assert!(
            history.bottom() > viewport.bottom() && rect.top() >= history.bottom(),
            "The question belongs after the entire reserved history: {rect:?} after {history:?}"
        );
        app.tabs[0].follow = true;
        app.tabs[0].scroll_to_end = true;
        for _ in 0..5 {
            render(&mut app, vec![]);
        }
        let rect = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option", own))))
            .unwrap();
        assert!(
            viewport.contains_rect(rect),
            "Returning to the end must reveal the question"
        );
        let editor = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-radio-editor", root))))
            .unwrap();
        render(&mut app, click_events(editor.center()));
        render(&mut app, vec![egui::Event::Text("C:\\SDK".into())]);
        render(&mut app, enter_events(egui::Modifiers::NONE));
        let [pending] = app.settings.pending.as_slice() else {
            panic!("Expected one custom answer");
        };
        assert_eq!(pending.body["answer"], json!({"response":"C:\\SDK"}));
    }
}

#[test]
fn opencode_radio_question_previews_choices_and_keeps_a_separate_custom_draft() {
    for (size, submit_custom) in [
        (egui::vec2(620.0, 570.0), true),
        (egui::vec2(1100.0, 800.0), false),
    ] {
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
            let output = shell_frame(app, size, events);
            frame_text(&output)
        };
        let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
        let choose = |app: &mut App, label| {
            let point = rect(egui::Id::new(("test-question-option", label))).left_center()
                + egui::vec2(6.0, 0.0);
            render(app, click_events(point));
            render(app, vec![])
        };
        let enabled = || {
            ctx.data(|d| {
                (
                    d.get_temp::<bool>(egui::Id::new(("test-session-radio-editor-enabled", root)))
                        .unwrap(),
                    d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))
                        .unwrap(),
                )
            })
        };
        for _ in 0..3 {
            render(&mut app, vec![]);
        }
        let text = render(&mut app, vec![]);
        assert_eq!(enabled(), (false, false));
        assert_eq!(
            text.iter().filter(|line| *line == "First answer").count(),
            1,
            "At {size:?}: {text:?}"
        );
        assert!(!text.iter().any(|line| line == "Unsent session prompt"));
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(inline_submit))
            .is_none());
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-question-text-editor")))
            .is_none());
        let panel = rect(panel_id);
        assert!(panel.contains_rect(rect(editor_rect)) && panel.contains_rect(rect(submit_rect)));
        let (dots, active) = opencode_indicator(&ctx);
        assert!(!active);
        assert!(rect(editor_rect).bottom() <= rect(submit_rect).top());
        assert!(
            (panel.left() + f32::from(crate::conversation::SURFACE_INSET.left) - dots.left()).abs()
                <= 1.0
        );
        assert!(dots.y_range().intersects(rect(submit_rect).y_range()));
        let details = format!(
            "test-model / {} / test-provider · Test-Runner",
            crate::tr!("Modellstandard")
        );
        assert!(text.contains(&details), "At {size:?}: {text:?}");
        assert!(
            rect(egui::Id::new(("test-question-option", "Second answer"))).bottom() < panel.top()
        );
        assert!(app.clipboard_image_target().is_none());
        render(&mut app, click_events(rect(submit_rect).center()));
        assert!(app.settings.pending.is_empty());
        assert!(app.settings.question_drafts.is_empty());

        let text = choose(&mut app, "First answer");
        assert_eq!(enabled(), (false, true));
        assert_eq!(
            text.iter().filter(|line| *line == "First answer").count(),
            2
        );
        assert!(
            app.settings.pending.is_empty(),
            "Selection must not submit an answer"
        );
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
        assert_eq!(
            text.iter().filter(|line| *line == "Second answer").count(),
            2
        );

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
        let [pending] = app.settings.pending.as_slice() else {
            panic!("Expected one answer request");
        };
        assert_eq!(
            opencode_indicator(&ctx),
            (dots, true),
            "Animate in the frame that sends the answer"
        );
        assert_eq!(
            pending.path,
            format!("/v1/questions/{}/answer", question.id)
        );
        assert_eq!(
            pending.body["answer"],
            json!({"response": if submit_custom { "first" } else { "second" }})
        );
        let pending = pending.clone();
        render(&mut app, vec![]);
        assert_eq!(enabled(), (false, false));
        render(&mut app, click_events(rect(submit_rect).center()));
        assert_eq!(app.settings.pending.len(), 1);

        question.state = QuestionState::Answered;
        question.update_seq.0 += 1;
        question.answer = Some(pending.body["answer"].clone());
        question.answer_request = serde_json::from_value(pending.body["request_id"].clone()).ok();
        app.backend.emit_for_test(crate::backend::Event::Request(
            pending.id,
            Ok(json!(question)),
        ));
        app.receive();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
        let text = render(&mut app, vec![]);
        assert!(!opencode_indicator(&ctx).1);
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(editor_rect))
            .is_none());
        assert!(text.iter().any(|line| line == "Unsent session prompt"));
        assert_eq!(
            app.session_prompts[&root].draft.prompt,
            "Unsent session prompt"
        );
    }
}

#[test]
fn opencode_custom_answer_enter_submits_and_shift_enter_inserts_a_line() {
    let mut app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    question.external.payload =
        json!({"fields":[{"key":"response","type":"string","required":true}]});
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::conversation::question(ui, &question, Some(app));
                });
            },
        )
    };
    app.online = false;
    let _ = render(&mut app, vec![]);
    let input = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-question-text-editor")))
        .unwrap();
    let _ = render(&mut app, click_events(input.center()));
    let _ = render(
        &mut app,
        [
            vec![egui::Event::Text("Erste Zeile".into())],
            enter_events(egui::Modifiers::SHIFT),
        ]
        .concat(),
    );
    let _ = render(
        &mut app,
        [
            vec![egui::Event::Text("Zweite Zeile".into())],
            enter_events(egui::Modifiers::NONE),
        ]
        .concat(),
    );
    assert!(
        app.settings.pending.is_empty(),
        "Enter cannot send while offline"
    );
    assert_eq!(
        app.settings.question_drafts[0].values["response"],
        "Erste Zeile\nZweite Zeile"
    );

    app.online = true;
    let _ = render(&mut app, vec![egui::Event::Ime(egui::ImeEvent::Enabled)]);
    let _ = render(&mut app, enter_events(egui::Modifiers::NONE));
    let mut events = enter_events(egui::Modifiers::NONE);
    events.push(egui::Event::Ime(egui::ImeEvent::Disabled));
    let _ = render(&mut app, events);
    assert!(
        app.settings.pending.is_empty(),
        "Enter during IME composition must not send"
    );
    let _ = render(&mut app, enter_events(egui::Modifiers::NONE));
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(
        app.settings.pending[0].body["answer"]["response"],
        "Erste Zeile\nZweite Zeile"
    );
}

#[test]
fn opencode_session_answers_multiple_tabs_together_and_keeps_the_prompt_blocked_until_confirmation()
{
    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(factory_protocol::QUESTION_ANSWER_IMAGES_CAPABILITY.into());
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
        shell_frame(app, egui::vec2(1100.0, 800.0), events)
    };
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    for _ in 0..3 {
        let _ = frame(&mut app, vec![]);
    }
    assert!(app.dialog.is_none());
    assert!(!opencode_indicator(&ctx).1);
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(prompt_id)).is_some());
    assert!(rect(prompt_id).contains_rect(rect(submit_id)));
    assert!(rect(prompt_id).contains_rect(rect(editor_id)));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(inline_id)).is_none());
    assert!(ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-question-text-editor")))
        .is_none());
    assert!(app.clipboard_image_target().is_none());
    assert!(
        app.settings.question_drafts.is_empty(),
        "Reading must not create an empty draft"
    );
    assert!(
        app.native_attachment_target().is_none(),
        "Predefined answers cannot receive pasted images"
    );
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    let output = frame(&mut app, vec![]);
    let text = frame_text(&output);
    assert!(text
        .iter()
        .any(|line| line.contains(crate::tr!("Antwort fehlt"))));
    assert!(text
        .iter()
        .any(|line| line == egui_phosphor::regular::PAPERCLIP));
    assert!(
        app.settings.pending.is_empty(),
        "Opening the summary must not send"
    );
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(false));

    let tab = |index: usize| {
        rect(egui::Id::new((
            "test-inline-question-tab",
            question.id,
            index,
        )))
    };
    let _ = frame(&mut app, click_events(tab(0).center()));
    let option = rect(egui::Id::new(("test-question-option", "Blue option")));
    let _ = frame(
        &mut app,
        click_events(option.left_center() + egui::vec2(6.0, 0.0)),
    );
    assert_eq!(app.settings.question_drafts[0].values["color"], "blue");
    let image = PromptImage::from_bytes("answer.png".into(), b"\x89PNG\r\n\x1a\n").unwrap();
    let _ = frame(&mut app, click_events(tab(1).center()));
    assert!(
        app.settings.pending.is_empty(),
        "Tab changes must not send a partial reply"
    );
    let option = rect(egui::Id::new(("test-question-option", "Small option")));
    let _ = frame(
        &mut app,
        click_events(option.left_center() + egui::vec2(6.0, 0.0)),
    );
    let own = rect(egui::Id::new((
        "test-question-option",
        crate::tr!("Eigene Antwort"),
    )));
    let _ = frame(
        &mut app,
        click_events(own.left_center() + egui::vec2(6.0, 0.0)),
    );
    let _ = frame(&mut app, vec![]);
    let target = app
        .native_attachment_target()
        .expect("Custom answers accept clipboard images");
    assert_eq!(
        target,
        crate::backend::AttachmentTarget::Question(question.id)
    );
    app.backend.emit_for_test(target.event(
        app.server.clone(),
        Ok(crate::backend::InputAttachment::Image(image.clone())),
    ));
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
    assert!(
        app.native_attachment_target().is_none(),
        "The summary must not accept clipboard images"
    );
    let text = frame_text(&output);
    assert!(
        text.iter()
            .any(|line| line.contains("Add a note: Third answer")),
        "{text:?}"
    );
    assert!(app.settings.pending.is_empty());
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    assert!(
        app.dialog.is_none(),
        "Submitting must not open a separate dialog"
    );
    assert!(
        opencode_indicator(&ctx).1,
        "The shared action starts the animation in the same frame"
    );
    let [pending] = app.settings.pending.as_slice() else {
        panic!("Expected one answer request");
    };
    let pending = pending.clone();
    assert_eq!(
        pending.path,
        format!("/v1/questions/{}/answer", question.id)
    );
    assert_eq!(
        pending.body["answer"],
        json!({"color":"blue","size":["small","Medium"],"note":"Third answer"})
    );
    assert_eq!(pending.body["images"], json!([image.clone()]));
    assert!(
        app.native_attachment_target().is_none(),
        "Never append images to a submitted answer"
    );
    assert!(app.session_prompts[&root].draft.images.is_empty());
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    assert_eq!(
        app.settings.pending.len(),
        1,
        "Do not submit twice while awaiting confirmation"
    );

    app.backend.emit_for_test(crate::backend::Event::Request(
        pending.id,
        Err(crate::backend::Failure {
            message: "HTTP technical diagnostic".into(),
            uncertain: false,
        }),
    ));
    app.receive();
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.settings.question_drafts[0].values["color"], "blue");
    let _ = frame(&mut app, vec![]);
    assert!(
        !opencode_indicator(&ctx).1,
        "A rejected request returns to waiting for the user"
    );
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    let [pending] = app.settings.pending.as_slice() else {
        panic!("Expected one retried answer");
    };
    assert_eq!(
        pending.body["answer"],
        json!({"color":"blue","size":["small","Medium"],"note":"Third answer"})
    );
    assert_eq!(pending.body["images"], json!([image]));

    question.state = QuestionState::AnswerQueued;
    question.update_seq.0 += 1;
    question.answer_request = serde_json::from_value(pending.body["request_id"].clone()).ok();
    question.answer = Some(pending.body["answer"].clone());
    app.backend.emit_for_test(crate::backend::Event::Request(
        pending.id,
        Ok(json!(question)),
    ));
    app.receive();
    let output = frame(&mut app, vec![]);
    assert!(
        opencode_indicator(&ctx).1,
        "A queued answer stays working even while the runner still reports WaitingInput"
    );
    let text = frame_text(&output);
    assert!(text.iter().any(|line| line == "Blue option"));
    assert!(text
        .iter()
        .any(|line| line == question_status(QuestionState::AnswerQueued)));
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(false));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(prompt_id)).is_some());
    assert!(visible_question(
        &app.snapshot.as_ref().unwrap().questions[0]
    ));
    assert_eq!(app.settings.question_drafts.len(), 1);

    let mut snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    snapshot.questions[0].state = QuestionState::Answered;
    snapshot.questions[0].update_seq.0 += 1;
    snapshot.commands[0].state = CommandState::Succeeded;
    app.backend
        .emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
    app.receive();
    let _ = frame(&mut app, vec![]);
    assert!(!opencode_indicator(&ctx).1);
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(prompt_id)).is_some());
    assert_eq!(
        app.session_prompts[&root].draft.prompt,
        "Nicht gesendeter Prompt"
    );
    assert!(!visible_question(
        &app.snapshot.as_ref().unwrap().questions[0]
    ));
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
        q.orchestration_note = if index == 0 {
            String::new()
        } else {
            "answer queued: model selected green".into()
        };
    }
    let rows = crate::conversation::transcript_rows(vec![], Some(snapshot), root, None);
    assert_eq!(
        rows.len(),
        2,
        "Snapshot questions must not depend on native archive output"
    );
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for row in &rows {
                let crate::conversation::TranscriptRow::Question(q) = row else {
                    panic!("Expected a question");
                };
                crate::conversation::question(ui, q, None);
            }
        });
    });
    let text = frame_text(&output);
    assert_eq!(
        text.iter()
            .filter(|line| line.as_str() == crate::tr!("Frage"))
            .count(),
        2
    );
    assert_eq!(
        text.iter()
            .filter(|line| line.as_str() == crate::tr!("Beantwortet"))
            .count(),
        2
    );
    assert!(text.iter().any(|line| line == "Blau"), "{text:?}");
    assert!(text.iter().any(|line| line == "green"), "{text:?}");
    assert!(!text
        .iter()
        .any(|line| line.contains("answer queued:") || line.contains("external_id")));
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
    let entry = |sequence, message| {
        (
            command.id,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            }),
        )
    };
    let rows = crate::conversation::transcript_rows(
        vec![
            entry(
                1,
                json!({"id":"msg_question","type":"assistant","content":[
                    {"id":"call_other_id","type":"tool","name":"question","state":{"input":{"questions":[{"header":"Startordner"}]}}}
                ]}),
            ),
            entry(
                2,
                json!({"id":"msg_reply","type":"assistant","text":"Jetzt geht es weiter."}),
            ),
        ],
        Some(snapshot),
        root,
        None,
    );
    use crate::conversation::TranscriptRow;
    assert!(matches!(
        rows.as_slice(),
        [
            TranscriptRow::Message(_, _),
            TranscriptRow::Question(_),
            TranscriptRow::Message(_, _)
        ]
    ));
}
