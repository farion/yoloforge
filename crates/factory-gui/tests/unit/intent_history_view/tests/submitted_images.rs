#[test]
fn every_intent_prompt_route_shows_the_user_message_before_a_runner_or_archive_reply() {
    for action in [
        "inputs",
        "implementation-prompt",
        "discussion-prompt",
        "manual-prompt",
        "queued-prompt",
    ] {
        let (mut app, intent, root) = setup();
        let path = if matches!(action, "manual-prompt" | "queued-prompt") {
            format!("/v1/commands/{root}/{action}")
        } else {
            format!("/v1/tasks/{intent}/{action}")
        };
        let request = RequestId::new();
        let local = app.write(
            "input",
            "POST",
            path,
            json!({"request_id":request,"prompt":"Screenshot user message","images":[
                {"name":"Windows.png","mime":"image/png","data":"AA=="}],"files":[]}),
        );
        assert!(app.in_flight.contains(&local));
        let status = app.top_tab_status(0);
        assert_eq!(
            status.label.as_deref(),
            Some(TicketState::InProgress.label_de())
        );
        assert_eq!(status.color, crate::app::BLUE);
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        let text = draw(&mut app, vec![]);
        assert_eq!(
            text.iter()
                .filter(|line| *line == "Screenshot user message")
                .count(),
            1,
            "{action}: {text:?}"
        );
        assert!(
            text.iter()
                .any(|line| line.starts_with(TicketState::InProgress.label_de())
                    && line.contains(crate::tr!("Nachricht wird übertragen …"))),
            "{action}: {text:?}"
        );
        assert!(
            !text.iter().any(|line| line == crate::tr!("Factory Prompt")),
            "{action}: {text:?}"
        );
    }
}

#[test]
fn clipboard_conversion_has_an_image_tile_and_cannot_send_without_its_attachment() {
    let (mut app, intent, _) = setup();
    draw(&mut app, vec![]);
    let stable = CommandId(intent.0);
    let import = RequestId::new();
    let composer = app.session_prompts.get_mut(&stable).unwrap();
    composer.draft.prompt = "With screenshot".into();
    let target = composer.id;
    app.backend
        .emit_for_test(crate::backend::Event::AttachmentPreparing(
            target,
            import,
            "Clipboard.bmp".into(),
        ));
    app.receive();
    let before = app.settings.pending.len();
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let ctx = app.backend.context().clone();
    assert!(ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-attachment-preparing", &import))))
        .is_some());
    draw(
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(
        app.settings.pending.len(),
        before,
        "Encoding must finish before this draft can be sent"
    );
    app.backend
        .emit_for_test(crate::backend::Event::AttachmentPrepared(
            target,
            import,
            Ok(crate::backend::InputAttachment::Image(PromptImage {
                name: "Clipboard.png".into(),
                mime: "image/png".into(),
                data: "AA==".into(),
            })),
        ));
    app.receive();
    let composer = &app.session_prompts[&stable];
    assert!(composer.preparing_attachments.is_empty());
    assert_eq!(composer.draft.images[0].name, "Clipboard.png");
    let failed = RequestId::new();
    app.backend
        .emit_for_test(crate::backend::Event::AttachmentPreparing(
            target,
            failed,
            "Broken.bmp".into(),
        ));
    app.backend
        .emit_for_test(crate::backend::Event::AttachmentPrepared(
            target,
            failed,
            Err("invalid bitmap".into()),
        ));
    app.receive();
    assert!(
        app.session_prompts[&stable]
            .preparing_attachments
            .is_empty(),
        "A failed import must not leave the composer blocked"
    );
}

#[test]
fn accepted_manual_image_message_stays_visible_until_its_native_message_arrives() {
    let (mut app, _, root) = setup();
    let prompt = conversation::SubmittedPrompt::from_request(&json!({
        "request_id":RequestId::new(),"prompt":"Accepted screenshot","images":[
            {"name":"Windows.png","mime":"image/png","data":"AA=="}],"files":[]
    }))
    .unwrap();
    app.queued_session_prompts
        .insert((root, 123), (None, Some(root), prompt));
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let text = draw(&mut app, vec![]);
    assert_eq!(
        text.iter()
            .filter(|line| *line == "Accepted screenshot")
            .count(),
        1,
        "{text:?}"
    );
    let snapshot = app.fixture_snapshot_mut();
    let command = snapshot.commands.iter_mut().find(|c| c.id == root).unwrap();
    command.state = CommandState::Succeeded;
    command.agent_spec.as_mut().unwrap().manual_turn = true;
    draw(&mut app, vec![]);
    let text = draw(&mut app, vec![]);
    assert_eq!(
        text.iter()
            .filter(|line| *line == "Accepted screenshot")
            .count(),
        1,
        "{text:?}"
    );
    let mut archived = message(&agent_message_id(root), 1, "");
    Arc::make_mut(&mut archived).message = json!({
        "id":agent_message_id(root),"type":"user","text":"Accepted screenshot"
    });
    app.tabs[0].archives.get_mut(&root).unwrap().push(archived);
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let text = draw(&mut app, vec![]);
    assert_eq!(
        text.iter()
            .filter(|line| *line == "Accepted screenshot")
            .count(),
        1,
        "{text:?}"
    );
    assert!(app.queued_session_prompts.is_empty());
}
