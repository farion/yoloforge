#[test]
fn intent_prompt_delivery_sends_attachments_once_at_the_next_model_step() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project = snapshot.projects[0].id;
    let command = &mut snapshot.commands[0];
    command.workspace_spec = Some(WorkspaceSpec {
        project_id: project,
        branch: "factory/test".into(),
        base_branch: "main".into(),
        target_git: None,
        checkpoint: None,
        setup: Some(ProjectSetup {
            repository_source: "factory:managed".into(),
            repository_path: String::new(),
            runner_id: command.runner_id,
            service_registration: String::new(),
            harness: None,
        }),
    });
    let root = command.session_root();
    command.agent_spec.as_mut().unwrap().factory_handoff = true;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    snapshot.questions.clear();
    snapshot.server_capabilities.extend([
        SESSION_CHAT_CAPABILITY.into(),
        SESSION_PROMPT_QUEUE_CAPABILITY.into(),
        SESSION_PROMPT_DELIVERY_CAPABILITY.into(),
    ]);
    snapshot.runners[0].capabilities.extend([
        SESSION_PROMPT_QUEUE_CAPABILITY.into(),
        SESSION_PROMPT_DELIVERY_CAPABILITY.into(),
    ]);
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1360., 900.), events);
    for (index, expected) in [
        "steer",
        "interrupt",
        "steer",
        "steer",
        "steer",
        "interrupt",
        "steer",
    ]
    .into_iter()
    .enumerate()
    {
        let _ = draw(&mut app, vec![]);
        let composer = app.session_prompts.get_mut(&root).unwrap();
        composer.draft.prompt = format!("Follow-up {index}");
        composer.draft.files =
            vec![PromptFile::from_bytes("notes.txt".into(), b"attached text").unwrap()];
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        composer.draft.images =
            vec![PromptImage::from_bytes("screenshot.png".into(), png.get_ref()).unwrap()];
        let _ = draw(&mut app, vec![]);
        let editor: egui::Rect = ctx
            .data(|d| d.get_temp(egui::Id::new("test-task-prompt")))
            .unwrap();
        let panel: egui::Rect = ctx
            .data(|d| d.get_temp(egui::Id::new(("test-session-prompt-panel", root))))
            .unwrap();
        let _ = draw(&mut app, click_events(editor.intersect(panel).center()));
        if matches!(index, 3 | 5 | 7) {
            let menu: egui::Rect = ctx
                .data(|d| d.get_temp(egui::Id::new("test-session-delivery-menu")))
                .unwrap();
            let _ = draw(&mut app, click_events(menu.center()));
            let _ = draw(&mut app, vec![]);
            let mode = match expected {
                "steer" => PromptDelivery::Steer,
                "interrupt" => PromptDelivery::Interrupt,
                _ => PromptDelivery::Queue,
            };
            let choice: egui::Rect = ctx
                .data(|d| d.get_temp(egui::Id::new(("test-session-delivery-choice", mode as u8))))
                .unwrap();
            let _ = draw(&mut app, click_events(choice.center()));
        } else if matches!(index, 0 | 1) {
            let _ = draw(
                &mut app,
                enter_events(if index == 0 {
                    egui::Modifiers::CTRL
                } else {
                    egui::Modifiers::CTRL | egui::Modifiers::ALT
                }),
            );
        } else {
            let send: egui::Rect = ctx
                .data(|d| d.get_temp(egui::Id::new(("test-session-prompt-submit", root))))
                .unwrap();
            let _ = draw(&mut app, click_events(send.center()));
        }
        assert_eq!(
            app.settings.pending.len(),
            1,
            "One action must create exactly one submission"
        );
        let request = app.settings.pending[0].clone();
        assert_eq!(request.body["delivery"], expected);
        assert_eq!(request.body["files"][0]["name"], "notes.txt");
        assert_eq!(request.body["images"][0]["name"], "screenshot.png");
        assert_eq!(request.body["prompt"], format!("Follow-up {index}"));
        let request_id = serde_json::from_value(request.body["request_id"].clone()).unwrap();
        app.backend.emit_for_test(crate::backend::Event::Request(
            request.id,
            Ok(json!(QueuedPromptReceipt {
                request_id,
                root,
                command_id: root,
                continuation: false,
            })),
        ));
        app.receive();
        assert!(
            !app.snapshot
                .as_ref()
                .unwrap()
                .manual_sessions
                .contains(&root),
            "A native follow-up must not transfer the Intent to manual ownership"
        );
        let _ = draw(&mut app, vec![]);
        assert!(app.settings.pending.is_empty());
    }
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    snapshot.manual_sessions.push(root);
    let _ = draw(&mut app, vec![]);
    app.session_prompts.get_mut(&root).unwrap().draft.prompt = "Idle follow-up".into();
    let _ = draw(&mut app, vec![]);
    let editor: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new("test-task-prompt")))
        .unwrap();
    let panel: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new(("test-session-prompt-panel", root))))
        .unwrap();
    let _ = draw(&mut app, click_events(editor.intersect(panel).center()));
    let _ = draw(
        &mut app,
        enter_events(egui::Modifiers::CTRL | egui::Modifiers::ALT),
    );
    assert!(
        app.settings.pending.is_empty(),
        "Delivery actions are only offered for the running implementer"
    );
    assert_eq!(app.session_prompts[&root].draft.prompt, "Idle follow-up");
}

#[test]
fn terminal_prompt_deliveries_never_reappear_as_pending_after_history_window_changes() {
    let mut app = fixture();
    let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
    app.open_session(app.settings.project.unwrap(), root);
    let requests: Vec<_> = (0..3).map(|_| RequestId::new()).collect();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries = requests
        .iter()
        .enumerate()
        .map(|(index, &request_id)| PromptDeliveryState {
            sequence: index as u64 + 1,
            prompt: "weiter".into(),
            attachments: vec![],
            command_id: root,
            prompt_request_id: request_id,
            operation_id: request_id,
            requested: PromptDelivery::Queue,
            actual: "queue".into(),
            pending: false,
            error: None,
            interrupt_dispatched: false,
        })
        .collect();
    assert_eq!(
        app.submitted_session_prompts(0).len(),
        3,
        "Restore genuinely queued input after restart"
    );
    for state in &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries {
        state.actual = "delivered".into();
    }
    assert!(
        app.submitted_session_prompts(0).is_empty(),
        "Native consumption ends provisional inbox display even before history arrives"
    );
    let native: Vec<_>=requests.iter().enumerate().map(|(index,&request)|Arc::new(ArchivedMessage {
        sequence:index as u64+1,sample_revision:1,captured_unix_ms:1,
        message:json!({"id":queued_prompt_message_id(request),"type":"user","text":"weiter"}),
    })).collect();
    app.tabs[0].archives.insert(root, native.clone());
    assert!(app.submitted_session_prompts(0).is_empty());
    assert_eq!(app.tabs[0].archives[&root].len(), 3);
    assert!(
        app.tabs[0].archives[&root]
            .iter()
            .zip(&native)
            .all(|(a, b)| Arc::ptr_eq(a, b)),
        "Keep all real messages unchanged, including identical prompt texts"
    );
    app.tabs[0].archives.clear();
    assert!(
        app.submitted_session_prompts(0).is_empty(),
        "Selecting a newer history window must not resurrect consumed input"
    );
    app.tabs.clear();
    app.open_session(app.settings.project.unwrap(), root);
    assert!(
        app.submitted_session_prompts(0).is_empty(),
        "Reopening must use delivery facts, not a local tombstone"
    );
}

#[test]
fn terminal_prompt_delivery_retires_local_receipts_and_unacknowledged_requests() {
    for actual in ["delivered", "cancelled"] {
        let mut app = fixture();
        let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
        app.open_session(app.settings.project.unwrap(), root);
        let request_id = RequestId::new();
        let request = app.write(
            "Session prompten",
            "POST",
            format!("/v1/commands/{root}/queued-prompt"),
            json!({"request_id":request_id,"prompt":"weiter"}),
        );
        assert_eq!(app.submitted_session_prompts(0).len(), 1);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries =
            vec![PromptDeliveryState {
                sequence: 1,
                prompt: "weiter".into(),
                attachments: vec![],
                command_id: root,
                prompt_request_id: request_id,
                operation_id: RequestId::new(),
                requested: PromptDelivery::Cancel,
                actual: actual.into(),
                pending: true,
                error: Some("Action receipt delayed".into()),
                interrupt_dispatched: false,
            }];
        assert!(
            app.submitted_session_prompts(0).is_empty(),
            "A delayed HTTP receipt cannot undo {actual}"
        );
        assert_eq!(
            app.settings.pending.len(),
            1,
            "Rendering must not mutate the request outbox"
        );
        app.backend.emit_for_test(crate::backend::Event::Request(
            request,
            Ok(json!(QueuedPromptReceipt {
                request_id,
                root,
                command_id: root,
                continuation: false,
            })),
        ));
        app.receive();
        assert!(
            app.submitted_session_prompts(0).is_empty(),
            "A late receipt must not recreate consumed input"
        );
        assert!(
            app.queued_session_prompts.is_empty(),
            "Retire the optimistic receipt as well as restored entries"
        );
    }
}

#[test]
fn prompt_delivery_restarts_restore_waiting_input_and_withdrawal_never_removes_history() {
    let mut app = fixture();
    let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
    let request_id = RequestId::new();
    let id = queued_prompt_message_id(request_id);
    let state = PromptDeliveryState {
        sequence: 7,
        prompt: "durable follow-up".into(),
        attachments: vec!["notes.txt".into()],
        command_id: root,
        prompt_request_id: request_id,
        operation_id: RequestId::new(),
        requested: PromptDelivery::Steer,
        actual: "steer".into(),
        pending: false,
        error: None,
        interrupt_dispatched: false,
    };
    Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries = vec![state];
    app.open_session(app.settings.project.unwrap(), root);
    assert!(
        app.queued_session_prompts.is_empty(),
        "No client-local request cache is needed after restart"
    );
    let restored = app.submitted_session_prompts(0);
    assert_eq!(restored.len(), 1);
    let prompt = &restored.values().next().unwrap().0;
    assert_eq!(prompt.native_message_id.as_deref(), Some(id.as_str()));
    assert_eq!(prompt.steering, Some((root, request_id)));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries[0].actual = "cancelled".into();
    assert!(app.submitted_session_prompts(0).is_empty());
    app.tabs[0].archives.insert(
        root,
        vec![Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id":id,"type":"user","text":"durable follow-up"}),
        })],
    );
    Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries[0].actual = "delivered".into();
    assert!(app.submitted_session_prompts(0).is_empty());
    assert_eq!(
        app.tabs[0].archives[&root].len(),
        1,
        "Consumed messages remain visible in native history"
    );
}

#[test]
fn queued_session_prompt_is_rendered_in_the_transcript_before_archive_arrives() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .questions
        .clear();
    app.online = true;
    let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
    let project = app.settings.project.unwrap();
    app.open_session(project, root);
    let prompt = "Direkter Eintrag im Verlauf";
    app.write(
        "Session prompten",
        "POST",
        format!("/v1/commands/{root}/prompt"),
        json!(PromptSession {
            request_id: RequestId::new(),
            prompt: prompt.into(),
            images: vec![],
            files: vec![],
        }),
    );
    complete_session_archive_reads(&mut app);
    let mut drawn = Vec::new();
    for _ in 0..3 {
        let out = shell_frame(&mut app, egui::vec2(1360.0, 900.0), vec![]);
        drawn = frame_text(&out);
    }
    assert_eq!(
        drawn.iter().filter(|text| text.as_str() == prompt).count(),
        1
    );
}

#[test]
fn session_prompt_appears_on_submit_and_is_replaced_by_its_archived_message() {
    use crate::{
        app::BLUE,
        backend::{ArchiveRead, Event},
    };
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .questions
        .clear();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.manual_sessions.push(root);
    snapshot.commands[0].state = CommandState::Succeeded;
    let snapshot = app.snapshot.clone().unwrap();
    let project = app.settings.project.unwrap();
    app.open_intent_execution(project, root, root);
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        let output = shell_frame(app, egui::vec2(1360.0, 900.0), events);
        let mut text = vec![];
        let mut markers = vec![];
        let composer = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-panel", root))))
            .unwrap();
        for shape in output.shapes {
            shape_text(&shape.shape, &mut text);
            if let egui::Shape::Vec(shapes) = shape.shape {
                if let [egui::Shape::Rect(background), egui::Shape::Rect(marker)] =
                    shapes.as_slice()
                {
                    if marker.rect.width() == 6.0
                        && marker.rect.left_top() == background.rect.left_top()
                        && marker.rect.height() == background.rect.height()
                        && !composer.contains(marker.rect.center())
                    {
                        markers.push(marker.fill);
                    }
                }
            }
        }
        (text, markers)
    };
    let _ = render(&mut app, vec![]);
    let prompt = "Bitte sofort im Verlauf anzeigen.";
    app.session_prompts.get_mut(&root).unwrap().draft.prompt = prompt.into();
    app.session_prompts.get_mut(&root).unwrap().draft.files =
        vec![PromptFile::from_bytes("note.txt".into(), b"keep this attachment").unwrap()];
    for _ in 0..3 {
        let _ = render(&mut app, vec![]);
    }
    let editor_id = ctx
        .data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
        .unwrap();
    ctx.memory_mut(|m| m.request_focus(editor_id));
    let (text, markers) = render(&mut app, enter_events(egui::Modifiers::NONE));
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(markers, [crate::conversation::PENDING_PROMPT_MARKER]);
    assert!(!text
        .iter()
        .any(|line| line == crate::tr!("Wird gesendet …")));
    assert!(text.iter().any(|line| line == prompt), "{text:?}");
    assert!(app.tabs[0].selected_execution.is_none());

    let turn = manual_command_receipt(&snapshot.commands[0], prompt);
    let command = turn.id;
    let request = app.settings.pending[0].id;
    let original_body = app.settings.pending[0].body.clone();
    let notices = app.notices.len();
    app.backend.emit_for_test(Event::Request(
        request,
        Err(crate::backend::Failure {
            message: "Network timeout".into(),
            uncertain: true,
        }),
    ));
    app.receive();
    let (text, markers) = render(&mut app, vec![]);
    assert_eq!(markers, [crate::conversation::PENDING_PROMPT_MARKER]);
    assert!(!text
        .iter()
        .any(|line| line == crate::tr!("Die App gleicht die Zustellung automatisch ab.")));
    assert_eq!(
        app.notices.len(),
        notices,
        "Automatic delivery recovery must not show an error toast"
    );
    assert!(app.gui_log.iter().any(|(_, severity, message)| *severity
        == crate::diagnostics::Severity::Warn
        && message == "Network timeout"));
    assert!(app.delivery_waiting(request));
    assert_eq!(app.settings.pending[0].id, request);
    assert_eq!(app.settings.pending[0].body, original_body);
    assert_eq!(app.session_prompts[&root].draft.prompt, prompt);
    assert_eq!(app.session_prompts[&root].draft.files[0].name, "note.txt");
    app.backend.emit_for_test(Event::Request(
        request,
        Err(crate::backend::Failure {
            message: "Network timeout again".into(),
            uncertain: true,
        }),
    ));
    app.receive();
    assert_eq!(app.session_prompts[&root].request, Some(request));
    assert_eq!(
        app.notices.len(),
        notices,
        "Delivery retries must remain silent"
    );
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].id, request);
    assert_eq!(app.settings.pending[0].body, original_body);
    assert!(app.delivery_waiting(request));
    app.backend
        .emit_for_test(Event::Request(request, Ok(json!(turn))));
    app.receive();
    let (text, markers) = render(&mut app, vec![]);
    assert_eq!(markers, [crate::conversation::PENDING_PROMPT_MARKER]);
    assert!(text.iter().any(|line| line == prompt), "{text:?}");
    assert!(app.session_prompts[&root].draft.prompt.is_empty());
    assert_eq!(app.notices.len(), notices);
    assert!(!app.delivery_waiting(request));

    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .commands
        .iter_mut()
        .find(|cmd| cmd.id == command)
        .unwrap()
        .state = CommandState::Succeeded;
    app.tabs[0]
        .loading
        .insert(command, (999, ArchiveRead::Latest));
    app.backend.emit_for_test(Event::Archive(
        command,
        999,
        ArchiveRead::Latest,
        Ok(Box::new(ArchiveWindow {
            status: None,
            next_after: 1,
            next_before: None,
            latest_sequence: 1,
            more_newer: false,
            positions: Default::default(),
            entries: vec![ArchivedMessage {
                sequence: 1,
                sample_revision: 1,
                captured_unix_ms: 1,
                message: json!({"id":agent_message_id(command),"type":"user","text":prompt}),
            }],
        })),
    ));
    app.receive();
    let (text, markers) = render(&mut app, vec![]);
    assert_eq!(markers, [BLUE]);
    assert_eq!(
        text.iter().filter(|line| line.as_str() == prompt).count(),
        1,
        "{text:?}"
    );
    assert!(app.queued_session_prompts.is_empty());

    app.session_prompts.get_mut(&root).unwrap().draft.prompt = "Nicht angenommener Prompt".into();
    let _ = render(&mut app, vec![]);
    let button: egui::Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("test-session-prompt-submit", root))))
        .unwrap();
    let _ = render(&mut app, click_events(button.center()));
    let request = app.settings.pending[0].id;
    app.backend.emit_for_test(Event::Request(
        request,
        Err(crate::backend::Failure {
            message: "Request rejected".into(),
            uncertain: false,
        }),
    ));
    app.receive();
    assert!(app.session_prompts[&root].request.is_none());
    assert_eq!(
        app.session_prompts[&root].draft.prompt,
        "Nicht angenommener Prompt"
    );
    app.responses.remove(&request);
    let (text, markers) = render(&mut app, vec![]);
    assert!(app.submitted_session_prompts(0).is_empty());
    assert_eq!(markers, [BLUE]);
    assert!(!text.iter().any(|line| line == crate::tr!("Fehlgeschlagen")));
    assert_eq!(
        app.notices.len(),
        notices + 1,
        "Only a definitive rejection produces an error toast"
    );
    assert_eq!(app.notices.last().unwrap().2, crate::app::ToastKind::Error);
    assert_eq!(
        app.notices.last().unwrap().0,
        crate::tr!("Session-Prompt nicht gesendet: {}", "Request rejected")
    );
    assert!(app
        .action_errors
        .last()
        .unwrap()
        .1
        .contains("Request rejected"));
    assert_eq!(
        app.session_prompts[&root].draft.prompt,
        "Nicht angenommener Prompt"
    );
}

#[test]
fn settled_manual_prompts_remain_in_history_after_later_turns_and_gui_restart() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        let root = s.commands[0].id;
        s.commands[0].state = CommandState::Succeeded;
        let mut failed = manual_command_receipt(&s.commands[0], "los");
        failed.created_unix_ms = 20;
        failed.state = CommandState::Failed;
        let mut completed = manual_command_receipt(&failed, "los");
        completed.created_unix_ms = 30;
        completed.state = CommandState::Succeeded;
        completed.agent_progress = None;
        completed.agent_spec.as_mut().unwrap().factory_handoff = true;
        s.tickets[0].execution_command = Some(completed.id);
        s.commands.extend([failed.clone(), completed.clone()]);
        let answer = Arc::new(ArchivedMessage {
            sequence: 20,
            sample_revision: 1,
            captured_unix_ms: 40,
            message: json!({"id":"msg_answer","type":"assistant","text":"Erledigt","finish":"stop","time":{"created":40}}),
        });
        // A newly opened GUI has no optimistic submission map. The latest
        // archive window can contain only the answer, not the older user row.
        let mut entries = vec![(completed.id, answer.clone())];
        crate::conversation::restore_manual_prompt_history(&mut entries, s, root);
        assert_eq!(
            entries
                .iter()
                .map(|(command, _)| *command)
                .collect::<Vec<_>>(),
            [failed.id, completed.id, completed.id]
        );
        assert_eq!(
            entries
                .iter()
                .filter(|(_, row)| row.message["text"] == "los")
                .count(),
            2
        );
        assert_eq!(entries[0].1.message["factory_prompt_state"], "failed");
        crate::conversation::restore_manual_prompt_history(&mut entries, s, root);
        assert_eq!(entries.len(), 3, "Restoration must be idempotent");

        let native = Arc::new(ArchivedMessage {
            sequence: 10,
            sample_revision: 1,
            captured_unix_ms: 30,
            message: json!({"id":agent_message_id(completed.id),"type":"user",
                "text":format!("los\n{}", embedded_prompt!("implementer/factory-handoff.md")),"time":{"created":30}}),
        });
        entries.retain(|(_, row)| row.message["id"] != agent_message_id(completed.id));
        entries.push((completed.id, native.clone()));
        crate::conversation::restore_manual_prompt_history(&mut entries, s, root);
        let loaded: Vec<_> = entries
            .iter()
            .filter(|(_, row)| row.message["id"] == agent_message_id(completed.id))
            .collect();
        assert_eq!(loaded.len(), 1);
        assert!(
            loaded[0].1.message["factory_prompt_fallback"].is_null(),
            "The actual native message must replace, not duplicate, the saved request"
        );

        let snapshot = app.snapshot.clone();
        for native_loaded in [false, true] {
            let mut reopened = fixture();
            reopened.snapshot = snapshot.clone();
            let project = reopened.snapshot.as_ref().unwrap().projects[0].id;
            reopened.settings.project = Some(project);
            reopened.open_session(project, root);
            let mut archive = vec![answer.clone()];
            if native_loaded {
                archive.push(native.clone());
            }
            reopened.tabs[0].archives.insert(completed.id, archive);
            complete_session_archive_reads(&mut reopened);
            let ctx = reopened.backend.context().clone();
            let mut text = vec![];
            for _ in 0..3 {
                let output = ctx.run(frame_input(size, vec![]), |ctx| reopened.draw_shell(ctx));
                text = frame_text(&output);
            }
            let mut rows = crate::conversation::ordered_messages(
                reopened.tabs[0].archives.iter().flat_map(|(id, entries)| {
                    entries.iter().map(move |entry| (*id, entry.clone()))
                }),
                false,
                None,
            );
            crate::conversation::restore_manual_prompt_history(
                &mut rows,
                reopened.snapshot.as_ref().unwrap(),
                root,
            );
            assert_eq!(
                rows.iter()
                    .filter(|(_, entry)| entry.message["text"]
                        .as_str()
                        .is_some_and(|text| text == "los" || text.starts_with("los\n")))
                    .count(),
                2,
                "Both actual requests remain reachable, without stripping the native wrapper"
            );
            assert!(
                text.iter()
                    .any(|line| line == "los" || line.starts_with("los\n")),
                "{text:?}"
            );
            assert!(reopened.queued_session_prompts.is_empty());
        }
    }
}

#[test]
fn session_prompt_runner_failure_shows_one_toast_without_replaying_history() {
    use crate::backend::Event;
    for (summary, expected) in [
        (factory_protocol::releases::CONTINUATION_NOT_SENT, crate::tr!(
            "Der Folgeprompt wurde nicht gesendet.")),
        (WORKSPACE_IDENTITY_FAILURE, crate::tr!(
            "Worktree konnte nicht verifiziert werden. Der Prompt wurde nicht gesendet. Runner-Zuordnung und Worktree prüfen.")),
        ("Technical error with HTTP details", crate::tr!("Session-Prompt fehlgeschlagen. Details stehen im Log.")),
    ] {
        let mut app = fixture();
        let mut snapshot = app.snapshot.as_deref().unwrap().clone();
        snapshot.questions.clear();
        let mut turn = manual_command_receipt(&snapshot.commands[0], "los");
        turn.state = CommandState::Accepted;
        let id = turn.id;
        snapshot.commands.push(turn);
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        let notices = app.notices.len();
        let turn = snapshot.commands.iter_mut().find(|c| c.id == id).unwrap();
        turn.state = CommandState::Failed;
        let progress = AgentProgress {
            phase: AgentPhase::Failed, summary: summary.into(),
            session_id: String::new(), message_id: String::new(),
        };
        turn.agent_progress = Some(progress.clone());
        turn.result = Some(CommandOutput::Agent { agent: progress });
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert_eq!(app.notices.len(), notices + 1);
        assert_eq!(app.notices.last().unwrap().0, expected);
        assert!(app.action_errors.last().unwrap().1.contains(summary));
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert_eq!(app.notices.len(), notices + 1, "Repeated snapshots must not repeat the toast");

        let mut historical = fixture();
        historical.snapshot = None;
        let before = historical.notices.len();
        historical.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
        historical.receive();
        assert_eq!(historical.notices.len(), before, "Connecting must not replay old failures");
    }
}
