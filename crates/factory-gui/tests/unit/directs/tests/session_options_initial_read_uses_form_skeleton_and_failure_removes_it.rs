use super::*;

#[test]
fn session_options_initial_read_uses_form_skeleton_and_failure_removes_it() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = OptionsDialog {
        reasoning: Default::default(),
        kind: OptionKind::Model, project: app.settings.project.unwrap(), initial: None,
        root: CommandId::new(), read: Some(900), write: None, mcp_check: None,
        loaded: false, mcp_editable: true, model: None, mcps: None, error: None,
    };
    let mut draw = |app: &mut App| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 720.0))),
        ..Default::default()
    }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| { dialog.show(ui, app, 600.0); });
    });
    let fields = |output: &egui::FullOutput| output.shapes.iter().filter(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.rect.height() == 32.0)).count();
    assert!(fields(&draw(&mut app)) >= 3);
    app.responses.insert(900, Err(crate::backend::Failure {
        message: "HTTP 503".into(), uncertain: false,
    }));
    assert_eq!(fields(&draw(&mut app)), 0);
}

fn unused_chat(app: &mut App) -> Direct {
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(EMPTY_DELETE_CAPABILITY.into());
    let direct: Direct = serde_json::from_value(json!({
        "id":CommandId::new(), "project_id":snapshot.projects[0].id,
        "state":"open", "created_unix_ms":1, "stream_id":null, "selection":null,
        "root_command_id":null, "current_command_id":null, "preparation_failed":false
    })).unwrap();
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    direct
}

#[test]
fn unused_chat_is_deleted_once_when_leaving_or_closing_its_tab() {
    for close in [false, true] {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        leave_unused_chat(&mut app);
        assert!(app.settings.pending.is_empty(), "opening a chat must not delete it");
        if close { app.tabs.clear(); }
        app.active_tab = 0;
        leave_unused_chat(&mut app);
        leave_unused_chat(&mut app);
        assert_eq!(app.settings.pending.len(), 1);
        let request = &app.settings.pending[0];
        assert_eq!(request.method, "DELETE");
        assert_eq!(request.path, format!("/v1/directs/{}", direct.id));
        assert_eq!(request.body["only_if_empty"], true);
    }
}

#[test]
fn leaving_chat_preserves_drafts_pending_prompts_and_concurrent_work() {
    for protection in ["draft", "saved draft", "image", "file", "pending", "work"] {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        let mut composer = TaskDialog::session(&app, direct.project_id, direct.id);
        if protection == "draft" || protection == "saved draft" {
            composer.draft.prompt = " ".into();
        }
        if protection == "image" {
            composer.draft.images.push(PromptImage {name:"picture.png".into(), mime:"image/png".into(), data:"".into()});
        }
        if protection == "file" {
            composer.draft.files.push(PromptFile {name:"input.txt".into(), mime:"text/plain".into(), data:"".into()});
        }
        if protection == "saved draft" {
            composer.persist(&mut app);
        } else {
            app.session_prompts.insert(direct.id, composer);
        }
        leave_unused_chat(&mut app);
        if protection == "pending" {
            app.write("prompt", "POST", format!("/v1/directs/{}/prompt", direct.id),
                json!({"request_id":RequestId::new(), "prompt":"hello"}));
        }
        if protection == "work" {
            std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.iter_mut()
                .find(|d| d.id == direct.id).unwrap().current_command_id = Some(CommandId::new());
        }
        app.active_tab = 0;
        leave_unused_chat(&mut app);
        assert!(app.settings.pending.iter().all(|r| r.method != "DELETE"), "{protection}");
    }
}

#[test]
fn guarded_delete_receipt_keeps_chat_that_received_work() {
    let mut app = crate::tests::fixture();
    let mut direct = unused_chat(&mut app);
    leave_unused_chat(&mut app);
    app.active_tab = 0;
    leave_unused_chat(&mut app);
    let request = app.settings.pending[0].id;
    direct.current_command_id = Some(CommandId::new());
    app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
    app.receive();
    assert!(app.snapshot.as_ref().unwrap().directs.iter().any(|d| d.id == direct.id));
    assert!(app.tabs.iter().any(|t| t.direct_id == Some(direct.id)));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn deleting_active_unused_chat_does_not_schedule_another_delete() {
    for guarded in [false, true] {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        leave_unused_chat(&mut app);
        let request = app.write("delete", "DELETE", format!("/v1/directs/{}", direct.id),
            json!(DeleteDirect { request_id: RequestId::new(), only_if_empty: guarded }));
        app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
        app.receive();
        leave_unused_chat(&mut app);
        leave_current_chat(&mut app);
        assert!(app.settings.pending.is_empty(), "deleted chat must not be deleted again");
        assert!(!app.tabs.iter().any(|tab| tab.direct_id == Some(direct.id)));
    }
}

#[test]
fn leaving_unused_chat_with_pending_delete_does_not_duplicate_request() {
    let mut app = crate::tests::fixture();
    let direct = unused_chat(&mut app);
    leave_unused_chat(&mut app);
    app.write("delete", "DELETE", format!("/v1/directs/{}", direct.id),
        json!(DeleteDirect { request_id: RequestId::new(), only_if_empty: false }));
    app.active_tab = 0;
    leave_unused_chat(&mut app);
    assert_eq!(app.settings.pending.len(), 1);
}

#[test]
fn scoped_read_omitting_active_chat_does_not_count_as_navigation() {
    let mut app = crate::tests::fixture();
    let direct = unused_chat(&mut app);
    leave_unused_chat(&mut app);
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.clear();
    leave_unused_chat(&mut app);
    assert!(app.settings.pending.is_empty());
    app.active_tab = 0;
    leave_unused_chat(&mut app);
    assert_eq!(app.settings.pending[0].path, format!("/v1/directs/{}", direct.id));
}

#[test]
fn closing_window_discards_untouched_chat_but_preserves_draft() {
    for draft in [false, true] {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        if draft {
            let mut composer = TaskDialog::session(&app, direct.project_id, direct.id);
            composer.draft.prompt = "continue later".into();
            app.session_prompts.insert(direct.id, composer);
        }
        leave_current_chat(&mut app);
        assert_eq!(app.settings.pending.iter().any(|r| r.method == "DELETE"), !draft);
    }
}

#[test]
fn failed_seeded_chat_creation_keeps_retry_context_only_for_delivery_retries() {
    for uncertain in [false, true] {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        create_with_prompt(&mut app, project, "Fix\nlog".into());
        let request = app.chat_creation.unwrap().0;
        app.backend.emit_for_test(crate::backend::Event::Request(request,
            Err(crate::backend::Failure { message: "connection failed".into(), uncertain })));
        app.receive();
        assert_eq!(app.settings.pending_chat_prompts.contains_key(&request), uncertain);
        assert_eq!(app.settings.pending.iter().any(|r| r.id == request), uncertain);
    }
}

#[test]
fn seeded_chat_survives_navigation_and_restores_editable_prompt_without_sending() {
    let mut app = crate::tests::fixture();
    let direct = unused_chat(&mut app);
    app.tabs.clear();
    app.active_tab = 0;
    create_with_prompt(&mut app, direct.project_id, "Fix the cause\n\ncomplete log".into());
    let request = app.chat_creation.unwrap().0;
    let saved: crate::persistence::Settings =
        serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    assert_eq!(saved.pending_chat_prompts[&request], "Fix the cause\n\ncomplete log");
    app.set_page(Page::Tasks);
    app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
    app.receive();
    assert!(app.settings.pending_chat_prompts.is_empty());
    let composer = TaskDialog::session(&app, direct.project_id, direct.id);
    assert_eq!(composer.draft.prompt, "Fix the cause\n\ncomplete log");
    assert!(!app.settings.pending.iter().any(|r| r.method == "DELETE" || r.path.ends_with("/prompt")));
}

#[test]
fn creation_confirmed_after_navigation_is_discarded_instead_of_reopened() {
    let mut app = crate::tests::fixture();
    let direct = unused_chat(&mut app);
    app.tabs.clear();
    app.active_tab = 0;
    app.set_page(Page::Sessions);
    create(&mut app, direct.project_id);
    let request = app.chat_creation.unwrap().0;
    app.set_page(Page::Tasks);
    app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
    app.receive();
    assert!(app.tabs.is_empty());
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].body["only_if_empty"], true);
}

#[test]
fn chat_intent_and_draft_confirmations_only_submit_the_requested_save() {
    for enqueue in [false, true] {
        let mut app = crate::tests::fixture();
        app.online = true;
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(CAPABILITY.into());
        let mut question = snapshot.questions[0].clone();
        question.external.kind = QuestionKind::Permission;
        question.external.payload = json!({"action":INTENT_APPROVAL,
            "metadata":{"direct_intent":{"title":"Suche","prompt":"Nach Datum sortieren","enqueue":enqueue}}});
        let intent = DirectIntent::from_permission(&question.external).unwrap();
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0))),
            events, ..Default::default()
        }, |ctx| { egui::CentralPanel::default().show(ctx, |ui| intent_approval(ui, app, &question, &intent)); });
        let output = draw(&mut app, vec![]);
        let mut text = vec![];
        for shape in &output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|s| s.contains(if enqueue { "Intent einreihen" } else { "Entwurf speichern" })), "{text:?}");
        assert!(text.iter().all(|s| !s.contains("gespeichert")));
        assert!(app.settings.pending.is_empty());
        let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-chat-intent-confirm")).unwrap());
        let _ = draw(&mut app, crate::tests::click_events(rect.center()));
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(app.settings.pending[0].path, format!("/v1/questions/{}/answer", question.id));
        assert_eq!(app.settings.pending[0].body["answer"], json!({"decision":"once"}));
    }
}

#[test]
fn saved_chat_intents_and_drafts_have_visible_open_actions() {
    for draft in [false, true] {
        let mut app = crate::tests::fixture();
        app.online = true;
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.retain(|c| c != factory_protocol::desktop_reads::CAPABILITY);
        let ticket = &mut snapshot.tickets[0];
        ticket.draft = draft;
        ticket.status = if draft { TicketState::Draft } else { TicketState::Backlog };
        let id = ticket.id;
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui|
                saved_intent_link(ui, app, id, draft));
        });
        let output = draw(&mut app, vec![]);
        let mut text = vec![];
        for shape in &output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        let expected = if draft { "Entwurf gespeichert. Öffnen" } else { "Intent gespeichert und eingereiht. Öffnen" };
        assert!(text.iter().any(|s| s.contains(expected)), "{text:?}");
        let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-chat-intent-open")).unwrap());
        let _ = draw(&mut app, crate::tests::click_events(rect.center()));
        if draft {
            assert!(matches!(app.dialog, Some(Dialog::TaskEditing { id: opened, .. }) if opened == id));
        } else {
            assert!(app.tabs.iter().any(|tab| tab.intent == Some(id)));
        }
    }
}

#[test]
fn engineer_starts_on_factory_with_all_runners_offline_and_no_checkout_binding() {
    let mut app=crate::tests::fixture();
    let snapshot=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(factory_protocol::releases::FACTORY_ENGINEER_CAPABILITY.into());
    for runner in &mut snapshot.runners {runner.connection=ConnectionState::Unreachable;}
    snapshot.projects[0].runner_bindings.clear();
    let direct=Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false,
        reference:None,release_agent:true,id:CommandId::new(),project_id:snapshot.projects[0].id,
        state:DirectState::Open,created_unix_ms:1,stream_id:None,selection:None,
        root_command_id:None,current_command_id:None,preparation_failed:false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let index=app.active_tab-1;
    app.tabs[index].direct_options.runner=Some(RunnerId::new());
    let selection=initial_choices(None,&mut app,index,&direct).unwrap();
    assert_eq!(selection.runner_id.to_string(),FACTORY_EXECUTOR_ID);
    assert!(app.snapshot.as_ref().unwrap().projects[0].runner_bindings.is_empty());
}

#[test]
fn new_chat_can_select_a_server_runner_without_checkout_binding() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project_id = snapshot.projects[0].id;
    let source = snapshot.runners[0].id;
    snapshot.runners[0].connection = ConnectionState::Online;
    snapshot.runners[0].opencode = OpenCodeStatus::Ready { version: "2.4.1".into() };
    snapshot.runners[0].capabilities.push(CAPABILITY.into());
    let mut server = snapshot.runners[0].clone();
    server.id = RunnerId::new();
    server.name = "Hetzner".into();
    server.location = RunnerLocation::Server;
    let server_id = server.id;
    snapshot.runners.push(server);
    snapshot.projects[0].runner_bindings = [(source, ProjectLocation {
        repository_path: "/laptop/project".into(), service_registration: String::new(),
    })].into();
    let direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false,
        reference: None, release_agent: false,
        id: CommandId::new(), project_id, state: DirectState::Open,
        created_unix_ms: 1, stream_id: None, selection: None,
        root_command_id: None, current_command_id: None, preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let index = app.active_tab - 1;
    app.tabs[index].direct_options.runner = Some(server_id);
    let selected = initial_choices(None, &mut app, index, &direct).expect("unbound server is selectable");
    assert_eq!(selected.runner_id, server_id);
    assert!(!app.snapshot.as_ref().unwrap().projects[0].runner_bindings.contains_key(&server_id));

    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).runners.last_mut().unwrap().connection = ConnectionState::Unreachable;
    assert!(initial_choices(None, &mut app, index, &direct).is_none());
    let runner = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).runners.last_mut().unwrap();
    runner.connection = ConnectionState::Online;
    runner.opencode = OpenCodeStatus::Unavailable;
    assert!(initial_choices(None, &mut app, index, &direct).is_none());
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).runners.last_mut().unwrap().opencode =
        OpenCodeStatus::Ready { version: "2.4.1".into() };
    assert!(initial_choices(None, &mut app, index, &Direct { release_agent: true, ..direct }).is_none(),
        "Engineer still requires a ready target checkout");
}

#[test]
fn failed_native_turn_is_not_input_needed_and_missing_scoped_commands_do_not_lock_deletion() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.server_capabilities.extend([DELETE_CAPABILITY.into(), ARCHIVE_CAPABILITY.into()]);
    let command = &mut snapshot.commands[0];
    command.agent_spec.as_mut().unwrap().role = ROLE.into();
    command.state = CommandState::Accepted;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let command_id = command.id;
    let direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false,
        reference: None, release_agent: false,
        id: CommandId::new(), project_id: snapshot.projects[0].id, state: DirectState::Open,
        created_unix_ms: 1, stream_id: Some(command.stream_id),
        selection: Some(DirectSelection { reasoning: Default::default(), runner_id: command.runner_id, model: None, optional_mcps: None }),
        root_command_id: Some(command_id), current_command_id: Some(command_id), preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let index = app.active_tab - 1;
    let entry = |sequence, message| std::sync::Arc::new(factory_core::ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence, message,
    });
    app.tabs[index].archives.insert(command_id, vec![
        entry(1, json!({"type":"user"})),
        entry(2, json!({"type":"idle","outcome":"failed","error":{"message":"Expected JSON value"}})),
    ]);
    assert!(app.top_tab_status(index).working,"Loading an archived failure cannot change live activity");
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state=CommandState::Failed;
    let failed = app.top_tab_status(index);
    assert_eq!(failed.label.as_deref(), Some(crate::tr!("Fehlgeschlagen")));
    assert_eq!(failed.color, RED);
    assert!(!failed.working);
    app.tabs[index].archives.get_mut(&command_id).unwrap().push(entry(3, json!({"type":"user"})));
    assert!(!app.top_tab_status(index).working, "Loading a user message cannot restart a failed execution");
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state=CommandState::Accepted;
    assert!(app.top_tab_status(index).working);

    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.clear();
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
    let direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false, reference: None, release_agent: false,
        id: CommandId::new(), project_id: s.projects[0].id, state: DirectState::Open, created_unix_ms: 1,
        stream_id: Some(command.stream_id), selection: None, root_command_id: Some(command.id),
        current_command_id: Some(command.id), preparation_failed: false };
    let runner = command.runner_id;
    s.session_states.insert(command.id, factory_protocol::interactive::InteractiveState::Working);
    s.runner_names.insert(runner, "Windows".into());
    s.runners.iter_mut().find(|r| r.id == runner).unwrap().connection = ConnectionState::Unreachable;
    let waiting = status(s, &direct, true, false, false);
    assert_eq!((waiting.label.as_deref(), waiting.color, waiting.working),
        (Some(format!("{}: Windows", crate::tr!("Wartet auf Runner-Rückmeldung")).as_str()), AMBER, false));
    let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    question.command_id = s.commands[0].id;
    question.state = QuestionState::Pending;
    question.external.kind = QuestionKind::Permission;
    question.external.payload = serde_json::json!({});
    s.questions.push(question);
    s.session_states.insert(s.commands[0].id, factory_protocol::interactive::InteractiveState::NeedsInput);
    let approval = status(s, &direct, true, false, false);
    assert_eq!((approval.label.as_deref(), approval.color, approval.working),
        (Some(crate::tr!("Freigabe erforderlich")), PURPLE, false));
    s.questions[0].external.kind = QuestionKind::Form;
    assert_eq!(status(s, &direct, true, false, false).label.as_deref(),
        Some(crate::tr!("Deine Antwort erforderlich")));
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
        follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: true, reference: None, release_agent: false,
        id: CommandId::new(), project_id: s.projects[0].id, state: DirectState::Open,
        created_unix_ms: 1, stream_id: Some(command.stream_id), selection: None,
        root_command_id: Some(command.id), current_command_id: Some(command.id), preparation_failed: false,
    };
    let attention = status(s, &direct, true, false, true);
    assert_eq!(attention.label.as_deref(), Some(crate::tr!("Bereit")));
    assert_eq!(attention.glyph, egui_phosphor::regular::CHAT_CIRCLE_TEXT);
    assert_eq!(attention.color, crate::app::PURPLE);
    assert!(!status(s, &direct, true, false, true).working);
    direct.decision_pending = false;
    assert_eq!(status(s, &direct, true, false, true).label.as_deref(), Some(crate::tr!("Fertig")));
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
        follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: true, reference: None, release_agent: false,
        id: CommandId::new(), project_id: app.settings.project.unwrap(), state: DirectState::Open,
        created_unix_ms: 1, stream_id: None, selection: None,
        root_command_id: None, current_command_id: None, preparation_failed: false,
    };
    let key = (app.server.clone(), direct.id, "answer".to_owned());
    let ctx = egui::Context::default();
    for _ in 0..2 {
        let mut draw = |events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui|
                action_link(ui, &mut app, &direct, "answer", Action::FollowUp, "Brief"));
        });
        let frame = draw(vec![]);
        let pos = frame.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == Action::FollowUp.label() =>
                Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        }).expect("available follow-up link");
        let click = |pressed| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        draw(vec![egui::Event::PointerMoved(pos), click(true)]);
        draw(vec![click(false)]);
        assert!(matches!(app.dialog, Some(Dialog::Task(ref task)) if task.direct_action.as_ref() == Some(&key)));
        assert!(!app.settings.executed_direct_actions.contains(&key));
        assert!(app.settings.pending.is_empty());
        assert!(app.settings.pending_direct_actions.is_empty());
        app.dialog = None;
        app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    }
}

#[test]
fn executed_action_stays_disabled_after_settings_reload() {
    let mut app = crate::tests::fixture();
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: true, reference: None, release_agent: false,
        id: CommandId::new(), project_id: app.settings.project.unwrap(), state: DirectState::Open,
        created_unix_ms: 1, stream_id: None, selection: None,
        root_command_id: None, current_command_id: None, preparation_failed: false,
    };
    let key = (app.server.clone(), direct.id, "answer".to_owned());
    app.settings.executed_direct_actions.insert(key.clone());
    app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    assert!(app.settings.executed_direct_actions.contains(&key));
    let ctx = egui::Context::default();
    let mut draw = |events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui|
            action_link(ui, &mut app, &direct, "answer", Action::FollowUp, "Brief"));
    });
    let frame = draw(vec![]);
    let pos = frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text().contains(crate::tr!("[ausgeführt]")) =>
            Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    }).expect("executed action label");
    let click = |pressed| egui::Event::PointerButton {
        pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
    };
    draw(vec![egui::Event::PointerMoved(pos), click(true)]);
    let clicked = draw(vec![click(false)]);
    assert!(app.dialog.is_none());
    assert!(!clicked.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
}

#[test]
fn a_completed_direct_answer_can_open_an_editable_follow_up_without_a_request() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let direct = CommandId::new();
    let brief = "Suche verbessern\n\nErgebnisliste nach Datum sortieren.";
    let link = "[Folge-Intent erstellen](yoloforge://direct/follow-up)";
    let reply = |role: &str, finish: &str, body: &str| json!({
        "type":role, "finish":finish, "content":[{"type":"text", "text":body}]
    });
    let text = format!("{brief}\n\n{link}");
    let value = reply("assistant", "stop", &text);
    let (_, action, prefill) = crate::conversation::direct_action(&value).unwrap();
    assert_eq!(action, Action::FollowUp);
    assert_eq!(prefill, brief);
    assert!(crate::conversation::direct_action(&reply("user", "stop", &text)).is_none());
    assert!(crate::conversation::direct_action(&reply("assistant", "tool-calls", &text)).is_none());
    assert!(suggestion(&format!("```md\n{brief}\n\n{link}")).is_none());
    assert!(suggestion(&format!("{brief}\n{link}")).is_none());
    assert_eq!(suggestion("Bereit.\n\n[Release anlegen](yoloforge://direct/release)"), Some((Action::Release, "Bereit.")));
    open_follow_up(&mut app, direct, project, None, prefill.into());
    assert!(matches!(app.dialog, Some(Dialog::Task(ref task)) if task.draft.prompt == brief
        && task.draft.project == project && task.direct_conversion == Some((direct, None, false))
        && task.draft.include_project_knowledge));
    assert!(app.in_flight.is_empty());
    assert!(app.settings.pending.is_empty());
}

#[test]
fn legacy_directs_indicator_prioritizes_input_in_the_selected_project() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    let command = &mut s.commands[0];
    command.agent_spec.as_mut().unwrap().role = ROLE.into();
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let manual = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false,
        reference: None,
        release_agent: false,
        id: CommandId::new(), project_id: project, state: DirectState::Open,
        created_unix_ms: 1, stream_id: Some(command.stream_id), selection: None,
        root_command_id: Some(command.id), current_command_id: Some(command.id), preparation_failed: false,
    };
    s.directs.extend([
        manual.clone(),
        Direct { id: CommandId::new(), state: DirectState::Archived, current_command_id: None, ..manual.clone() },
        Direct { id: CommandId::new(), project_id: ProjectId::new(), current_command_id: None, ..manual.clone() },
        Direct { id: CommandId::new(), release_agent: true, current_command_id: None, ..manual.clone() },
    ]);
    let indicator = |s: &Snapshot| navigation_indicator(s, project, true, None);
    assert!(matches!(indicator(s), Some(design::RowIndicator::Activity(BLUE, _))));
    assert!(navigation_badges(s, project, true, None).is_empty());
    s.directs.push(Direct { id: CommandId::new(), current_command_id: None, ..manual });
    assert!(matches!(indicator(s), Some(design::RowIndicator::Activity(BLUE, _))),
        "An idle chat must not mask another chat's work");
    s.directs.pop();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
    assert!(matches!(indicator(s), Some(design::RowIndicator::Status(_, PURPLE, _))));
    let mut other = s.commands[0].clone();
    other.id = CommandId::new();
    other.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.directs.push(Direct { id: CommandId::new(), current_command_id: Some(other.id), ..s.directs[0].clone() });
    s.commands.push(other);
    assert!(matches!(indicator(s), Some(design::RowIndicator::Activity(PURPLE, _))));
    s.directs.pop();
    s.commands.pop();
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    assert!(indicator(s).is_none());
    assert_eq!(navigation_badges(s, project, true, None), vec![(1, MUTED)]);
    assert!(navigation_indicator(s, project, false, None).is_none());
    s.directs.clear();
    assert!(navigation_badges(s, project, true, None).is_empty());
}

#[test]
fn indexed_chat_badge_uses_project_total_and_hides_zero_or_missing_totals() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.server_capabilities.push(desktop_reads::CAPABILITY.into());
    let mut counts = NavigationCounts {
        project_id: project, directs_attention: Some(DirectsAttention::Idle),
        directs_open: Some(42), ..Default::default()
    };
    assert_eq!(navigation_badges(s, project, true, Some(&counts)), vec![(42, MUTED)]);
    assert!(navigation_badges(s, ProjectId::new(), true, Some(&counts)).is_empty());
    for attention in [DirectsAttention::Working, DirectsAttention::NeedsInput, DirectsAttention::WorkingNeedsInput] {
        counts.directs_attention = Some(attention);
        assert!(navigation_badges(s, project, true, Some(&counts)).is_empty());
    }
    counts.directs_attention = Some(DirectsAttention::Idle);
    for total in [Some(0), None] {
        counts.directs_open = total;
        assert!(navigation_badges(s, project, true, Some(&counts)).is_empty());
    }
}

#[test]
fn directs_list_excludes_intent_work_and_plus_opens_the_confirmed_direct() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let worker = snapshot.commands[0].session_root();
    snapshot.server_capabilities.push(CAPABILITY.into());
    let manual = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false,
        reference: None,
        release_agent: false,
        id: CommandId::new(), project_id: project, state: DirectState::Open,
        created_unix_ms: 1, stream_id: None, selection: None,
        root_command_id: None, current_command_id: None, preparation_failed: false,
    };
    let archived = Direct { id: CommandId::new(), state: DirectState::Archived, ..manual.clone() };
    snapshot.directs.extend([manual.clone(), archived.clone(),
        Direct { id: CommandId::new(), project_id: ProjectId::new(), ..manual.clone() }]);
    app.set_page(Page::Sessions);
    crate::i18n::set_language(crate::i18n::Language::German);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0))),
        events,
        ..Default::default()
    }, |ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); });
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let mut text = Vec::new();
    for shape in draw(&mut app, vec![]).shapes {
        crate::tests::shape_text(&shape.shape, &mut text);
    }
    assert!(!text.iter().any(|line| line == "+ Chat"), "{text:?}");
    assert!(text.iter().any(|line| line == "Chats durchsuchen..."), "{text:?}");
    let rect = |name, id| ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((name, id))));
    assert!(rect("test-session-row-open", worker).is_none());
    assert!(rect("test-manual-session-card", manual.id).is_some());
    assert!(rect("test-manual-session-card", archived.id).is_none());
    let add = || ctx.data_mut(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-list-header-add", Page::Sessions)))).unwrap();
    assert!(add().1);
    let _ = draw(&mut app, crate::tests::click_events(add().0.center()));
    let request = app.settings.pending.iter().find(|r| r.path == "/v1/directs").unwrap();
    assert_eq!(request.body["project_id"], json!(project));
    let request_id = request.id;
    let _ = draw(&mut app, vec![]);
    assert!(!add().1);
    // Scoped reads can omit the current command. Both lifecycle buttons
    // must still reach their confirmation and the server-side guard.
    let created = Direct { id: CommandId::new(), current_command_id: Some(CommandId::new()), ..manual };
    app.backend.emit_for_test(crate::backend::Event::Request(request_id, Ok(json!(created))));
    app.receive();
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(created.id));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let trash_center = || ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-trash"))).unwrap().center();
    let archive_button = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-direct-archive"))).unwrap();
    assert_ne!(trash_center(), archive_button().0.center());
    assert!(!archive_button().1);
    let label = crate::tr!("Chat löschen");
    let reason = crate::tr!("Funktion deaktiviert: Serverversion inkompatibel");
    let text = crate::tests::hover_frame_text(&ctx, trash_center(), |events| draw(&mut app, events));
    assert_eq!(text.iter().filter(|line| line.as_str() == reason).count(), 1, "{text:?}");
    assert!(!text.iter().any(|line| line == label), "{text:?}");
    let _ = draw(&mut app, crate::tests::click_events(trash_center()));
    assert!(app.dialog.is_none());

    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.extend([DELETE_CAPABILITY.into(), ARCHIVE_CAPABILITY.into()]);
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    assert!(archive_button().1);
    let _ = draw(&mut app, crate::tests::click_events(archive_button().0.center()));
    let path = format!("/v1/directs/{}/archive", created.id);
    assert!(matches!(app.dialog,Some(Dialog::Form(ref form)) if form.path == path));
    assert!(!app.settings.pending.iter().any(|r| r.path == path));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let confirm = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-archive-confirm"))).unwrap();
    let _ = draw(&mut app, crate::tests::click_events(confirm.center()));
    let request = app.settings.pending.iter().find(|r| r.path == path).unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.body["archived"], json!(true));
    let request_id = request.id;
    let created = Direct { state: DirectState::Archived, ..created };
    app.backend.emit_for_test(crate::backend::Event::Request(request_id, Ok(json!(created))));
    app.receive();
    assert_eq!(app.snapshot.as_ref().unwrap().directs.iter().find(|d| d.id == created.id).unwrap().state, DirectState::Archived);
    assert!(app.tabs.iter().all(|tab| tab.direct_id != Some(created.id)));
    assert_eq!(app.active_tab, 0);
    app.open_direct(&created);
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(created.id));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let text = crate::tests::hover_frame_text(&ctx, trash_center(), |events| draw(&mut app, events));
    assert_eq!(text.iter().filter(|line| line.as_str() == label).count(), 1, "{text:?}");
    assert!(!text.iter().any(|line| line == reason), "{text:?}");
    let _ = draw(&mut app, crate::tests::click_events(trash_center()));
    assert!(matches!(app.dialog,Some(Dialog::Form(ref form)) if form.method == "DELETE"));
    assert!(!app.settings.pending.iter().any(|r| r.method == "DELETE"));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let confirm = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-delete-confirm"))).unwrap();
    let _ = draw(&mut app, crate::tests::click_events(confirm.center()));
    let deletion = app.settings.pending.iter().find(|r| r.method == "DELETE").unwrap();
    assert_eq!(deletion.path, format!("/v1/directs/{}", created.id));
    let first_key = deletion.body["request_id"].clone();
    let deletion = deletion.id;
    let reason = "Warte, bis der laufende OpenCode-Turn beendet ist.";
    app.backend.emit_for_test(crate::backend::Event::Request(deletion, Err(crate::backend::Failure {
        message: reason.into(), uncertain: false,
    })));
    app.receive();
    assert!(app.notices.iter().any(|notice| notice.0 == reason && notice.2 == crate::app::ToastKind::Error));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    assert!(matches!(app.dialog, Some(Dialog::Form(ref form)) if form.request.is_none()));
    let confirm = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-delete-confirm"))).unwrap();
    let _ = draw(&mut app, crate::tests::click_events(confirm.center()));
    let retry = app.settings.pending.iter().find(|r| r.method == "DELETE").unwrap();
    assert_ne!(retry.body["request_id"], first_key);
    let deletion = retry.id;
    app.backend.emit_for_test(crate::backend::Event::Request(deletion, Ok(json!(created))));
    app.receive();
    assert!(app.tabs.iter().all(|tab| tab.direct_id != Some(created.id)));
    assert!(app.snapshot.as_ref().unwrap().directs.iter().all(|direct| direct.id != created.id));
    app.sessions_closed = true;
    let _ = draw(&mut app, vec![]);
    assert!(rect("test-manual-session-card", archived.id).is_some());
}

#[test]
fn navigation_plus_buttons_use_primary_fill_and_hover_above_the_row() {
    use crate::design::{primary_action_fill, primary_action_hover_fill, HOVER_FILL};

    let mut app = crate::tests::fixture();
    app.online = true;
    app.set_page(Page::Tasks);
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(CAPABILITY.into());
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = draw(&mut app, vec![]);
    let idle = draw(&mut app, vec![]);
    // The sidebar scrollbar can still change the row width between frames.
    // Match each output against the geometry recorded while drawing it.
    let geometry = || ctx.data(|d| (
        d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", Page::Sessions))).unwrap(),
        d.get_temp::<egui::Rect>(egui::Id::new(("test-navigation-action", crate::tr!("+ Chat")))).unwrap(),
    ));
    let has_fill = |output: &egui::FullOutput, rect: egui::Rect, fill| {
        output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.fill == fill && r.rect.center().distance(rect.center()) < 1.0))
    };

    let (row, plus) = geometry();
    let intent_plus = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-navigation-action", crate::tr!("+ Intent"))))).unwrap();
    assert!(row.contains_rect(plus));
    assert!(has_fill(&idle, plus, primary_action_fill()));
    assert!(has_fill(&idle, intent_plus, primary_action_fill()));
    assert!(!has_fill(&idle, row, HOVER_FILL));
    assert!(!has_fill(&idle, plus, primary_action_hover_fill()));
    let row_hover = draw(&mut app, vec![egui::Event::PointerMoved(row.center())]);
    let (row, plus) = geometry();
    assert!(has_fill(&row_hover, row, HOVER_FILL));
    assert!(has_fill(&row_hover, plus, primary_action_fill()));
    let plus_hover = draw(&mut app, vec![egui::Event::PointerMoved(plus.center())]);
    let (row, plus) = geometry();
    assert!(has_fill(&plus_hover, row, HOVER_FILL));
    let hover = primary_action_hover_fill();
    let idle = primary_action_fill();
    assert!(has_fill(&plus_hover, plus, hover));
    assert!(hover.r() > idle.r() && hover.g() > idle.g() && hover.b() > idle.b());
}
