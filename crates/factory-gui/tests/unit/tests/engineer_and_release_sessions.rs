#[test]
fn engineer_result_follows_its_own_prompt_and_precedes_the_next_prompt_during_archive_delay() {
    use factory_protocol::directs::{Direct, DirectSelection, DirectState};
    for size in [egui::vec2(820., 720.), egui::vec2(1360., 900.)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot
            .server_capabilities
            .push(factory_protocol::directs::CAPABILITY.into());
        let command = &mut snapshot.commands[0];
        command.state = CommandState::Succeeded;
        command.agent_spec.as_mut().unwrap().role = factory_protocol::releases::AGENT_ROLE.into();
        let answer = "Antwort zum aktuellen Prompt";
        command.result = Some(CommandOutput::Agent {
            agent: AgentProgress {
                session_id: command.session_id(),
                message_id: agent_message_id(command.id),
                phase: AgentPhase::Succeeded,
                summary: answer.into(),
            },
        });
        let command = command.clone();
        let direct = Direct {
            deferred_release_command_id: None,
            follow_ups: Default::default(),
            checkout_sync: None,
            queue_wait: None,
            decision_pending: false,
            id: CommandId::new(),
            project_id: snapshot.projects[0].id,
            reference: None,
            release_agent: true,
            state: DirectState::Open,
            created_unix_ms: 1,
            stream_id: Some(command.stream_id),
            selection: Some(DirectSelection {
                reasoning: Default::default(),
                runner_id: command.runner_id,
                model: None,
                optional_mcps: None,
            }),
            root_command_id: Some(command.session_root()),
            current_command_id: Some(command.id),
            preparation_failed: false,
        };
        snapshot.directs.push(direct.clone());
        app.open_direct(&direct);
        app.tabs[0]
            .execution_details
            .insert(command.id, command.clone());
        let current = "Aktueller Engineer-Auftrag";
        let later = "Nächster Engineer-Auftrag";
        app.queued_session_prompts.insert(
            (direct.id, 1),
            (
                None,
                Some(command.id),
                crate::conversation::SubmittedPrompt::new(current, std::iter::empty()),
            ),
        );
        app.queued_session_prompts.insert(
            (direct.id, 2),
            (
                None,
                Some(CommandId::new()),
                crate::conversation::SubmittedPrompt::new(later, std::iter::empty()),
            ),
        );
        complete_session_archive_reads(&mut app);
        let render = |app: &mut App| {
            let mut text = Vec::new();
            for _ in 0..3 {
                let output = shell_frame(app, size, vec![]);
                text = frame_text(&output);
            }
            text
        };
        let text = render(&mut app);
        let position = |needle: &str| {
            text.iter()
                .position(|line| line == needle)
                .unwrap_or_else(|| panic!("Missing {needle}: {text:?}"))
        };
        assert!(position(current) < position(answer), "{text:?}");
        assert!(position(answer) < position(later), "{text:?}");
        app.tabs[0].archives.insert(
            command.id,
            [
                json!({"id":agent_message_id(command.id),"type":"user","text":current}),
                json!({"id":"native-answer","type":"assistant","finish":"stop",
                "model":{"id":"gpt-6.1-sol"},"time":{"created":1000,"completed":2000},
                "content":[{"type":"text","text":answer}]}),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, message)| {
                Arc::new(ArchivedMessage {
                    sequence: index as u64 + 1,
                    sample_revision: 1,
                    captured_unix_ms: 1,
                    message,
                })
            })
            .collect(),
        );
        let text = render(&mut app);
        for needle in [current, answer, later, "gpt-6.1-sol · 1.0s"] {
            assert_eq!(
                text.iter().filter(|line| line.as_str() == needle).count(),
                1,
                "{text:?}"
            );
        }
        assert_eq!(
            app.queued_session_prompts.len(),
            1,
            "Native history replaces only its own receipt"
        );
    }
}

#[test]
fn engineer_transcript_keeps_instructions_after_their_prompt_despite_conflicting_clocks() {
    use factory_protocol::directs::{Direct, DirectSelection, DirectState};
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot
        .server_capabilities
        .push(factory_protocol::directs::CAPABILITY.into());
    let command = snapshot.commands[0].clone();
    let project = snapshot.projects[0].id;
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: CommandId::new(),
        project_id: project,
        reference: None,
        release_agent: true,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: Some(command.stream_id),
        selection: Some(DirectSelection {
            reasoning: Default::default(),
            runner_id: command.runner_id,
            model: None,
            optional_mcps: None,
        }),
        root_command_id: Some(command.session_root()),
        current_command_id: Some(command.id),
        preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    app.tabs[0].archives.insert(command.id, [
        json!({"id":"prompt","type":"user","text":"Skip Tests","time":{"created":30}}),
        json!({"id":"instruction","type":"synthetic","text":"Instructions from: AGENTS.md","time":{"created":10}}),
        json!({"id":"reply","type":"assistant","text":"Done","time":{"created":40}}),
    ].into_iter().enumerate().map(|(index, message)| Arc::new(ArchivedMessage {
        sequence: index as u64 + 1, sample_revision: 1, captured_unix_ms: 80, message,
    })).collect());
    complete_session_archive_reads(&mut app);
    let mut text = Vec::new();
    for _ in 0..3 {
        let output = shell_frame(&mut app, egui::vec2(1360.0, 900.0), vec![]);
        text = frame_text(&output);
    }
    let position = |needle: &str| {
        text.iter()
            .position(|line| line == needle)
            .unwrap_or_else(|| panic!("Missing {needle}: {text:?}"))
    };
    assert!(
        position("Skip Tests") < position(&format!("+ {}", crate::tr!("1 Anweisung"))),
        "{text:?}"
    );
    assert!(
        position(&format!("+ {}", crate::tr!("1 Anweisung"))) < position("Done"),
        "{text:?}"
    );
}

#[test]
fn engineer_history_tab_reuses_the_direct_composer_while_busy() {
    use factory_protocol::{
        directs::{Direct, DirectSelection, DirectState},
        releases,
    };
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot
        .server_capabilities
        .push(factory_protocol::directs::CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(releases::ENGINEER_PROMPT_QUEUE_CAPABILITY.into());
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Accepted;
    command.agent_spec.as_mut().unwrap().role = releases::AGENT_ROLE.into();
    let root = command.session_root();
    let project = snapshot.projects[0].id;
    snapshot
        .session_titles
        .insert(agent_session_id(root), "Release Agent".into());
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: CommandId::new(),
        project_id: project,
        reference: None,
        release_agent: true,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: Some(command.stream_id),
        selection: Some(DirectSelection {
            reasoning: Default::default(),
            runner_id: command.runner_id,
            model: None,
            optional_mcps: None,
        }),
        root_command_id: Some(root),
        current_command_id: Some(command.id),
        preparation_failed: false,
    };
    app.open_session(project, root);
    assert_eq!(
        app.tabs.len(),
        1,
        "Historical Engineer sessions remain readable without opening a new Engineer"
    );
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .directs
        .push(direct.clone());
    app.open_direct(&direct);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].title, crate::tr!("Projekt-Engineer"));
    assert_eq!(app.tabs[0].direct_id, Some(direct.id));
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| shell_frame(app, egui::vec2(1360.0, 900.0), events);
    let _ = render(&mut app, vec![]);
    app.session_prompts
        .get_mut(&direct.id)
        .unwrap()
        .draft
        .prompt = "Bitte später weiter prüfen.".into();
    for _ in 0..3 {
        let _ = render(&mut app, vec![]);
    }
    let button = ctx
        .data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", direct.id)))
        })
        .unwrap();
    assert_eq!(
        ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", direct.id)))),
        Some(true)
    );
    let _ = render(&mut app, click_events(button.center()));
    let [request] = app.settings.pending.as_slice() else {
        panic!("Expected one Engineer prompt");
    };
    assert_eq!(request.path, format!("/v1/directs/{}/prompt", direct.id));
}

#[test]
fn release_agent_prompt_stays_in_transcript_from_submit_through_preparation() {
    use crate::backend::{ArchiveRead, Event};
    use factory_protocol::{
        directs::{Direct, DirectSelection, DirectState, CAPABILITY},
        releases,
    };
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.server_capabilities.push(CAPABILITY.into());
    let command = snapshot.commands[0].clone();
    let mut direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        id: CommandId::new(),
        project_id: snapshot.projects[0].id,
        release_agent: true,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: Some(command.stream_id),
        selection: Some(DirectSelection {
            reasoning: Default::default(),
            runner_id: command.runner_id,
            model: None,
            optional_mcps: None,
        }),
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        let output = shell_frame(app, egui::vec2(1360.0, 900.0), events);
        frame_text(&output)
    };
    let _ = render(&mut app, vec![]);
    let prompt = "Release-Script konfigurieren.";
    app.session_prompts
        .get_mut(&direct.id)
        .unwrap()
        .draft
        .prompt = prompt.into();
    for _ in 0..3 {
        let _ = render(&mut app, vec![]);
    }
    let button = ctx
        .data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", direct.id)))
        })
        .unwrap();
    let text = render(&mut app, click_events(button.center()));
    assert!(
        !text
            .iter()
            .any(|line| line == crate::tr!("Wird gesendet …")),
        "{text:?}"
    );
    assert!(text.iter().any(|line| line == prompt), "{text:?}");

    direct.current_command_id = Some(CommandId::new()); // PrepareWorkspace, not an OpenCode turn.
    let request = app.settings.pending[0].id;
    app.backend
        .emit_for_test(Event::Request(request, Ok(json!(direct))));
    app.receive();
    let text = render(&mut app, vec![]);
    assert!(
        !text.iter().any(|line| line == crate::tr!("Eingereiht")),
        "{text:?}"
    );
    assert_eq!(
        text.iter().filter(|line| line.as_str() == prompt).count(),
        1,
        "{text:?}"
    );

    let notices = app.notices.len();
    direct.preparation_failed = true;
    let mut failed = app.snapshot.as_deref().unwrap().clone();
    failed.directs[0] = direct.clone();
    app.backend.emit_for_test(Event::Snapshot(Ok(failed)));
    app.receive();
    assert_eq!(
        app.submitted_session_prompts(0).values().next().unwrap().1,
        crate::app::RED
    );
    assert_eq!(app.notices.len(), notices + 1);

    direct.preparation_failed = false;
    direct.root_command_id = Some(command.id);
    direct.current_command_id = Some(command.id);
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.directs[0] = direct;
    let spec = snapshot.commands[0].agent_spec.as_mut().unwrap();
    spec.role = releases::AGENT_ROLE.into();
    spec.prompt = format!("{}\n\n{prompt}", releases::AGENT_INSTRUCTIONS);
    let full_prompt = spec.prompt.clone(); // A legacy archive without user_prompt.
    snapshot.commands[0].state = CommandState::Accepted;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Starting;
    app.tabs[0].root = command.id;
    assert_eq!(
        app.submitted_session_prompts(0)
            .values()
            .map(|(_, color)| *color)
            .collect::<Vec<_>>(),
        [crate::conversation::PENDING_PROMPT_MARKER]
    );
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0]
        .agent_progress
        .as_mut()
        .unwrap()
        .phase = AgentPhase::Running;
    assert!(app.tabs[0].archives.is_empty());
    assert_eq!(
        app.submitted_session_prompts(0)
            .values()
            .map(|(_, color)| *color)
            .collect::<Vec<_>>(),
        [crate::app::BLUE]
    );
    app.tabs[0]
        .loading
        .insert(command.id, (999, ArchiveRead::Latest));
    app.backend.emit_for_test(Event::Archive(command.id, 999, ArchiveRead::Latest, Ok(Box::new(ArchiveWindow {
        status: None, next_after: 1, next_before: None, latest_sequence: 1, more_newer: false, positions: Default::default(),
        entries: vec![ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 1,
            message: json!({"id":agent_message_id(command.id),"type":"user","text":full_prompt}),
        }],
    }))));
    app.receive();
    let text = render(&mut app, vec![]);
    assert_eq!(
        text.iter().filter(|line| line.contains(prompt)).count(),
        1,
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|line| line == crate::tr!("Zusätzliche Anweisungen")),
        "{text:?}"
    );
    assert!(
        !text
            .iter()
            .any(|line| line.contains("You are the project's Project Engineer")),
        "{text:?}"
    );
    assert!(
        app.tabs[0].archives[&command.id][0].message["text"]
            .as_str()
            .unwrap()
            .contains("You are the project's Project Engineer"),
        "The raw native prompt remains unchanged"
    );
    assert!(app.queued_session_prompts.is_empty());
}

#[test]
fn completed_intent_reopens_from_the_composer_and_follows_the_discussion() {
    completed_intent_follows_prompt(false);
}

#[test]
fn waiting_acceptance_requeues_implementation_from_the_composer() {
    completed_intent_follows_prompt(true);
}

fn completed_intent_follows_prompt(implementation: bool) {
    use crate::backend::Event;

    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.extend([
            DISCUSSION_CAPABILITY.into(),
            DISCUSSION_PROMPT_CAPABILITY.into(),
            IMPLEMENTATION_PROMPT_CAPABILITY.into(),
        ]);
        let mut question = snapshot.questions[0].clone();
        question.external.payload = json!({"fields":[{
            "key":"response", "title":"Choose an answer", "type":"string", "required":true,
            "options":[{"value":"first", "label":"First answer"}, {"value":"second", "label":"Second answer"}]
        }]});
        snapshot.questions.clear();
        snapshot.tickets[0].status = if implementation {
            TicketState::WaitingAcceptance
        } else {
            TicketState::DiscussionClosed
        };
        snapshot.commands[0].state = CommandState::Succeeded;
        let root = snapshot.commands[0].id;
        let snapshot = snapshot.clone();
        let mut receipt = snapshot.tickets[0].clone();
        let intent = receipt.id;
        app.view_intent(intent);
        complete_session_archive_reads(&mut app);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let output = ctx.run(frame_input(size, events), |ctx| app.update(ctx));
            frame_text(&output)
        };
        for _ in 0..3 {
            let _ = draw(&mut app, vec![]);
        }
        assert!(app.settings.pending.is_empty());
        let more = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more")))
            .unwrap();
        let _ = draw(&mut app, click_events(more.center()));
        let menu = draw(&mut app, vec![]);
        assert!(!menu
            .iter()
            .any(|text| text == "Diskussion fortsetzen" || text == "Resume discussion"));
        let _ = draw(&mut app, click_events(more.center()));

        let prompt = "Können wir auch TSV besprechen?";
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = prompt.into();
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .questions
            .push(question);
        let text = draw(&mut app, vec![]);
        assert!(text.iter().any(|text| text == "First answer"), "{text:?}");
        assert!(
            !text.iter().any(|text| text == prompt),
            "The radio controls take priority over the reopening prompt"
        );
        assert!(app.clipboard_image_target().is_none());
        assert_eq!(app.session_prompts[&root].draft.prompt, prompt);
        assert!(app.settings.pending.is_empty());
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .questions
            .clear();
        if implementation {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status =
                TicketState::ValidationStarting;
            let _ = draw(&mut app, vec![]);
            assert_eq!(
                ctx.data(
                    |d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))
                ),
                Some(false)
            );
            assert!(app.clipboard_image_target().is_none());
            assert_eq!(app.session_prompts[&root].draft.prompt, prompt);
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status =
                TicketState::WaitingAcceptance;
        }
        let text = draw(&mut app, vec![]);
        assert!(text
            .iter()
            .any(|text| text == egui_phosphor::regular::PAPERCLIP));
        let target = app
            .clipboard_image_target()
            .expect("Editable follow-up accepts images");
        assert_eq!(target, app.session_prompts[&root].id);
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image = PromptImage::from_bytes("screenshot.png".into(), png.get_ref()).unwrap();
        app.backend.emit_for_test(Event::Attachment(
            target,
            Ok(crate::backend::InputAttachment::Image(image.clone())),
        ));
        for _ in 0..3 {
            let _ = draw(&mut app, vec![]);
        }
        assert_eq!(app.session_prompts[&root].draft.images, [image.clone()]);
        let submit = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root))))
            .unwrap();
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(submit),
            "Follow-up submit must remain visible with an attachment: size={size:?}, submit={submit:?}");
        let text = draw(&mut app, click_events(submit.center()));
        assert!(text.iter().any(|text| text == prompt), "{text:?}");
        assert_eq!(
            app.settings.pending.len(),
            1,
            "size={size:?}, submit={submit:?}, enabled={:?}, notices={:?}, error={:?}, dialog={}",
            ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))),
            app.notices,
            app.error,
            app.dialog.is_some()
        );
        let request = &app.settings.pending[0];
        let action = if implementation {
            "implementation-prompt"
        } else {
            "discussion-prompt"
        };
        assert_eq!(request.path, format!("/v1/tasks/{intent}/{action}"));
        assert_eq!(request.body["prompt"], prompt);
        assert_eq!(request.body["images"], json!([image]));
        assert!(app.clipboard_image_target().is_none());

        receipt.revision.0 += 1;
        receipt.status = if implementation {
            TicketState::ImplementationQueued
        } else {
            TicketState::DiscussionQueued
        };
        receipt.execution_command = None;
        receipt.routing_note = if implementation {
            "Folgeprompt zur Umsetzung eingereiht."
        } else {
            DISCUSSION_OPEN_NOTE
        }
        .into();
        app.backend
            .emit_for_test(Event::Request(request.id, Ok(json!(receipt))));
        let _ = draw(&mut app, vec![]);
        assert_eq!(
            app.snapshot.as_ref().unwrap().tickets[0].routing_note,
            receipt.routing_note
        );
        assert_eq!(app.tabs[0].root, root);
        assert_eq!(
            ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))),
            Some(false)
        );

        let mut updated = snapshot;
        if implementation {
            let mut waiting = updated.clone();
            waiting.tickets[0] = receipt.clone();
            waiting.tickets[0].revision.0 += 1;
            waiting.tickets[0].status = TicketState::WaitingRunner;
            waiting.tickets[0].routing_note = "Der gewählte Runner ist offline.".into();
            app.backend.emit_for_test(Event::Snapshot(Ok(waiting)));
            let text = draw(&mut app, vec![]);
            assert!(
                text.iter()
                    .any(|text| text == "Der gewählte Runner ist offline."),
                "{text:?}"
            );
            assert_eq!(app.tabs[0].root, root);
        }
        let mut discussion = updated.commands[0].clone();
        discussion.id = CommandId::new();
        discussion.state = CommandState::Pending;
        discussion.agent_spec.as_mut().unwrap().discussion = !implementation;
        let new_root = discussion.id;
        updated.commands.push(discussion);
        if !implementation {
            updated.manual_sessions.push(new_root);
        }
        updated.tickets[0] = receipt;
        updated.tickets[0].revision.0 += 2;
        updated.tickets[0].status = if implementation {
            TicketState::ImplementationStarting
        } else {
            TicketState::DiscussionPreparing
        };
        updated.tickets[0].execution_command = Some(new_root);
        app.backend.emit_for_test(Event::Snapshot(Ok(updated)));
        let _ = draw(&mut app, vec![]);
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-history-skeleton")))
            .is_some());
        complete_session_archive_reads(&mut app);
        let text = draw(&mut app, vec![]);
        assert_eq!(app.tabs[0].root, new_root);
        assert_eq!(app.tabs[0].intent, Some(intent));
        assert!(app.dialog.is_none());
        assert_eq!(app.active_tab, 1);
        assert!(text.iter().any(|text| text == prompt), "{text:?}");
        assert!(app.tabs[0].archives.get(&new_root).is_none());
    }
}

#[test]
fn factory_and_read_only_sessions_do_not_offer_a_prompt_target() {
    for read_only in [true, false] {
        let mut app = fixture();
        let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        if read_only {
            snapshot.commands[0].agent_spec.as_mut().unwrap().read_only = true;
        } else {
            snapshot.session_closures.push(SessionClosure {
                request_id: RequestId::new(),
                root_command_id: root,
                last_command_id: root,
                session_id: agent_session_id(root),
                reason: "Closed".into(),
                closed_unix_ms: 1,
            });
        }
        app.open_session(project, root);
        let ctx = app.backend.context().clone();
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
        }
        assert!(
            app.session_prompts.contains_key(&root),
            "Blocked sessions keep the composer visible"
        );
        assert!(app.clipboard_image_target().is_none());
        assert!(
            app.settings.pending.is_empty(),
            "Opening the editor must not reactivate a session"
        );
        assert_eq!(
            app.snapshot.as_ref().unwrap().session_closures.len(),
            usize::from(!read_only)
        );
    }
}

#[test]
fn runner_start_failure_shows_concrete_cause_without_a_custom_message() {
    let mut app = fixture();
    let diagnostic =
        "Factory-OpenCode kann 127.0.0.1:44405 nicht öffnen: Address already in use (os error 98)";
    app.backend
        .emit_for_test(crate::backend::Event::LocalRunners(
            crate::local_runners::Report {
                runners: None,
                outcome: crate::local_runners::Outcome::Failed {
                    diagnostic: diagnostic.into(),
                    message: None,
                },
            },
        ));
    app.receive();
    assert_eq!(app.notices.last().unwrap().0, diagnostic);
    assert_eq!(app.notices.last().unwrap().2, crate::app::ToastKind::Error);
    assert_eq!(app.action_errors.last().unwrap().1, diagnostic);
}
