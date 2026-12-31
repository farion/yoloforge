#[test]
fn open_session_prompt_uses_the_task_editor_and_submits_a_manual_turn() {
    use sdl3::keyboard::{Keycode, Mod};
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .questions
        .clear();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.manual_sessions.push(root);
    snapshot.commands[0].state = CommandState::Succeeded;
    let snapshot = app.snapshot.clone().unwrap();
    let project = app.settings.project.unwrap();
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| shell_frame(app, egui::vec2(1360.0, 900.0), events);
    let _ = render(&mut app, vec![]);
    let output = render(&mut app, vec![]);
    let text = frame_text(&output);
    assert!(text.iter().any(|t| t == crate::tr!("Reinrufen")));
    assert!(!text
        .iter()
        .any(|t| t == "Implementer-Modell" || t == "MCPs" || t == "Zuordnung"));
    assert!(text.iter().any(|t| t == egui_phosphor::regular::PAPERCLIP));
    assert!(!text.iter().any(|t| t == egui_phosphor::regular::CLIPBOARD));
    let target = app.clipboard_image_target().unwrap();
    assert_eq!(target, app.session_prompts[&root].id);
    let editor_id = ctx
        .data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
        .unwrap();
    let tab_index = app.active_tab - 1;
    let prompt = format!(
        "Bitte direkt hier fortsetzen\n{}Letzte Anforderung.",
        "Details: ä, ö, ü.\n".repeat(3_000)
    );
    app.session_prompts.get_mut(&root).unwrap().draft.prompt = prompt.clone();
    let file = PromptFile::from_bytes("notes.txt".into(), b"Session attachment").unwrap();
    app.backend.emit_for_test(crate::backend::Event::Attachment(
        target,
        Ok(crate::backend::InputAttachment::File(file.clone())),
    ));
    app.receive();
    for _ in 0..3 {
        let _ = render(&mut app, vec![]);
    }
    assert!(ctx.memory(|m| m.has_focus(editor_id)));
    assert_eq!(app.session_prompts[&root].draft.files, vec![file.clone()]);
    assert_eq!(app.settings.session_prompts.len(), 1);
    let restored = crate::dialogs::TaskDialog::session(&app, project, root);
    assert_ne!(
        restored.id, target,
        "A restored draft without an outstanding send gets a fresh request identity"
    );
    assert_eq!(restored.draft.files, vec![file.clone()]);
    let submit: egui::Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("test-session-prompt-submit", root))))
        .unwrap();
    let panel: egui::Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("test-session-prompt-panel", root))))
        .unwrap();
    assert!(panel.contains_rect(submit));
    assert!((900.0 - panel.bottom()).abs() < 32.0);
    let editor: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new("test-task-prompt")))
        .unwrap();
    let visible_editor = editor.intersect(panel);
    assert!(visible_editor.is_positive());
    let _ = render(&mut app, click_events(visible_editor.center()));
    let _ = render(&mut app, enter_events(egui::Modifiers::SHIFT));
    assert!(app.settings.pending.is_empty());
    let prompt_with_newline = app.session_prompts[&root].draft.prompt.clone();
    assert_eq!(prompt_with_newline.len(), prompt.len() + 1);
    assert_eq!(
        prompt_with_newline.matches('\n').count(),
        prompt.matches('\n').count() + 1
    );
    let _ = render(
        &mut app,
        crate::native::enter_key_events(Keycode::KpEnter, Mod::NUMMOD, false),
    );
    assert_eq!(
        app.settings.pending.len(),
        1,
        "One Enter press must submit the prompt"
    );
    assert!(
        opencode_indicator(&ctx).1,
        "Start working before the prompt receipt"
    );
    let _ = render(&mut app, enter_events(egui::Modifiers::NONE));
    assert_eq!(
        app.settings.pending.len(),
        1,
        "Enter must not submit again while waiting"
    );
    let pending = app.settings.pending[0].clone();
    assert_eq!(pending.path, format!("/v1/commands/{root}/manual-prompt"));
    let body: PromptSession = serde_json::from_value(pending.body.clone()).unwrap();
    assert_eq!(body.request_id, target);
    assert_eq!(body.files, vec![file]);
    assert_eq!(body.prompt, prompt_with_newline);
    assert_eq!(app.clipboard_image_target(), None);
    // A restored outbox entry has no live request after restarting the GUI.
    app.in_flight.clear();
    let output = render(&mut app, vec![]);
    let restored_text = frame_text(&output);
    assert!(!restored_text.iter().any(|t| t == "Zustellung prüfen"));
    assert_eq!(app.settings.pending.len(), 1);
    // An ambiguous network failure must retain the same outbox entry and draft.
    app.backend.emit_for_test(crate::backend::Event::Request(
        pending.id,
        Err(crate::backend::Failure {
            message: "HTTP detail for diagnosis".into(),
            uncertain: true,
        }),
    ));
    app.receive();
    let _ = render(&mut app, vec![]);
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.session_prompts[&root].id, target);
    assert_eq!(app.session_prompts[&root].draft.prompt, body.prompt);
    let turn = manual_command_receipt(&snapshot.commands[0], &body.prompt);
    let execution = turn.id;
    app.backend
        .emit_for_test(crate::backend::Event::Request(pending.id, Ok(json!(turn))));
    app.receive();
    assert!(app.settings.pending.is_empty());
    assert_eq!(
        app.queued_session_entries(tab_index).len(),
        1,
        "Keep the row while waiting for the next snapshot"
    );
    let composer = app.session_prompts.remove(&root).unwrap();
    composer.persist(&mut app);
    assert!(
        app.settings.session_prompts.is_empty(),
        "Closing before the next render must not restore an acknowledged draft"
    );
    app.session_prompts.insert(root, composer);
    let _ = render(&mut app, vec![]);
    assert!(app.session_prompts[&root].draft.prompt.is_empty());
    assert!(app.session_prompts[&root].draft.files.is_empty());
    assert_ne!(app.session_prompts[&root].id, target);
    assert!(app.settings.session_prompts.is_empty());
    assert!(!app
        .notices
        .iter()
        .any(|notice| notice.0 == "Prompt in die Session eingereiht."));
    assert_eq!(
        app.snapshot.as_ref().unwrap().tickets.len(),
        snapshot.tickets.len()
    );
    app.tabs[tab_index].archives.insert(
        execution,
        vec![std::sync::Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id": agent_message_id(execution), "type":"user", "text":prompt}),
        })],
    );
    assert!(
        app.queued_session_entries(tab_index).is_empty(),
        "The OpenCode message replaces the queued copy"
    );
}

#[test]
fn snapshot_failure_uses_the_current_intent_status_during_decision_review() {
    let mut snapshot = (*fixture().snapshot.unwrap()).clone();
    snapshot.questions.clear();
    let run = &mut snapshot.commands[0];
    run.state = CommandState::Succeeded;
    let spec = run.agent_spec.as_mut().unwrap();
    spec.role.clear();
    spec.read_only = false;
    spec.defer_publication = true;
    let progress = run.agent_progress.as_mut().unwrap();
    progress.phase = AgentPhase::Succeeded;
    progress.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\nGit add timed out");
    run.result = Some(CommandOutput::Agent {
        agent: progress.clone(),
    });
    snapshot.tickets[0].execution_command = Some(run.id);
    for state in [
        TicketState::SnapshotRetry,
        TicketState::ValidationQueued,
        TicketState::WaitingAcceptance,
    ] {
        snapshot.tickets[0].status = state;
        assert_eq!(
            session_status(&snapshot, &snapshot.commands[0]),
            task_display_status(&snapshot, &snapshot.tickets[0])
        );
    }
}

#[test]
fn concrete_execution_action_is_also_used_in_the_session_header() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    snapshot.questions.clear();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
    for state in [
        TicketState::ExecutionReconnecting,
        TicketState::ExecutionRestoringSession,
        TicketState::ExecutionDeliveringPrompt,
        TicketState::ExecutionDeliveringFollowup,
        TicketState::ExecutionModelMissing,
        TicketState::ExecutionModelMismatch,
        TicketState::ExecutionWaitingSession,
        TicketState::ExecutionWaitingPromptReceipt,
        TicketState::ExecutionWaitingRuntime,
    ] {
        snapshot.tickets[0].status = state;
        assert!(!command_waits_for_answer(&snapshot, &snapshot.commands[0]));
        assert_eq!(
            session_status(&snapshot, &snapshot.commands[0]),
            state.label_de()
        );
        assert_eq!(
            task_display_status(&snapshot, &snapshot.tickets[0]),
            state.label_de()
        );
    }
}

#[test]
fn factory_handoff_control_never_asks_the_user_for_an_answer_or_a_second_click() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    let mut question = snapshot.questions[0].clone();
    question.external.kind = QuestionKind::Permission;
    question.external.payload = json!({"action":FACTORY_HANDOFF_ACTION,"resources":["call_native"],
        "source":{"id":"call_native","type":"tool"},"metadata":{"factory_handoff":{}}});
    for (state, decision, note) in [
        (QuestionState::Pending, None, ""),
        (
            QuestionState::AnswerQueued,
            Some("once"),
            "Runner sichert nach Turn-Ende den Review-Snapshot.",
        ),
        (
            QuestionState::Answered,
            Some("once"),
            "Runner sichert nach Turn-Ende den Review-Snapshot.",
        ),
        (
            QuestionState::Rejected,
            Some("once"),
            "Runner sichert nach Turn-Ende den Review-Snapshot.",
        ),
        (
            QuestionState::Unknown,
            Some("once"),
            "Runner sichert nach Turn-Ende den Review-Snapshot.",
        ),
        (
            QuestionState::Answered,
            Some("reject"),
            "Session ist nicht mehr aktuell.",
        ),
    ] {
        question.state = state;
        question.answer = decision.map(|decision| json!({"decision":decision}));
        question.orchestration_note = note.into();
        snapshot.questions = vec![question.clone()];
        let command = snapshot
            .commands
            .iter_mut()
            .find(|c| c.id == question.command_id)
            .unwrap();
        command.agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
        assert!(question.is_factory_handoff());
        assert!(!needs_answer(&question));
        assert!(!visible_question(&question));
        assert!(!question_blocks_prompt(&question));
        let command = snapshot
            .commands
            .iter()
            .find(|c| c.id == question.command_id)
            .unwrap();
        assert!(!command_waits_for_answer(&snapshot, command));
        assert!(!session_status(&snapshot, command).contains("Antwort"));
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let render = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| crate::conversation::question(ui, &question, None));
                },
            )
        };
        let output = render(vec![]);
        assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Vec(shapes) if matches!(
            shapes.as_slice(), [egui::Shape::Rect(background), egui::Shape::Rect(marker)]
            if marker.fill == crate::app::PETROL && marker.rect.right_top() == background.rect.right_top()
                && marker.rect.bottom() == background.rect.bottom()
        ))));
        let transcript_text = |frame: &egui::FullOutput| {
            frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let text = transcript_text(&output);
        assert!(text.contains(factory_handoff_status(&question)));
        if !note.is_empty() {
            assert!(text.contains(note));
        }
        assert!(!text.contains("call_native"));
        assert!(!text.contains("decision:"));
        assert!(!text.contains("Berechtigung"));
        assert!(!text.contains("Antwort gespeichert"));

        assert!(!text.contains(crate::tr!("OpenCode-Details")));
        assert!(!text.contains("action: factory_handoff"));
        assert!(!text.contains(crate::tr!("OpenCode-Anfrage")));
        assert!(!text.contains(crate::tr!("Factory-Entscheidung")));
    }
}

#[test]
fn factory_handoff_receipt_names_the_next_role_only_after_command_completion() {
    let app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let question = &snapshot.questions[0];
    let mut command = snapshot
        .commands
        .iter()
        .find(|c| c.id == question.command_id)
        .unwrap()
        .clone();
    command.agent_spec.as_mut().unwrap().role = "implementer".into();
    let mut question = question.clone();
    question.answer = Some(json!({"decision":"once"}));
    question.state = QuestionState::Answered;
    let target = crate::tr!("Reviewer über Factory");
    for (state, expected) in [
        (
            CommandState::Accepted,
            format!(
                "{} {target} · {}",
                crate::tr!("Übergabe an"),
                crate::tr!("wird vorbereitet")
            ),
        ),
        (
            CommandState::Failed,
            format!(
                "{} {target} · {}",
                crate::tr!("Übergabe an"),
                crate::tr!("Agent-Ausführung fehlgeschlagen")
            ),
        ),
        (
            CommandState::Succeeded,
            format!("{} {target}", crate::tr!("Übergeben an")),
        ),
    ] {
        command.state = state;
        assert_eq!(
            factory_handoff_receipt(&question, Some(&command), state == CommandState::Succeeded),
            expected
        );
    }
    assert_eq!(
        factory_handoff_receipt(&question, Some(&command), false),
        format!(
            "{} {target} · {}",
            crate::tr!("Übergabe an"),
            crate::tr!("wird vorbereitet")
        )
    );
    for state in [
        QuestionState::Pending,
        QuestionState::AnswerQueued,
        QuestionState::Rejected,
        QuestionState::Unknown,
    ] {
        question.state = state;
        assert_eq!(
            factory_handoff_receipt(&question, Some(&command), false),
            factory_handoff_status(&question)
        );
        assert_ne!(
            factory_handoff_receipt(&question, Some(&command), true),
            factory_handoff_status(&question),
            "The actual Reviewer successor is stronger evidence than a stale delivery receipt"
        );
    }
    question.answer = Some(json!({"decision":"reject"}));
    assert_eq!(
        factory_handoff_receipt(&question, Some(&command), true),
        factory_handoff_status(&question)
    );
}

#[test]
fn running_session_accepts_multiple_native_followups_without_creating_intents() {
    session_accepts_multiple_native_followups(CommandState::Accepted, Some(AgentPhase::Running));
}

#[test]
fn starting_session_accepts_multiple_native_followups_without_waiting_for_runner() {
    for state in [CommandState::Pending, CommandState::Accepted] {
        for phase in [None, Some(AgentPhase::Starting)] {
            session_accepts_multiple_native_followups(state, phase);
        }
    }
}

fn session_accepts_multiple_native_followups(state: CommandState, phase: Option<AgentPhase>) {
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
    command.agent_spec.as_mut().unwrap().manual_turn = false;
    command.agent_spec.as_mut().unwrap().factory_handoff = true;
    command.state = state;
    if let Some(phase) = phase {
        command.agent_progress.as_mut().unwrap().phase = phase;
    } else {
        command.agent_progress = None;
    }
    snapshot.questions.clear();
    snapshot.server_capabilities.extend([
        SESSION_CHAT_CAPABILITY.into(),
        SESSION_PROMPT_QUEUE_CAPABILITY.into(),
        SESSION_PROMPT_STEERING_CAPABILITY.into(),
    ]);
    snapshot.runners[0].capabilities.extend([
        SESSION_PROMPT_QUEUE_CAPABILITY.into(),
        SESSION_PROMPT_STEERING_CAPABILITY.into(),
    ]);
    let project = app.settings.project.unwrap();
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1360.0, 900.0), events);
    let mut messages = Vec::new();
    let mut requests = Vec::new();
    let tab = app.active_tab - 1;
    for (index, text) in ["First follow-up", "Second follow-up"]
        .into_iter()
        .enumerate()
    {
        if index == 1 {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status =
                TicketState::HandoffPending;
        }
        let _ = draw(&mut app, vec![]);
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = text.into();
        let _ = draw(&mut app, vec![]);
        let editor: egui::Rect = ctx
            .data(|d| d.get_temp(egui::Id::new("test-task-prompt")))
            .unwrap();
        let panel: egui::Rect = ctx
            .data(|d| d.get_temp(egui::Id::new(("test-session-prompt-panel", root))))
            .unwrap();
        let _ = draw(&mut app, click_events(editor.intersect(panel).center()));
        let _ = draw(&mut app, enter_events(egui::Modifiers::NONE));
        let pending = app.settings.pending.last().unwrap().clone();
        assert_eq!(pending.path, format!("/v1/commands/{root}/queued-prompt"));
        assert_eq!(pending.body["prompt"], text);
        let request_id = serde_json::from_value(pending.body["request_id"].clone()).unwrap();
        messages.push(queued_prompt_message_id(request_id));
        requests.push(request_id);
        let receipt = QueuedPromptReceipt {
            request_id,
            root,
            command_id: root,
            continuation: false,
        };
        app.backend.emit_for_test(crate::backend::Event::Request(
            pending.id,
            Ok(json!(receipt)),
        ));
        app.receive();
        assert!(app.settings.pending.is_empty());
        let _ = draw(&mut app, vec![]);
    }
    assert_eq!(app.submitted_session_prompts(tab).len(), 2);
    let output = draw(&mut app, vec![]);
    assert!(!output
        .shapes
        .iter()
        .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text=="Sofort")));
    assert!(
        app.settings.pending.is_empty(),
        "Sending needs no second click or steering request"
    );
    app.tabs[tab]
        .message_positions
        .insert(messages[0].clone(), 1);
    assert_eq!(
        app.submitted_session_prompts(tab).len(),
        2,
        "Knowing a native message's position is not the same as loading its archive row"
    );
    app.tabs[tab].archives.insert(
        root,
        vec![Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id":messages[0],"type":"user","text":"First follow-up"}),
        })],
    );
    let remaining = app.submitted_session_prompts(tab);
    assert_eq!(remaining.len(), 1);
    assert_eq!(
        remaining
            .values()
            .next()
            .unwrap()
            .0
            .native_message_id
            .as_ref(),
        Some(&messages[1])
    );
    assert_eq!(app.snapshot.as_ref().unwrap().tickets.len(), 1);
}

#[test]
fn queued_session_prompt_continuation_is_replaced_by_the_next_turns_archived_message() {
    let mut app = fixture();
    let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
    app.open_session(app.settings.project.unwrap(), root);
    let request_id = RequestId::new();
    let prompt = "Follow-up while OpenCode is finishing";
    let request = app.write(
        "Session prompten",
        "POST",
        format!("/v1/commands/{root}/queued-prompt"),
        json!({"request_id": request_id, "prompt": prompt, "allow_continuation": true}),
    );
    let command_id = CommandId::new();
    app.backend.emit_for_test(crate::backend::Event::Request(
        request,
        Ok(json!(QueuedPromptReceipt {
            request_id,
            command_id,
            root,
            continuation: true,
        })),
    ));
    app.receive();
    assert!(app.settings.pending.is_empty());
    let submitted = app.submitted_session_prompts(0);
    let (entry, marker) = &submitted[&request];
    assert_eq!(*marker, crate::conversation::PENDING_PROMPT_MARKER);
    assert!(entry.steering.is_none());
    app.tabs[0].archives.insert(
        command_id,
        vec![Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id": agent_message_id(command_id), "type": "user", "text": prompt}),
        })],
    );
    assert!(app.submitted_session_prompts(0).is_empty());
}
