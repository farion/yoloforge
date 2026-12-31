#[test]
fn manual_session_create_explains_missing_server_support() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let ctx = app.backend.context().clone();
    let draw =
        |app: &mut App, events| crate::tests::shell_frame(app, egui::vec2(1100.0, 700.0), events);
    app.set_page(Page::Sessions);
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let create = ctx
        .data(|d| {
            d.get_temp::<(egui::Rect, bool)>(egui::Id::new((
                "test-list-header-add",
                Page::Sessions,
            )))
        })
        .unwrap()
        .0
        .center();
    crate::tests::assert_server_compatibility_tooltip(&ctx, create, |events| {
        draw(&mut app, events)
    });
    let _ = draw(&mut app, crate::tests::click_events(create));
    assert!(app.settings.pending.is_empty());

    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.server_capabilities.push(CAPABILITY.into());
    s.protocol_version += 1;
    assert!(!server_supports(s, CAPABILITY));
    s.protocol_version = factory_protocol::PROTOCOL_VERSION;
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let _ = draw(&mut app, crate::tests::click_events(create));
    assert_eq!(app.settings.pending.len(), 1);
}

#[test]
fn queue_wait_outranks_native_idle_and_exposes_retry_details() {
    let app = crate::tests::fixture();
    let s = app.snapshot.as_deref().unwrap();
    let command = &s.commands[0];
    let mut direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        release_agent: true,
        id: CommandId::new(),
        project_id: s.projects[0].id,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: Some(command.stream_id),
        selection: None,
        root_command_id: Some(command.id),
        current_command_id: Some(command.id),
        preparation_failed: false,
    };
    for (wait, label, color) in [
        (
            DirectQueueWait::Publication,
            crate::tr!("Wartet auf Git-Übernahme").to_owned(),
            AMBER,
        ),
        (
            DirectQueueWait::Admission,
            crate::tr!("Antwort wird vorbereitet …").to_owned(),
            BLUE,
        ),
        (
            DirectQueueWait::CurrentTurn,
            crate::tr!("Antwort wird vorbereitet …").to_owned(),
            BLUE,
        ),
        (
            DirectQueueWait::Paused,
            crate::tr!("Projekt pausiert").to_owned(),
            AMBER,
        ),
        (
            DirectQueueWait::Retry("Git fetch failed".into()),
            crate::tr!(
                "Automatischer Wiederholungsversuch: {reason}",
                reason = "Git fetch failed"
            ),
            RED,
        ),
    ] {
        direct.queue_wait = Some(wait);
        for ended in [false, true] {
            let result = status(s, &direct, true, false, ended);
            assert_eq!(result.label.as_deref(), Some(label.as_str()));
            assert_eq!(result.color, color);
            assert_eq!(result.working, color == BLUE);
        }
    }
    direct.state = DirectState::Archived;
    assert_eq!(
        status(s, &direct, true, false, true).label.as_deref(),
        Some(crate::tr!("Archiviert"))
    );
}

#[test]
fn shared_server_state_outranks_native_idle_for_every_interactive_role() {
    use factory_protocol::interactive::InteractiveState as I;
    let mut app = crate::tests::fixture();
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.commands[0].state = CommandState::Accepted;
    s.commands[0].result = None;
    let command = &s.commands[0];
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        release_agent: true,
        id: CommandId::new(),
        project_id: s.projects[0].id,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: Some(command.stream_id),
        selection: None,
        root_command_id: Some(command.id),
        current_command_id: Some(command.id),
        preparation_failed: false,
    };
    let id = command.id;
    let fixtures: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../../../shared/interactive-session-states.json"
    ))
    .unwrap();
    for language in [
        crate::i18n::Language::German,
        crate::i18n::Language::English,
    ] {
        crate::i18n::set_language(language);
        for role in [ROLE, factory_protocol::releases::AGENT_ROLE, "implementer"] {
            s.commands[0].agent_spec.as_mut().unwrap().role = role.into();
            for fixture in &fixtures {
                let state: I = serde_json::from_value(fixture["state"].clone()).unwrap();
                s.session_states.insert(id, state.clone());
                let active = status(s, &direct, true, false, false);
                let native_idle = status(s, &direct, true, false, true);
                assert_eq!(active.label, native_idle.label);
                assert_eq!(active.working, native_idle.working);
                assert_ne!(active.label.as_deref(), Some(crate::tr!("Leerlauf")));
                assert_eq!(
                    state == I::NeedsInput,
                    active.label.as_deref() == Some(crate::tr!("Deine Antwort erforderlich"))
                );
                let language = if crate::tr!("Leerlauf") == "Idle" {
                    "en"
                } else {
                    "de"
                };
                assert_eq!(active.label.as_deref(), fixture[language].as_str());
                assert_eq!(active.working, fixture["working"].as_bool().unwrap());
                if let Some(color) = fixture["color"].as_str() {
                    assert_eq!(
                        active.color,
                        match color {
                            "amber" => AMBER,
                            "purple" => PURPLE,
                            "red" => RED,
                            "green" => GREEN,
                            "blue" => BLUE,
                            _ => panic!("Unexpected fixture color"),
                        }
                    );
                }
            }
        }
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn direct_intent_is_visible_in_its_tab_and_linked_from_the_inbox() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = &mut snapshot.commands[0];
    command.agent_spec.as_mut().unwrap().role = ROLE.into();
    command.state = CommandState::Accepted;
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        release_agent: false,
        id: CommandId::new(),
        project_id: snapshot.projects[0].id,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: Some(command.stream_id),
        selection: Some(DirectSelection {
            reasoning: Default::default(),
            runner_id: command.runner_id,
            model: None,
            optional_mcps: None,
        }),
        root_command_id: Some(command.id),
        current_command_id: Some(command.id),
        preparation_failed: false,
    };
    let question = &mut snapshot.questions[0];
    question.command_id = command.id;
    question.session_id = command.session_id();
    question.state = QuestionState::Pending;
    question.external.kind = QuestionKind::Permission;
    question.external.payload = json!({
        "action": INTENT_APPROVAL,
        "metadata":{"direct_intent":{"title":"Neuer Entwurf","prompt":"**Wichtiger Inhalt**","enqueue":true}}
    });
    snapshot.questions.truncate(1);
    snapshot.directs.push(direct.clone());
    assert_eq!(
        question_task_groups(snapshot, direct.project_id, false).len(),
        1
    );
    // The proposed Intent is not an assignment to this manual session.
    snapshot.tickets[0].execution_command = None;
    snapshot.streams[0].ticket_ids.clear();
    app.open_direct(&direct);
    let index = app.active_tab - 1;
    assert_eq!(app.tabs[index].title, crate::tr!("Chat"));
    let title = "Suche verbessern";
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.session_titles.insert(
        agent_session_id(direct.root_command_id.unwrap()),
        title.into(),
    );
    assert_eq!(card_title(snapshot, &direct), title);
    assert_eq!(app.tabs[index].display_title(Some(snapshot)), title);
    let reference = "YOLO-abcdef";
    snapshot
        .directs
        .iter_mut()
        .find(|d| d.id == direct.id)
        .unwrap()
        .reference = Some(reference.into());
    assert_eq!(
        app.tabs[index].display_title(Some(snapshot)),
        format!("{title}: {reference}")
    );
    let mut caption_direct = direct.clone();
    caption_direct.reference = Some(reference.into());
    let later_turn = CommandId::new();
    caption_direct.current_command_id = Some(later_turn);
    snapshot
        .session_titles
        .insert(agent_session_id(later_turn), "Anderer Titel".into());
    assert_eq!(
        crate::directs::title(snapshot, &caption_direct),
        format!("{title}: {reference}")
    );
    snapshot.session_titles.insert(
        agent_session_id(direct.root_command_id.unwrap()),
        "Bla blupp".into(),
    );
    assert_eq!(
        app.tabs[index].display_title(Some(snapshot)),
        "Bla blupp: YOLO-abcdef"
    );
    snapshot.session_titles.insert(
        agent_session_id(direct.root_command_id.unwrap()),
        title.into(),
    );
    caption_direct.reference = Some(" ".into());
    assert_eq!(crate::directs::title(snapshot, &caption_direct), title);
    caption_direct.reference = Some(reference.into());
    caption_direct.release_agent = true;
    assert_eq!(
        crate::directs::title(snapshot, &caption_direct),
        crate::tr!("Projekt-Engineer")
    );
    crate::tests::complete_session_archive_reads(&mut app);
    let output = crate::tests::shell_frame(&mut app, egui::vec2(1100.0, 700.0), vec![]);
    let text = crate::tests::frame_text(&output);
    for expected in [
        title,
        "Neuer Entwurf",
        "Wichtiger Inhalt",
        "Intent einreihen",
    ] {
        assert!(
            text.iter().any(|line| line.contains(expected)),
            "{expected:?}: {text:?}"
        );
    }
    let caption = format!("{title}: {reference}");
    assert!(
        text.iter().any(|line| line.contains(&caption)),
        "{caption:?}: {text:?}"
    );
    assert!(!text
        .iter()
        .any(|line| line.contains(crate::tr!("OpenCode · Manuelle Session"))));
    assert!(!text.iter().any(|line| line.contains("erweiterte Freigabe")));
    assert!(app.settings.pending.is_empty());
}
