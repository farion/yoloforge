#[test]
fn factory_session_prompt_stays_visible_when_takeover_is_unavailable() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for (status, read_only) in [
            (TicketState::Validating, false),
            (TicketState::ReworkQueued, false),
            (TicketState::Done, false),
            (TicketState::Validating, true),
        ] {
            let mut app = fixture();
            app.online = true;
            let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
            s.server_capabilities.push(SESSION_CHAT_CAPABILITY.into());
            s.questions.clear();
            s.commands[0].state = CommandState::Succeeded;
            s.commands[0].agent_spec.as_mut().unwrap().read_only = read_only;
            if read_only {
                s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
            }
            s.commands[0].agent_spec.as_mut().unwrap().defer_publication = false;
            s.commands[0].workspace_spec = None;
            let root = s.commands[0].id;
            let project = s.tickets[0].project_id;
            s.tickets[0].execution_command = Some(root);
            s.tickets[0].status = status;
            assert!(!can_take_over_session(s, project, root));
            app.open_session(project, root);
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| shell_frame(app, size, events);
            for _ in 0..3 {
                let _ = draw(&mut app, vec![]);
            }
            if read_only {
                // Factory agents use the informational footer, not a disabled
                // implementer composer that suggests they can be steered.
                assert!(!app.session_prompts.contains_key(&root));
                assert!(ctx
                    .data(|d| d.get_temp::<egui::Rect>(egui::Id::new((
                        "test-session-prompt-submit",
                        root
                    ))))
                    .is_none());
                assert!(app.settings.pending.is_empty());
                continue;
            }
            app.session_prompts
                .get_mut(&root)
                .expect("A blocked session must retain its prompt editor")
                .draft
                .prompt = "Mein Entwurf bleibt erreichbar.".into();
            let _ = draw(&mut app, vec![]);
            let panel = ctx
                .data(|d| {
                    d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-panel", root)))
                })
                .unwrap();
            let submit = ctx
                .data(|d| {
                    d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))
                })
                .unwrap();
            assert!(panel.height() > 80.0 && panel.bottom() <= size.y);
            assert!(panel.contains_rect(submit));
            assert!(!ctx
                .data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root))))
                .unwrap());
            let editor = ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-prompt")))
                .unwrap();
            let _ = draw(&mut app, click_events(editor.center()));
            let _ = draw(
                &mut app,
                vec![egui::Event::Text(" Weiter bearbeiten.".into())],
            );
            let _ = draw(&mut app, click_events(submit.center()));
            assert!(
                app.settings.pending.is_empty(),
                "Visibility must not bypass send authorization"
            );
            assert_eq!(
                app.session_prompts[&root].draft.prompt,
                "Mein Entwurf bleibt erreichbar. Weiter bearbeiten.",
                "A phase lock disables sending, not editing the draft"
            );
        }
    }
}

#[test]
fn review_blocked_continuation_keeps_chat_without_loading_the_root() {
    for (size, state, language) in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)]
        .into_iter()
        .flat_map(|size| {
            [
                TicketState::ValidationBlocked,
                TicketState::ValidationExhausted,
            ]
            .into_iter()
            .flat_map(move |state| {
                [
                    crate::i18n::Language::German,
                    crate::i18n::Language::English,
                ]
                .into_iter()
                .map(move |language| (size, state, language))
            })
        })
    {
        let mut app = fixture();
        crate::i18n::set_language(language);
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.extend([
            MANUAL_SESSION_CAPABILITY.into(),
            SESSION_CHAT_CAPABILITY.into(),
        ]);
        s.questions.clear();
        let current = &mut s.commands[0];
        let root = CommandId::new();
        current.state = CommandState::Succeeded;
        let spec = current.agent_spec.as_mut().unwrap();
        spec.defer_publication = true;
        spec.continuation = Some(SessionContinuation {
            root_command_id: root,
            previous_command_id: root,
        });
        let current = current.clone();
        s.tickets[0].execution_command = Some(current.id);
        s.tickets[0].status = state;
        s.tickets[0].routing_note =
            "Reviewer meldet nach drei Nacharbeiten weiterhin ein konkretes Problem.".into();
        s.session_closures.push(SessionClosure {
            request_id: RequestId::new(),
            root_command_id: root,
            last_command_id: current.id,
            session_id: current.session_id(),
            reason: "The session succeeded and recorded the agreed companion behavior.".into(),
            closed_unix_ms: current.created_unix_ms + 1,
        });
        let project = app.settings.project.unwrap();
        assert!(can_take_over_session(s, project, root));
        s.session_closures.last_mut().unwrap().reason = DISCARDED_SESSION_REASON.into();
        assert!(
            !can_take_over_session(s, project, root),
            "Discarded sessions stay protected"
        );
        s.session_closures.last_mut().unwrap().reason = "The session succeeded.".into();
        app.open_session(project, root);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| shell_frame(app, size, events);
        for _ in 0..3 {
            let _ = draw(&mut app, vec![]);
        }
        app.session_prompts
            .get_mut(&root)
            .expect("Blocked review must not hide chat")
            .draft
            .prompt = "Weiter mit dem Interview.".into();
        let _ = draw(&mut app, vec![]);
        let submit = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root))))
            .unwrap();
        assert!(ctx
            .data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root))))
            .unwrap());
        let _ = draw(&mut app, click_events(submit.center()));
        let [request] = app.settings.pending.as_slice() else {
            panic!("Expected one chat prompt");
        };
        assert_eq!(request.path, format!("/v1/commands/{root}/manual-prompt"));
        assert_eq!(request.body["prompt"], "Weiter mit dem Interview.");
        assert_eq!(
            app.snapshot.as_ref().unwrap().tickets[0].status,
            state,
            "Sending chat must not invent ManualHeld before the API receipt"
        );
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn completed_factory_session_does_not_require_a_user_handoff() {
    for (state, ready) in [
        (TicketState::InProgress, true),
        (TicketState::ValidationExhausted, true),
        (TicketState::ValidationBlocked, true),
        (TicketState::Validating, false),
    ] {
        let mut app = fixture();
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.extend([
            MANUAL_SESSION_CAPABILITY.into(),
            SESSION_CHAT_CAPABILITY.into(),
        ]);
        s.questions.clear();
        s.manual_sessions.clear();
        let command = &mut s.commands[0];
        command.state = CommandState::Succeeded;
        command.agent_spec.as_mut().unwrap().defer_publication = true;
        let mut agent = command.agent_progress.clone().unwrap();
        agent.phase = AgentPhase::Succeeded;
        agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved");
        command.result = Some(CommandOutput::Agent { agent });
        let root = command.id;
        s.tickets[0].execution_command = Some(root);
        s.tickets[0].status = state;
        assert_eq!(can_offer_handoff(s, root), ready);
        app.open_session(app.settings.project.unwrap(), root);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1024.0, 760.0), events);
        for _ in 0..3 {
            let _ = draw(&mut app, vec![]);
        }
        let more = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more")))
            .unwrap();
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        let action = ctx.data(|d| {
            d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-manual-session-action", root)))
        });
        assert!(
            action.is_none(),
            "Automatic implementation has no user takeover or handoff action"
        );
        assert!(app.settings.pending.is_empty());
    }
}

#[test]
fn sending_followup_keeps_automatic_ownership_and_the_prompt_box_position() {
    for (from_intent, size) in [
        (true, egui::vec2(820.0, 560.0)),
        (false, egui::vec2(1360.0, 900.0)),
    ] {
        let mut app = fixture();
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        // Exercise the deferred manual-prompt fallback and its receipt, not the native queue.
        s.server_capabilities.extend([
            MANUAL_SESSION_CAPABILITY.into(),
            SESSION_CHAT_CAPABILITY.into(),
        ]);
        s.questions.clear();
        let first = &mut s.commands[0];
        first.state = CommandState::Accepted;
        first.agent_spec.as_mut().unwrap().defer_publication = true;
        first.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let first = first.clone();
        let root = first.id;
        s.tickets[0].execution_command = Some(root);
        s.tickets[0].status = TicketState::InProgress;
        let ticket = s.tickets[0].id;
        if from_intent {
            app.view_intent(ticket);
        } else {
            app.open_session(app.settings.project.unwrap(), root);
        }

        complete_session_archive_reads(&mut app);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let output = shell_frame(app, size, events);
            frame_text(&output)
        };
        let submit = || {
            ctx.data(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))
            })
            .unwrap()
        };
        let enabled = || {
            ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root))))
                .unwrap()
        };
        let geometry = || {
            ctx.data(|d| {
                (
                    d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-panel", root)))
                        .unwrap(),
                    d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))
                        .unwrap()
                        .1,
                )
            })
        };
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        let initial_geometry = geometry();
        assert!(enabled());
        app.session_prompts.get_mut(&root).unwrap().draft.prompt =
            "Bitte berücksichtige auch Umlaute.".into();
        draw(&mut app, vec![]);
        assert!(
            app.settings.pending.is_empty(),
            "Typing alone must not take over"
        );
        draw(&mut app, click_events(submit().center()));
        let [request] = app.settings.pending.as_slice() else {
            panic!("Expected one chat request");
        };
        assert_eq!(request.path, format!("/v1/commands/{root}/manual-prompt"));
        assert_eq!(request.body["prompt"], "Bitte berücksichtige auch Umlaute.");
        let mut turn = manual_command_receipt(&first, "Bitte berücksichtige auch Umlaute.");
        app.backend.emit_for_test(crate::backend::Event::Request(
            request.id,
            Ok(json!(ManualPromptReceipt {
                command: turn.clone(),
                waiting_for_previous: true,
            })),
        ));
        app.receive();
        for _ in 0..3 {
            let text = draw(&mut app, vec![]);
            assert!(!text
                .iter()
                .any(|label| label == crate::tr!("An Factory übergeben")));
            assert_eq!(geometry(), initial_geometry);
        }
        assert!(
            !enabled(),
            "Only one chat prompt can wait behind a running turn"
        );
        assert!(!app
            .snapshot
            .as_ref()
            .unwrap()
            .manual_sessions
            .contains(&root));
        assert_eq!(
            app.submitted_session_prompts(0).len(),
            1,
            "Show the queued prompt exactly once"
        );

        // A follow-up never creates a manual workflow action.
        let more = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more")))
            .unwrap();
        draw(&mut app, click_events(more.center()));
        let text = draw(&mut app, vec![]);
        assert!(!text
            .iter()
            .any(|label| label == crate::tr!("An Factory übergeben")));
        assert_eq!(geometry(), initial_geometry);

        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.deferred_manual_turns.clear();
        s.commands[0].state = CommandState::Succeeded;
        turn.state = CommandState::Succeeded;
        let mut agent = first.agent_progress.clone().unwrap();
        agent.phase = AgentPhase::Succeeded;
        agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nWorktree snapshot ready.");
        turn.result = Some(CommandOutput::Agent { agent });
        s.tickets[0].execution_command = Some(turn.id);
        s.tickets[0].status = TicketState::InProgress;
        s.commands.push(turn);
        draw(&mut app, vec![]);
        assert!(enabled());
        // Completion also keeps the workflow automatic.
        draw(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let text = draw(&mut app, vec![]);
        assert!(!text
            .iter()
            .any(|label| label == crate::tr!("An Factory übergeben")));
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = "Noch eine Änderung.".into();
        draw(&mut app, vec![]);
        let text = draw(&mut app, click_events(submit().center()));
        assert!(
            !text
                .iter()
                .any(|label| label == crate::tr!("An Factory übergeben")),
            "Sending the next prompt hides handoff in the same frame"
        );
        let text = draw(&mut app, vec![]);
        assert!(
            !text
                .iter()
                .any(|label| label == crate::tr!("An Factory übergeben")),
            "A pending prompt must not offer handoff of the previous result"
        );
        let request = app.settings.pending[0].id;
        app.backend.emit_for_test(crate::backend::Event::Request(
            request,
            Err(crate::backend::Failure {
                message: "Prompt rejected".into(),
                uncertain: false,
            }),
        ));
        app.receive();
        draw(&mut app, vec![]);
        assert!(app.settings.pending.is_empty());
        assert_eq!(
            app.session_prompts[&root].draft.prompt,
            "Noch eine Änderung."
        );
    }
}
