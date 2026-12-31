#[test]
fn pending_delivery_does_not_repeat_question_toasts_and_recovery_opens_in_intent_tab() {
    use crate::app::ToastKind;
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let (ticket, command, question) = {
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.tickets[0].status = TicketState::HandoffBlocked;
        let ticket = snapshot.tickets[0].id;
        let command = snapshot.commands[0].id;
        snapshot.questions[0].orchestration_note = QUESTION_AUTOMATION_PENDING.into();
        snapshot.questions[1].state = QuestionState::AnswerQueued;
        snapshot.intent_problems = vec![
            IntentProblem {
                ticket_id: ticket,
                command_id: command,
                reason: "Entscheidung zur Zielversion erforderlich".into(),
                solution: Some(IntentSolution::ContinueSession),
                mcp: None,
            },
            IntentProblem {
                ticket_id: ticket,
                command_id: CommandId::new(),
                reason: "Alter Lauf".into(),
                solution: None,
                mcp: None,
            },
        ];
        (ticket, command, snapshot.questions[0].id)
    };
    let snapshot = app.snapshot.as_ref().unwrap();
    assert_eq!(active_intent_problems(snapshot, project).count(), 1);
    let event = |id, kind: &str, question_id| Notification {
        id,
        kind: kind.into(),
        title: "Test".into(),
        project_id: Some(project),
        command_id: Some(command),
        question_id,
        ticket_id: Some(ticket),
        created_unix_ms: 0,
        read: false,
    };
    let problem = event(3, INTENT_ATTENTION_EVENT, None);
    assert!(
        matches!(app.notification_target(&problem), Some(Target::IntentProblem(p, t)) if p == project && t == ticket)
    );
    let entries = vec![
        problem,
        event(2, "question.created", Some(question)),
        event(1, "command.updated", None),
    ];
    app.notifications_initialized = true;
    for _ in 0..2 {
        app.backend
            .emit_for_test(crate::backend::Event::Notifications(
                Ok(NotificationPage {
                    entries: entries.clone(),
                    unread: 3,
                    next_before: None,
                }),
                false,
            ));
        app.receive();
    }
    assert_eq!(app.notices.len(), 1);
    assert_eq!(app.notices[0].2, ToastKind::Action);
    let ctx = app.backend.context().clone();
    app.navigate(Target::IntentProblem(project, ticket));
    let active = &app.tabs[app.active_tab - 1];
    assert_eq!(active.intent, Some(ticket));
    assert_eq!(active.phase_log, Some("intent"));
    assert!(
        app.dialog.is_none(),
        "Opening the Intent must not open a recovery dialog"
    );
    let output = shell_frame(&mut app, egui::vec2(1360.0, 900.0), vec![]);
    let labels = frame_text(&output);
    assert_eq!(app.tabs[app.active_tab - 1].phase_log, Some("intent"));
    assert!(labels
        .iter()
        .any(|label| label.contains("Entscheidung zur Zielversion erforderlich")));
    assert!(
        labels
            .iter()
            .any(|label| label == crate::tr!("Lösung annehmen")),
        "The recovery action must be visible in the Intent tab without opening the header menu"
    );
    assert!(!labels.iter().any(|label| label.contains("Alter Lauf")));
    shell_frame(&mut app, egui::vec2(1360.0, 900.0), vec![]);
    let rect: egui::Rect = ctx
        .data(|data| data.get_temp(egui::Id::new(("test-intent-recovery-accept", ticket))))
        .unwrap();
    shell_frame(
        &mut app,
        egui::vec2(1360.0, 900.0),
        click_events(rect.center()),
    );
    assert!(app.dialog.is_some());
    assert!(
        app.settings.pending.is_empty(),
        "Opening the confirmation must not submit the solution"
    );
    let draw_dialog = |app: &mut App, events| {
        let _ = ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
    };
    for _ in 0..3 {
        draw_dialog(&mut app, vec![]);
    }
    let confirm: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new("test-inbox-solution-confirm")))
        .unwrap();
    draw_dialog(&mut app, click_events(confirm.center()));
    assert_eq!(app.settings.pending.len(), 1);
    let pending = &app.settings.pending[0];
    assert_eq!(pending.path, format!("/v1/tasks/{ticket}/accept-solution"));
    assert_eq!(pending.body["previous_command"], json!(command));
    assert!(
        pending.body.get("solution").is_none(),
        "The server selects the recorded action"
    );
}

#[test]
fn accepted_attachments_return_keyboard_focus_to_the_intent_and_session_prompts() {
    use crate::backend::{Event, InputAttachment};

    for session in [false, true] {
        let mut app = fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .questions
            .clear();
        let project = app.settings.project.unwrap();
        let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .manual_sessions
            .push(root);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
        if session {
            app.open_session(project, root);
        } else {
            app.new_task();
        }
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let _ = ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
        };
        for _ in 0..4 {
            draw(&mut app, vec![]);
        }
        let target = app.clipboard_image_target().unwrap();
        let editor_id = || {
            ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
                .unwrap()
        };
        let original_id = editor_id();

        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image = PromptImage::from_bytes("screenshot.png".into(), png.get_ref()).unwrap();
        let file = PromptFile::from_bytes("notes.txt".into(), b"Anhang").unwrap();
        for (attachment, text) in [
            (InputAttachment::Image(image), "a"),
            (InputAttachment::File(file), "b"),
        ] {
            ctx.memory_mut(|m| m.surrender_focus(original_id));
            app.backend
                .emit_for_test(Event::Attachment(target, Ok(attachment)));
            app.receive();
            draw(&mut app, vec![]);
            assert_eq!(
                editor_id(),
                original_id,
                "Attachments must not change the editor ID"
            );
            assert!(
                ctx.memory(|m| m.has_focus(original_id)),
                "The prompt must regain focus without a click"
            );
            draw(&mut app, vec![egui::Event::Text(text.into())]);
        }
        let draft = if session {
            &app.session_prompts[&root].draft
        } else {
            let Some(Dialog::Task(task)) = &app.dialog else {
                unreachable!()
            };
            &task.draft
        };
        assert_eq!(draft.prompt, "ab");
        assert_eq!((draft.images.len(), draft.files.len()), (1, 1));
    }
}

#[test]
fn question_answer_receipt_updates_intent_status_before_the_next_snapshot() {
    let mut app = fixture();
    let mut original = app.snapshot.as_deref().unwrap().clone();
    original.questions.truncate(1);
    original.tickets[0].status = TicketState::ImplementationNeedsReply;
    let mut answer = original.questions[0].clone();
    app.snapshot = Some(Arc::new(original.clone()));
    let status = |app: &App| {
        let s = app.snapshot.as_ref().unwrap();
        task_status(s, &s.tickets[0])
    };
    assert_eq!(
        status(&app),
        TicketState::ImplementationNeedsReply.label_de()
    );
    let request_id = RequestId::new();
    let id = app.write(
        crate::tr!("Frage beantworten"),
        "POST",
        format!("/v1/questions/{}/answer", answer.id),
        json!({"request_id":request_id,"answer":{}}),
    );
    answer.answer_request = Some(request_id);
    answer.answer = Some(json!({}));
    answer.state = QuestionState::AnswerQueued;
    answer.update_seq.0 += 1;
    app.backend
        .emit_for_test(crate::backend::Event::Request(id, Ok(json!(answer))));
    app.receive();
    assert_eq!(
        status(&app),
        TicketState::ImplementationNeedsReply.label_de()
    );

    app.backend
        .emit_for_test(crate::backend::Event::Snapshot(Ok(original.clone())));
    app.receive();
    assert_eq!(
        status(&app),
        TicketState::ImplementationNeedsReply.label_de()
    );
    answer.state = QuestionState::Answered;
    answer.update_seq.0 += 1;
    original.questions[0] = answer;
    original.tickets[0].status = TicketState::InProgress;
    original.event_cursor += 1;
    app.backend
        .emit_for_test(crate::backend::Event::Snapshot(Ok(original.clone())));
    app.receive();
    assert_eq!(status(&app), TicketState::InProgress.label_de());

    original.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Unknown;
    original.tickets[0].status = TicketState::ImplementationWaitingRunner;
    original.event_cursor += 1;
    app.backend
        .emit_for_test(crate::backend::Event::Snapshot(Ok(original)));
    app.receive();
    assert_eq!(
        status(&app),
        TicketState::ImplementationWaitingRunner.label_de()
    );
}

#[test]
fn discussion_status_shows_when_the_current_turn_needs_a_reply() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.truncate(1);
    s.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
    let spec = s.commands[0].agent_spec.as_mut().unwrap();
    spec.discussion = true;
    spec.read_only = true;

    let assert_status = |s: &Snapshot, label| {
        assert_eq!(task_display_status(s, &s.tickets[0]), label);
        assert_eq!(
            crate::overview::intent_status_label(s, &s.tickets[0]),
            label
        );
        assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    };
    let input = crate::model::intent_status_label(TicketState::DiscussionNeedsReply);
    let running = TicketState::DiscussionRunning.label_de();
    assert_eq!(crate::views::pill_status_color(input), crate::app::PURPLE);
    assert_eq!(visible_routing_note(&s.tickets[0]), None);

    let question = s.questions.pop().unwrap();
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert_status(s, running); // WaitingInput can arrive before the question.
    assert!(!command_waits_for_answer(s, &s.commands[0]));
    s.questions.push(question);
    s.tickets[0].status = TicketState::DiscussionNeedsReply;
    assert!(visible_question(&s.questions[0]));
    assert_status(s, input);
    s.questions[0].orchestration_note = QUESTION_AUTOMATION_PENDING.into();
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert!(!visible_question(&s.questions[0]));
    assert_status(s, running);
    s.questions[0].orchestration_note.clear();
    s.questions[0].state = QuestionState::Rejected;
    s.tickets[0].status = TicketState::DiscussionNeedsReply;
    assert_status(s, input);
    s.questions[0].state = QuestionState::AnswerQueued;
    assert_status(s, input);
    s.questions[0].state = QuestionState::Unknown;
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert_status(s, running); // No saved answer means there is no delivery to confirm.
    s.questions[0].answer = Some(json!({"value":"saved"}));
    s.tickets[0].status = TicketState::DiscussionWaitingRunner;
    assert_status(s, TicketState::DiscussionWaitingRunner.label_de());
    let mut open = s.questions[0].clone();
    open.id = QuestionId::new();
    open.state = QuestionState::Pending;
    open.answer = None;
    s.questions.push(open);
    s.tickets[0].status = TicketState::DiscussionNeedsReply;
    assert_status(s, input);
    s.questions.pop();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert_status(s, running);
    s.runners[0].connection = ConnectionState::Unreachable;
    assert_status(s, crate::tr!("Wartet auf Runner"));
    assert_eq!(
        s.tickets[0].status,
        TicketState::DiscussionRunning,
        "the live Runner blocker changes presentation, not the canonical Intent state"
    );
    assert!(intent_status_description(s, &s.tickets[0]).contains("Test-Runner"));
    s.runners[0].connection = ConnectionState::Online;
    assert_status(s, running);
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    s.tickets[0].status = TicketState::DiscussionNeedsDecision;
    assert_status(
        s,
        crate::model::intent_status_label(TicketState::DiscussionNeedsDecision),
    );
    assert!(!command_waits_for_answer(s, &s.commands[0]));

    // Answering an earlier Form does not approve the current proposal.
    let mut previous_question = s.questions.pop().unwrap();
    previous_question.state = QuestionState::Answered;
    s.questions.push(previous_question.clone());
    assert_status(
        s,
        crate::model::intent_status_label(TicketState::DiscussionNeedsDecision),
    );
    s.questions.clear();

    previous_question.state = QuestionState::Pending;
    s.questions.push(previous_question);
    let mut follow_up = s.commands[0].clone();
    follow_up.id = CommandId::new();
    follow_up.state = CommandState::Pending;
    follow_up.agent_progress = None;
    s.tickets[0].execution_command = Some(follow_up.id);
    s.tickets[0].status = TicketState::DiscussionQueued;
    s.commands.push(follow_up);
    assert_status(s, TicketState::DiscussionQueued.label_de());
    s.tickets[0].execution_command = None;
    s.tickets[0].status = TicketState::Backlog;
    assert_status(s, crate::tr!("Eingereiht"));
    s.tickets[0].execution_command = Some(s.commands[0].id);
    s.tickets[0].status = TicketState::Done;
    assert_eq!(
        task_display_status(s, &s.tickets[0]),
        crate::tr!("Abgeschlossen")
    );
}

#[test]
fn new_intent_sdl_shift_enter_inserts_newline_and_enter_queues_the_full_prompt() {
    use sdl3::keyboard::{Keycode, Mod};
    let mut app = fixture();
    app.online = true;
    app.new_task();
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            app.draw_shell(ctx);
            if let Some(mut dialog) = app.dialog.take() {
                if !dialog.show(ctx, app) {
                    app.dialog = Some(dialog);
                }
            }
        })
    };
    for _ in 0..3 {
        let _ = render(&mut app, vec![]);
    }
    let target = app.clipboard_image_target().unwrap();
    let prompt = format!("{}Letzte Anforderung.", "Details: ä, ö, ü.\n".repeat(3_000));
    let _ = render(
        &mut app,
        crate::native::clipboard_text_events(target, prompt.clone()),
    );
    let enter = |mods, repeat| crate::native::enter_key_events(Keycode::Return, mods, repeat);
    let _ = render(&mut app, enter(Mod::LSHIFTMOD, false));
    let prompt = format!("{prompt}\n");
    assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if task.draft.prompt == prompt));
    let _ = render(&mut app, enter(Mod::NOMOD, true));
    assert!(
        app.settings.pending.is_empty(),
        "Shift+Enter and orphaned auto-repeat must not submit"
    );
    let _ = render(&mut app, enter(Mod::NOMOD, false));
    let [request] = app.settings.pending.as_slice() else {
        panic!("Expected one queued intent")
    };
    let body = match request.path.as_str() {
        "/v1/tasks/submit" => &request.body,
        "/v1/tasks/submit-with-model" => &request.body["submission"],
        path => panic!("Unexpected intent endpoint {path}"),
    };
    assert_eq!(body["task"]["prompt"].as_str(), Some(prompt.as_str()));
    assert_eq!(body["draft"], false);
}

fn manual_command_receipt(previous: &RunnerCommand, prompt: &str) -> RunnerCommand {
    let mut command = previous.clone();
    command.id = CommandId::new();
    command.created_unix_ms = previous.created_unix_ms + 1;
    command.state = CommandState::Pending;
    let spec = command.agent_spec.as_mut().unwrap();
    spec.manual_turn = true;
    spec.continuation = Some(SessionContinuation {
        root_command_id: previous.session_root(),
        previous_command_id: previous.id,
    });
    spec.prompt = prompt.into();
    command
}

#[test]
fn intent_never_offers_user_takeover_or_handoff() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(MANUAL_SESSION_CAPABILITY.into());
    snapshot.questions.clear();
    let cmd = &mut snapshot.commands[0];
    let root = cmd.id;
    cmd.state = CommandState::Accepted;
    cmd.agent_spec.as_mut().unwrap().defer_publication = true;
    snapshot.tickets[0].execution_command = Some(root);
    snapshot.tickets[0].status = TicketState::InProgress;
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let action_id = egui::Id::new(("test-manual-session-action", root));
    let draw = |app: &mut App, events| {
        shell_frame(app, egui::vec2(1100.0, 750.0), events);
    };
    let action = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(action_id));
    let open_menu = |app: &mut App| {
        let button = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more")))
            .unwrap();
        draw(app, click_events(button.center()));
        draw(app, vec![]);
    };
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    assert!(
        app.session_prompts.contains_key(&root),
        "Factory turns keep the composer visible"
    );
    open_menu(&mut app);
    assert!(action().is_none());
    assert!(app.settings.pending.is_empty());

    let cmd = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
    cmd.state = CommandState::Succeeded;
    let mut agent = cmd.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nWorktree snapshot ready.");
    cmd.result = Some(CommandOutput::Agent { agent });
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ManualHeld;
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    assert!(app.session_prompts.contains_key(&root));
    assert!(
        action().is_none(),
        "Even a legacy ManualHeld snapshot must not reintroduce manual mode"
    );
    assert!(app.settings.pending.is_empty());
    assert!(!app
        .snapshot
        .as_ref()
        .unwrap()
        .manual_sessions
        .contains(&root));
}
