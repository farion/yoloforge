#[test]
fn failed_native_turn_is_not_input_needed_and_missing_scoped_commands_do_not_lock_deletion() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot
        .server_capabilities
        .extend([DELETE_CAPABILITY.into(), ARCHIVE_CAPABILITY.into()]);
    let command = &mut snapshot.commands[0];
    command.agent_spec.as_mut().unwrap().role = ROLE.into();
    command.state = CommandState::Accepted;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let command_id = command.id;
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
        root_command_id: Some(command_id),
        current_command_id: Some(command_id),
        preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let index = app.active_tab - 1;
    let entry = |sequence, message| {
        std::sync::Arc::new(factory_core::ArchivedMessage {
            sequence,
            sample_revision: 1,
            captured_unix_ms: sequence,
            message,
        })
    };
    app.tabs[index].archives.insert(
        command_id,
        vec![
            entry(1, json!({"type":"user"})),
            entry(
                2,
                json!({"type":"idle","outcome":"failed","error":{"message":"Expected JSON value"}}),
            ),
        ],
    );
    assert!(
        app.top_tab_status(index).working,
        "Loading an archived failure cannot change live activity"
    );
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state =
        CommandState::Failed;
    let failed = app.top_tab_status(index);
    assert_eq!(failed.label.as_deref(), Some(crate::tr!("Fehlgeschlagen")));
    assert_eq!(failed.color, RED);
    assert!(!failed.working);
    app.tabs[index]
        .archives
        .get_mut(&command_id)
        .unwrap()
        .push(entry(3, json!({"type":"user"})));
    assert!(
        !app.top_tab_status(index).working,
        "Loading a user message cannot restart a failed execution"
    );
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state =
        CommandState::Accepted;
    assert!(app.top_tab_status(index).working);

    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .commands
        .clear();
    let snapshot = app.snapshot.as_deref().unwrap();
    assert!(delete_blocker(&app, snapshot, &direct).is_none());
    assert!(archive_blocker(&app, snapshot, &direct).is_none());
    confirm_delete(&mut app, &direct);
    assert!(matches!(app.dialog, Some(Dialog::Form(ref form)) if form.method == "DELETE"));
}

#[test]
fn chat_attention_and_connection_waits_are_not_normal_prompt_activity() {
    let mut app = crate::tests::fixture();
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.commands[0].state = CommandState::Accepted;
    s.commands[0].result = None;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let command = &s.commands[0];
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        release_agent: false,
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
    let runner = command.runner_id;
    s.session_states.insert(
        command.id,
        factory_protocol::interactive::InteractiveState::Working,
    );
    s.runner_names.insert(runner, "Windows".into());
    s.runners
        .iter_mut()
        .find(|r| r.id == runner)
        .unwrap()
        .connection = ConnectionState::Unreachable;
    let waiting = status(s, &direct, true, false, false);
    assert_eq!(
        (waiting.label.as_deref(), waiting.color, waiting.working),
        (
            Some(format!("{}: Windows", crate::tr!("Wartet auf Runner-Rückmeldung")).as_str()),
            AMBER,
            false
        )
    );
    let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    question.command_id = s.commands[0].id;
    question.state = QuestionState::Pending;
    question.external.kind = QuestionKind::Permission;
    question.external.payload = serde_json::json!({});
    s.questions.push(question);
    s.session_states.insert(
        s.commands[0].id,
        factory_protocol::interactive::InteractiveState::NeedsInput,
    );
    let approval = status(s, &direct, true, false, false);
    assert_eq!(
        (approval.label.as_deref(), approval.color, approval.working),
        (Some(crate::tr!("Freigabe erforderlich")), PURPLE, false)
    );
    s.questions[0].external.kind = QuestionKind::Form;
    assert_eq!(
        status(s, &direct, true, false, false).label.as_deref(),
        Some(crate::tr!("Deine Antwort erforderlich"))
    );
}

#[test]
fn completed_answer_preserves_server_decision_until_handled() {
    let mut app = crate::tests::fixture();
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    let command = &s.commands[0];
    let mut direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: true,
        reference: None,
        release_agent: false,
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
    let attention = status(s, &direct, true, false, true);
    assert_eq!(attention.label.as_deref(), Some(crate::tr!("Bereit")));
    assert_eq!(attention.glyph, egui_phosphor::regular::CHAT_CIRCLE_TEXT);
    assert_eq!(attention.color, crate::app::PURPLE);
    assert!(!status(s, &direct, true, false, true).working);
    direct.decision_pending = false;
    assert_eq!(
        status(s, &direct, true, false, true).label.as_deref(),
        Some(crate::tr!("Fertig"))
    );
    direct.current_command_id = None;
    let empty = status(s, &direct, true, false, false);
    assert_eq!(empty.label.as_deref(), Some(crate::tr!("Neuer Chat")));
    assert_eq!(empty.color, MUTED);
}

#[test]
fn follow_up_link_can_be_reopened_after_closing_without_confirmation() {
    let mut app = crate::tests::fixture();
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: true,
        reference: None,
        release_agent: false,
        id: CommandId::new(),
        project_id: app.settings.project.unwrap(),
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    let key = (app.server.clone(), direct.id, "answer".to_owned());
    let ctx = egui::Context::default();
    for _ in 0..2 {
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        action_link(ui, &mut app, &direct, "answer", Action::FollowUp, "Brief")
                    });
                },
            )
        };
        let frame = draw(vec![]);
        let pos = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == Action::FollowUp.label() => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("available follow-up link");
        let click = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        draw(vec![egui::Event::PointerMoved(pos), click(true)]);
        draw(vec![click(false)]);
        assert!(
            matches!(app.dialog, Some(Dialog::Task(ref task)) if task.direct_action.as_ref() == Some(&key))
        );
        assert!(!app.settings.executed_direct_actions.contains(&key));
        assert!(app.settings.pending.is_empty());
        assert!(app.settings.pending_direct_actions.is_empty());
        app.dialog = None;
        app.settings =
            serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    }
}

#[test]
fn executed_action_stays_disabled_after_settings_reload() {
    let mut app = crate::tests::fixture();
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: true,
        reference: None,
        release_agent: false,
        id: CommandId::new(),
        project_id: app.settings.project.unwrap(),
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    let key = (app.server.clone(), direct.id, "answer".to_owned());
    app.settings.executed_direct_actions.insert(key.clone());
    app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    assert!(app.settings.executed_direct_actions.contains(&key));
    let ctx = egui::Context::default();
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    action_link(ui, &mut app, &direct, "answer", Action::FollowUp, "Brief")
                });
            },
        )
    };
    let frame = draw(vec![]);
    let pos = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains(crate::tr!("[ausgeführt]")) => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("executed action label");
    let click = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    draw(vec![egui::Event::PointerMoved(pos), click(true)]);
    let clicked = draw(vec![click(false)]);
    assert!(app.dialog.is_none());
    assert!(!clicked
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
}

#[test]
fn a_completed_direct_answer_can_open_an_editable_follow_up_without_a_request() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let direct = CommandId::new();
    let brief = "Suche verbessern\n\nErgebnisliste nach Datum sortieren.";
    let link = "[Folge-Intent erstellen](yoloforge://direct/follow-up)";
    let reply = |role: &str, finish: &str, body: &str| {
        json!({
            "type":role, "finish":finish, "content":[{"type":"text", "text":body}]
        })
    };
    let text = format!("{brief}\n\n{link}");
    let value = reply("assistant", "stop", &text);
    let (_, action, prefill) = crate::conversation::direct_action(&value).unwrap();
    assert_eq!(action, Action::FollowUp);
    assert_eq!(prefill, brief);
    assert!(crate::conversation::direct_action(&reply("user", "stop", &text)).is_none());
    assert!(crate::conversation::direct_action(&reply("assistant", "tool-calls", &text)).is_none());
    assert!(suggestion(&format!("```md\n{brief}\n\n{link}")).is_none());
    assert!(suggestion(&format!("{brief}\n{link}")).is_none());
    assert_eq!(
        suggestion("Bereit.\n\n[Release anlegen](yoloforge://direct/release)"),
        Some((Action::Release, "Bereit."))
    );
    open_follow_up(&mut app, direct, project, None, prefill.into());
    assert!(
        matches!(app.dialog, Some(Dialog::Task(ref task)) if task.draft.prompt == brief
        && task.draft.project == project && task.direct_conversion == Some((direct, None, false))
        && task.draft.include_project_knowledge)
    );
    assert!(app.in_flight.is_empty());
    assert!(app.settings.pending.is_empty());
}
