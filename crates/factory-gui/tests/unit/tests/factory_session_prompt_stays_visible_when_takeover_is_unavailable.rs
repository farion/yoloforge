#[test]
fn factory_session_prompt_stays_visible_when_takeover_is_unavailable() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for (status, read_only) in [
            (TicketState::Validating, false), (TicketState::ReworkQueued, false),
            (TicketState::Done, false), (TicketState::Validating, true),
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
            let draw = |app: &mut App, events| {
                ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events, ..Default::default()
                }, |ctx| app.draw_shell(ctx))
            };
            for _ in 0..3 { let _ = draw(&mut app, vec![]); }
            if read_only {
                // Factory agents use the informational footer, not a disabled
                // implementer composer that suggests they can be steered.
                assert!(!app.session_prompts.contains_key(&root));
                assert!(ctx.data(|d| d.get_temp::<egui::Rect>(
                    egui::Id::new(("test-session-prompt-submit", root)))).is_none());
                assert!(app.settings.pending.is_empty());
                continue;
            }
            app.session_prompts.get_mut(&root).expect("A blocked session must retain its prompt editor")
                .draft.prompt = "Mein Entwurf bleibt erreichbar.".into();
            let _ = draw(&mut app, vec![]);
            let panel = ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new(("test-session-prompt-panel", root)))).unwrap();
            let submit = ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
            assert!(panel.height() > 80.0 && panel.bottom() <= size.y);
            assert!(panel.contains_rect(submit));
            assert!(!ctx.data(|d| d.get_temp::<bool>(
                egui::Id::new(("test-session-prompt-enabled", root)))).unwrap());
            let editor = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-prompt"))).unwrap();
            let _ = draw(&mut app, click_events(editor.center()));
            let _ = draw(&mut app, vec![egui::Event::Text(" Weiter bearbeiten.".into())]);
            let _ = draw(&mut app, click_events(submit.center()));
            assert!(app.settings.pending.is_empty(), "Visibility must not bypass send authorization");
            assert_eq!(app.session_prompts[&root].draft.prompt, "Mein Entwurf bleibt erreichbar. Weiter bearbeiten.",
                "A phase lock disables sending, not editing the draft");
        }
    }
}

#[test]
fn review_blocked_continuation_keeps_chat_without_loading_the_root() {
    for (size, state, language) in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)]
        .into_iter().flat_map(|size| [TicketState::ValidationBlocked, TicketState::ValidationExhausted]
            .into_iter().flat_map(move |state| [crate::i18n::Language::German, crate::i18n::Language::English]
                .into_iter().map(move |language| (size, state, language))))
    {
        let mut app = fixture();
        crate::i18n::set_language(language);
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.extend([MANUAL_SESSION_CAPABILITY.into(), SESSION_CHAT_CAPABILITY.into()]);
        s.questions.clear();
        let current = &mut s.commands[0];
        let root = CommandId::new();
        current.state = CommandState::Succeeded;
        let spec = current.agent_spec.as_mut().unwrap();
        spec.defer_publication = true;
        spec.continuation = Some(SessionContinuation {
            root_command_id: root, previous_command_id: root,
        });
        let current = current.clone();
        s.tickets[0].execution_command = Some(current.id);
        s.tickets[0].status = state;
        s.tickets[0].routing_note = "Reviewer meldet nach drei Nacharbeiten weiterhin ein konkretes Problem.".into();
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
        assert!(!can_take_over_session(s, project, root), "Discarded sessions stay protected");
        s.session_closures.last_mut().unwrap().reason = "The session succeeded.".into();
        app.open_session(project, root);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default()
            }, |ctx| app.draw_shell(ctx))
        };
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        app.session_prompts.get_mut(&root).expect("Blocked review must not hide chat")
            .draft.prompt = "Weiter mit dem Interview.".into();
        let _ = draw(&mut app, vec![]);
        let submit = ctx.data(|d| d.get_temp::<egui::Rect>(
            egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
        assert!(ctx.data(|d| d.get_temp::<bool>(
            egui::Id::new(("test-session-prompt-enabled", root)))).unwrap());
        let _ = draw(&mut app, click_events(submit.center()));
        let [request] = app.settings.pending.as_slice() else { panic!("Expected one chat prompt"); };
        assert_eq!(request.path, format!("/v1/commands/{root}/manual-prompt"));
        assert_eq!(request.body["prompt"], "Weiter mit dem Interview.");
        assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].status, state,
            "Sending chat must not invent ManualHeld before the API receipt");
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn completed_factory_session_does_not_require_a_user_handoff() {
    for (state, ready) in [(TicketState::InProgress, true), (TicketState::ValidationExhausted, true),
        (TicketState::ValidationBlocked, true), (TicketState::Validating, false)] {
        let mut app = fixture();
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.extend([MANUAL_SESSION_CAPABILITY.into(), SESSION_CHAT_CAPABILITY.into()]);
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
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 760.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        let action = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(
            egui::Id::new(("test-manual-session-action", root))));
        assert!(action.is_none(), "Automatic implementation has no user takeover or handoff action");
        assert!(app.settings.pending.is_empty());
    }
}

#[test]
fn sending_followup_keeps_automatic_ownership_and_the_prompt_box_position() {
    for (from_intent, size) in [(true, egui::vec2(820.0, 560.0)), (false, egui::vec2(1360.0, 900.0))] {
        let mut app = fixture();
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        // Exercise the deferred manual-prompt fallback and its receipt, not the native queue.
        s.server_capabilities.extend([MANUAL_SESSION_CAPABILITY.into(), SESSION_CHAT_CAPABILITY.into()]);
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
        if from_intent { app.view_intent(ticket); } else { app.open_session(app.settings.project.unwrap(), root); }

    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let output = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default() }, |ctx| app.draw_shell(ctx));
            let mut text = Vec::new();
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let submit = || ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
        let enabled = || ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))).unwrap();
        let geometry = || ctx.data(|d| (
            d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-panel", root))).unwrap(),
            d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")).unwrap().1,
        ));
        for _ in 0..3 { draw(&mut app, vec![]); }
        let initial_geometry = geometry();
        assert!(enabled());
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = "Bitte berücksichtige auch Umlaute.".into();
        draw(&mut app, vec![]);
        assert!(app.settings.pending.is_empty(), "Typing alone must not take over");
        draw(&mut app, click_events(submit().center()));
        let [request] = app.settings.pending.as_slice() else { panic!("Expected one chat request"); };
        assert_eq!(request.path, format!("/v1/commands/{root}/manual-prompt"));
        assert_eq!(request.body["prompt"], "Bitte berücksichtige auch Umlaute.");
        let mut turn = manual_command_receipt(&first, "Bitte berücksichtige auch Umlaute.");
        app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(ManualPromptReceipt {
            command: turn.clone(), waiting_for_previous: true,
        }))));
        app.receive();
        for _ in 0..3 {
            let text = draw(&mut app, vec![]);
            assert!(!text.iter().any(|label| label == crate::tr!("An Factory übergeben")));
            assert_eq!(geometry(), initial_geometry);
        }
        assert!(!enabled(), "Only one chat prompt can wait behind a running turn");
        assert!(!app.snapshot.as_ref().unwrap().manual_sessions.contains(&root));
        assert_eq!(app.submitted_session_prompts(0).len(), 1, "Show the queued prompt exactly once");

        // A follow-up never creates a manual workflow action.
        let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        draw(&mut app, click_events(more.center()));
        let text = draw(&mut app, vec![]);
        assert!(!text.iter().any(|label| label == crate::tr!("An Factory übergeben")));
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
        draw(&mut app, vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None,
            pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]);
        let text = draw(&mut app, vec![]);
        assert!(!text.iter().any(|label| label == crate::tr!("An Factory übergeben")));
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = "Noch eine Änderung.".into();
        draw(&mut app, vec![]);
        let text = draw(&mut app, click_events(submit().center()));
        assert!(!text.iter().any(|label| label == crate::tr!("An Factory übergeben")),
            "Sending the next prompt hides handoff in the same frame");
        let text = draw(&mut app, vec![]);
        assert!(!text.iter().any(|label| label == crate::tr!("An Factory übergeben")),
            "A pending prompt must not offer handoff of the previous result");
        let request = app.settings.pending[0].id;
        app.backend.emit_for_test(crate::backend::Event::Request(request, Err(crate::backend::Failure {
            message: "Prompt rejected".into(), uncertain: false,
        })));
        app.receive();
        draw(&mut app, vec![]);
        assert!(app.settings.pending.is_empty());
        assert_eq!(app.session_prompts[&root].draft.prompt, "Noch eine Änderung.");
    }
}

#[test]
fn discussion_decision_footer_has_secondary_exits_without_replacing_send() {
    use crate::i18n::{set_language,Language};
    for language in [Language::German,Language::English] {
        set_language(language);
        for size in [egui::vec2(820.0,560.0),egui::vec2(1360.0,900.0)] {
            for implement in [true,false] {
                let mut app=fixture();
                set_language(language);
                let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
                s.server_capabilities.extend([DISCUSSION_CAPABILITY.into(),MANUAL_SESSION_CAPABILITY.into()]);
                s.questions.clear();
                let root=s.commands[0].id;
                let command=&mut s.commands[0];
                command.state=CommandState::Succeeded;
                command.agent_progress.as_mut().unwrap().phase=AgentPhase::Succeeded;
                // A question mark in prose cannot revoke a typed decision.
                command.agent_progress.as_mut().unwrap().summary="The agreed requirements are complete. Ready?".into();
                command.agent_spec.as_mut().unwrap().discussion=true;
                s.manual_sessions.push(root);
                s.tickets[0].execution_command=Some(root);
                s.tickets[0].status=TicketState::DiscussionNeedsDecision;
                s.tickets[0].routing_note=DISCUSSION_OPEN_NOTE.into();
                let ticket=s.tickets[0].id;
                app.view_intent(ticket);
                let ctx=app.backend.context().clone();
                let draw=|app:&mut App,events|ctx.run(egui::RawInput {
                    events,screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                    ..Default::default()
                },|ctx|app.draw_shell(ctx));
                for _ in 0..3 {let _=draw(&mut app,vec![]);}
                let output=draw(&mut app,vec![]);
                let control=|action|ctx.data(|d|d.get_temp::<(egui::Rect,bool)>(
                    egui::Id::new(("test-discussion-footer-action",root,action)))).unwrap();
                let submit=ctx.data(|d|d.get_temp::<egui::Rect>(
                    egui::Id::new(("test-session-prompt-submit",root)))).unwrap();
                let panel=ctx.data(|d|d.get_temp::<egui::Rect>(
                    egui::Id::new(("test-session-prompt-panel",root)))).unwrap();
                let (apply,close)=(control(true),control(false));
                assert!(apply.1 && close.1);
                for rect in [apply.0,close.0,submit] {assert!(panel.contains_rect(rect));}
                assert!(apply.0.right()<close.0.left() && close.0.right()<submit.left());
                assert!(apply.0.y_range().intersects(submit.y_range()) && close.0.y_range().intersects(submit.y_range()));
                for (rect,primary) in [(apply.0,false),(close.0,false),(submit,true)] {
                    let accented=output.shapes.iter().any(|shape|matches!(&shape.shape,
                        egui::Shape::Rect(r) if r.fill==crate::app::BLUE.gamma_multiply(0.7)
                            && r.rect.expand(1.0).contains_rect(rect)));
                    assert_eq!(accented,primary,"Only Send is the primary action");
                }
                assert!(app.settings.pending.is_empty(),"A completed discussion never approves itself");
                let _=draw(&mut app,click_events(control(implement).0.center()));
                let [request]=app.settings.pending.as_slice() else {panic!("Expected one explicit decision")};
                assert_eq!(request.path,format!("/v1/tasks/{ticket}/discussion"));
                assert_eq!(request.body["action"],if implement {"implement"} else {"close"});
                let _=draw(&mut app,vec![]);
                assert!(!control(true).1 && !control(false).1);
                assert!(!ctx.data(|d|d.get_temp::<bool>(
                    egui::Id::new(("test-session-prompt-enabled",root)))).unwrap());
                let _=draw(&mut app,click_events(control(implement).0.center()));
                assert_eq!(app.settings.pending.len(),1,"No duplicate decision while pending");
            }
        }
    }
    set_language(Language::German);
}

#[test]
fn discussion_footer_exits_require_a_finished_turn_without_questions_and_preserve_drafts() {
    for case in ["running","native-question","plain-question","unknown","empty-summary","draft"] {
        let mut app=fixture();
        let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.extend([DISCUSSION_CAPABILITY.into(),MANUAL_SESSION_CAPABILITY.into()]);
        if case!="native-question" {s.questions.clear();}
        let root=s.commands[0].id;
        let c=&mut s.commands[0];
        c.state=CommandState::Succeeded;
        c.agent_progress.as_mut().unwrap().phase=AgentPhase::Succeeded;
        c.agent_progress.as_mut().unwrap().summary="Requirements agreed.".into();
        c.agent_spec.as_mut().unwrap().discussion=true;
        match case {
            "running"=>{c.state=CommandState::Accepted;c.agent_progress.as_mut().unwrap().phase=AgentPhase::Running;},
            "unknown"=>{c.state=CommandState::Accepted;c.agent_progress.as_mut().unwrap().phase=AgentPhase::Unknown;},
            "plain-question"=>c.agent_progress.as_mut().unwrap().summary="Welche Variante möchtest du?".into(),
            "empty-summary"=>c.agent_progress.as_mut().unwrap().summary.clear(),
            _=>{},
        }
        s.manual_sessions.push(root);
        s.tickets[0].execution_command=Some(root);
        s.tickets[0].routing_note=DISCUSSION_OPEN_NOTE.into();
        s.tickets[0].status = match case {
            "draft" => TicketState::DiscussionNeedsDecision,
            "running" => TicketState::DiscussionRunning,
            "unknown" | "empty-summary" => TicketState::DiscussionWaitingRunner,
            _ => TicketState::DiscussionNeedsReply,
        };
        let ticket=s.tickets[0].id;
        app.view_intent(ticket);
        let ctx=app.backend.context().clone();
        let draw=|app:&mut App,events|ctx.run(egui::RawInput {
            events,screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(820.0,560.0))),
            ..Default::default()
        },|ctx|app.draw_shell(ctx));
        for _ in 0..3 {let _=draw(&mut app,vec![]);}
        if case=="draft" {app.session_prompts.get_mut(&root).unwrap().draft.prompt="Noch nicht gesendeter Entwurf".into();}
        let output=draw(&mut app,vec![]);
        if case=="draft" {
            for implement in [true,false] {
                let (rect,enabled)=ctx.data(|d|d.get_temp::<(egui::Rect,bool)>(
                    egui::Id::new(("test-discussion-footer-action",root,implement)))).unwrap();
                assert!(!enabled);
                let reason=crate::tr!("Sende deinen Entwurf zuerst oder leere das Eingabefeld.");
                assert_hover_tooltip(&ctx,rect.center(),reason,|events|draw(&mut app,events));
                let _=draw(&mut app,click_events(rect.center()));
                assert!(app.settings.pending.is_empty());
            }
            if case=="draft" {
                assert_eq!(app.session_prompts[&root].draft.prompt,"Noch nicht gesendeter Entwurf");
            }
        } else {
            let mut labels=vec![];
            for shape in output.shapes {shape_text(&shape.shape,&mut labels);}
            assert!(!labels.iter().any(|label|label==crate::tr!("Umsetzen") || label==crate::tr!("Abschließen")),"{case}");
            assert!(app.settings.pending.is_empty());
        }
    }
}

#[test]
fn discussion_footer_offline_actions_explain_the_disabled_state() {
    let app=fixture();
    let ctx=app.backend.context().clone();
    let root=app.snapshot.as_ref().unwrap().commands[0].id;
    let blocked=crate::design::offline(false);
    let draw=|events|ctx.run(egui::RawInput {events,
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(820.0,560.0))),
        ..Default::default()
    },|ctx| {
        egui::CentralPanel::default().show(ctx,|ui| {
            let mut footer=crate::dialogs::SessionPromptFooter::default();
            footer.discussion=Some((root,blocked));
            let (_,submit)=crate::dialogs::session_prompt_bar(ui,root,&mut footer,blocked,|ui|ui.label("Draft"));
            assert!(!submit.enabled());
            assert!(footer.discussion_action.is_none());
            footer.paint(false);
        });
    });
    for _ in 0..3 {let _=draw(vec![]);}
    for implement in [true,false] {
        let (rect,enabled)=ctx.data(|d|d.get_temp::<(egui::Rect,bool)>(
            egui::Id::new(("test-discussion-footer-action",root,implement)))).unwrap();
        assert!(!enabled);
        assert_hover_tooltip(&ctx,rect.center(),blocked.unwrap(),draw);
        let _=draw(click_events(rect.center()));
    }
}

#[test]
fn completed_discussion_needs_a_decision_and_keeps_explicit_menu_actions() {
    for (main, action, size) in [
        (true, "implement", egui::vec2(1360.0, 900.0)),
        (false, "close", egui::vec2(820.0, 560.0)),
    ] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.projects[0].key = "PARITY".into();
        snapshot.server_capabilities.push(DISCUSSION_CAPABILITY.into());
        snapshot.questions.clear();
        let root = snapshot.commands[0].id;
        snapshot.commands[0].agent_spec.as_mut().unwrap().discussion = true;
        snapshot.commands[0].state = CommandState::Accepted;
        snapshot.manual_sessions.push(root);
        let ticket = &mut snapshot.tickets[0];
        ticket.key = "PARITY-42".into();
        ticket.execution_command = Some(root);
        ticket.status = TicketState::DiscussionRunning;
        ticket.routing_note = DISCUSSION_OPEN_NOTE.into();
        let ticket = ticket.id;
        app.view_intent(ticket);
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let control = |main| ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(
            egui::Id::new(("test-discussion-action", main)))).unwrap();
        let texts = |output: &egui::FullOutput| {
            let mut text = Vec::new();
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let _ = draw(&mut app, vec![]);
        let before_menu = texts(&draw(&mut app, vec![]));
        for label in [crate::tr!("Umsetzung starten"), crate::tr!("Umsetzung einreihen"), crate::tr!("Ohne Umsetzung abschließen")] {
            assert!(!before_menu.iter().any(|text| text == label), "Unexpected {label}");
        }
        assert!(before_menu.iter().any(|text| text == crate::tr!("Diskussion")),
            "The discussion phase remains available above the transcript");
        assert!(!before_menu.iter().any(|text| text.contains(crate::tr!("OpenCode · schreibgeschützt"))));
        assert!(before_menu.iter().any(|label| label.starts_with("PARITY-42:")),
            "The server's Intent reference, not a bare project key, identifies the conversation");
        let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        assert!(!control(true).1 && !control(false).1);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::DiscussionNeedsDecision;
        for _ in 0..2 { let _ = draw(&mut app, vec![]); }
        let completed_turn = draw(&mut app, vec![]);
        let text = texts(&completed_turn);
        assert!(!text.iter().any(|label| label == crate::tr!("Umsetzung starten")));
        assert!(!text.iter().any(|label| label == crate::tr!("Diskussion: Umsetzung einreihen")));
        assert!(text.iter().any(|label| label == crate::model::intent_status_label(TicketState::DiscussionNeedsDecision)));
        let panel = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-panel", root)))).unwrap();
        let title = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-title"))).unwrap();
        let pill = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-title-pill"))).unwrap();
        assert!(title.right() < pill.left() && pill.right() < more.left());
        assert!(title.y_range().intersects(more.y_range()));
        assert!(pill.height() < more.height(), "The status pill must not stretch to the height of the header controls: {pill:?}");
        assert!((pill.center().y - title.center().y).abs() <= 1.0, "The status pill must be vertically centered on the title: {pill:?} vs {title:?}");
        assert!(control(true).1 && control(false).1, "Completed discussion must offer both exits");
        {
            let (_, transcript) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
            let submit = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
            let editor = completed_turn.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Vec(shapes) => match shapes.as_slice() {
                    [egui::Shape::Rect(surface), egui::Shape::Rect(accent)]
                        if panel.contains_rect(surface.rect) && accent.rect.width() == 6.0 => Some(surface.rect),
                    _ => None,
                },
                _ => None,
            }).expect("The prompt field must be visible in the tab");
            let (indicator, active) = opencode_indicator(&ctx);
            assert!(!active);
            assert!(panel.contains_rect(submit) && editor.bottom() <= submit.top());
            assert!((editor.right() - submit.right()).abs() <= 1.0, "{editor:?} vs {submit:?}");
            assert!((indicator.left() - editor.left()).abs() <= 1.0 && editor.bottom() <= indicator.top());
            assert!(indicator.y_range().intersects(submit.y_range()));
            assert!(text.iter().any(|label| label == crate::tr!("Senden")));
            assert!(completed_turn.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.fill == crate::app::BLUE.gamma_multiply(0.7)
                    && rect.rect.expand(1.0).contains_rect(submit))));
            let phase = ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new(("test-session-role", "Discussion")))).unwrap();
            assert!((transcript.top() - phase.bottom()).abs() <= 1.0,
                "No extra strip between phase tabs and transcript: {transcript:?} vs {phase:?}");
            assert!(completed_turn.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.fill == egui::Color32::BLACK
                    && rect.rect.expand(1.0).contains_rect(transcript)
                    && rect.rect.expand(1.0).contains_rect(panel))));
        }
        assert_eq!(text.iter().filter(|label| *label == crate::tr!("Umsetzung einreihen")).count(), 1);
        assert_eq!(text.iter().filter(|label| *label == crate::tr!("Ohne Umsetzung abschließen")).count(), 1);
        assert!(!text.iter().any(|label| matches!(label.as_str(), "Diskussion abschließen" | "Close discussion")
            || label.starts_with(crate::tr!("Jetzt implementieren"))));
        let _ = draw(&mut app, click_events(control(main).0.center()));
        let [request] = app.settings.pending.as_slice() else { panic!("Expected one discussion request") };
        assert_eq!(request.path, format!("/v1/tasks/{ticket}/discussion"));
        assert_eq!(request.body["action"], action);
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        assert!(!control(true).1 && !control(false).1);
    }
}

#[test]
fn discussion_options_without_a_native_form_accept_a_reply_not_implementation() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.extend([DISCUSSION_CAPABILITY.into(), MANUAL_SESSION_CAPABILITY.into()]);
        snapshot.questions.clear();
        let root = snapshot.commands[0].id;
        let command = &mut snapshot.commands[0];
        command.state = CommandState::Succeeded;
        command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        command.agent_progress.as_mut().unwrap().summary =
            "Drei Möglichkeiten. Welche Variante möchtest du?".into();
        let spec = command.agent_spec.as_mut().unwrap();
        spec.discussion = true;
        spec.read_only = true;
        spec.prompt = "Was für Möglichkeiten siehst du?".into();
        spec.user_prompt = Some(spec.prompt.clone());
        snapshot.manual_sessions.push(root);
        snapshot.tickets[0].execution_command = Some(root);
        snapshot.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
        snapshot.tickets[0].status = TicketState::DiscussionNeedsReply;
        let ticket = snapshot.tickets[0].id;
        app.view_intent(ticket);
        app.tabs[0].archives.insert(root, vec![Arc::new(ArchivedMessage {
            sequence: 1, sample_revision: 1, captured_unix_ms: 1,
            message: json!({"id":"msg_options","type":"assistant","finish":"stop",
                "text":"Drei Möglichkeiten: beim Scrollen nachladen, serverseitig suchen oder nach Datum filtern. Welche Variante möchtest du?"}),
        })]);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|label| label == crate::model::intent_status_label(TicketState::DiscussionNeedsReply)));
        assert!(!text.iter().any(|label| label == crate::tr!("Umsetzung starten")
            || label == crate::tr!("Diskussion: Umsetzung einreihen")
            || label == crate::tr!("Umsetzen") || label == crate::tr!("Abschließen")));
        assert!(app.settings.pending.is_empty(), "A proposal must not trigger implementation");
        let reply = "Bitte die Vor- und Nachteile der drei Varianten zuerst erklären.";
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = reply.into();
        let _ = draw(&mut app, vec![]);
        let send = ctx.data(|data| data.get_temp::<egui::Rect>(
            egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
        let _ = draw(&mut app, click_events(send.center()));
        let [request] = app.settings.pending.as_slice() else { panic!("Expected exactly one discussion reply"); };
        assert_eq!(request.path, format!("/v1/commands/{root}/manual-prompt"));
        assert_eq!(request.body["prompt"], reply);
        assert!(request.body.get("action").is_none());
    }
}

#[test]
fn discussion_implementation_automatically_opens_the_delayed_run_and_renders_its_history() {
    use crate::backend::{ArchiveRead, Event};

    for (size, _wraps) in [(egui::vec2(640.0, 560.0), true), (egui::vec2(1360.0, 900.0), false)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(DISCUSSION_CAPABILITY.into());
        snapshot.questions.clear();
        let discussion = &mut snapshot.commands[0];
        let discussion_root = discussion.id;
        discussion.state = CommandState::Succeeded;
        discussion.agent_spec.as_mut().unwrap().discussion = true;
        snapshot.manual_sessions.push(discussion_root);
        snapshot.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
        snapshot.tickets[0].status = TicketState::DiscussionNeedsDecision;
        let intent_prompt = "Prompt der Umsetzung ".repeat(5).trim_end().to_owned();
        snapshot.tickets[0].prompt = Some(intent_prompt.clone());
        let stale = snapshot.clone();
        let mut receipt = stale.tickets[0].clone();
        let ticket = receipt.id;

        app.view_intent(ticket);
        let discussion_history="Bisherige Diskussion mit allen Fragen und Antworten.";
        app.tabs[0].archives.insert(discussion_root,vec![Arc::new(ArchivedMessage {
            sequence:10,sample_revision:1,captured_unix_ms:1,
            message:json!({"id":"discussion-answer","type":"assistant","text":discussion_history}),
        })]);
        app.tabs[0].initialized.insert(discussion_root);
        app.tabs[0].statuses.insert(discussion_root,ArchiveStatus {session_id:agent_session_id(discussion_root),
            revision:1,captured_unix_ms:1,final_scan_complete:true});
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| {
            ctx.run(egui::RawInput {
                events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| app.update(ctx))
        };
        let draw = |app: &mut App, events| {
            let mut text = vec![];
            for shape in render(app, events).shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let displayed_root = |app: &App| {
            assert!(app.dialog.is_none());
            app.tabs[app.active_tab - 1].root
        };
        let _ = draw(&mut app, vec![]);
        let _ = draw(&mut app, vec![]);
        let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        let (button, enabled) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(
            egui::Id::new(("test-discussion-action", true)))).unwrap();
        assert!(enabled);
        let _ = draw(&mut app, click_events(button.center()));
        let request = app.settings.pending[0].id;
        assert_eq!(displayed_root(&app), discussion_root, "Wait for the server to confirm");

        receipt.revision.0 += 1;
        receipt.status = TicketState::ImplementationQueued;
        receipt.execution_command = None;
        receipt.routing_note = IMPLEMENT_DISCUSSION.into();
        app.backend.emit_for_test(Event::Request(request, Ok(json!(receipt))));
        let _ = draw(&mut app, vec![]);
        let waiting_root = displayed_root(&app);
        assert_eq!(waiting_root, discussion_root,"Keep the native discussion while implementation is prepared");
        app.set_page(Page::Overview);
        app.view_intent(ticket);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(displayed_root(&app), waiting_root);
        let waiting = render(&mut app, vec![]);
        let (_prompt, viewport) = waiting.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == discussion_history => Some((text, shape.clip_rect)),
            _ => None,
        }).expect("The existing discussion must remain visible while waiting");
        assert!(!waiting.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(text)
            if text.galley.job.text==intent_prompt)),"Do not replace the conversation with the original prompt");
        let (indicator, active) = opencode_indicator(&ctx);
        assert!(active && indicator.top() >= viewport.bottom());
        let submit_id = egui::Id::new(("test-session-prompt-submit", waiting_root));
        let submit = ctx.data(|d| d.get_temp::<egui::Rect>(submit_id)).unwrap();
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", waiting_root)))), Some(false));
        let _ = draw(&mut app, click_events(submit.center()));
        assert!(app.settings.pending.is_empty());

        app.backend.emit_for_test(Event::Snapshot(Ok(stale.clone())));
        let _ = draw(&mut app, vec![]);
        assert_eq!(displayed_root(&app), waiting_root, "An old snapshot must not reopen the discussion");

        let mut updated = stale;
        let mut stream = updated.streams[0].clone();
        stream.id = StreamId::new();
        updated.streams[0].ticket_ids.clear();
        updated.streams.push(stream.clone());
        updated.manual_sessions.clear();
        updated.tickets[0] = receipt;
        updated.tickets[0].revision.0 += 1;
        let mut preparation = updated.commands[0].clone();
        preparation.id = CommandId::new();
        preparation.stream_id = stream.id;
        preparation.kind = CommandKind::PrepareWorkspace;
        preparation.agent_spec = None;
        preparation.agent_progress = None;
        updated.tickets[0].execution_command = Some(preparation.id);
        updated.commands.push(preparation);
        app.backend.emit_for_test(Event::Snapshot(Ok(updated.clone())));
        let _ = draw(&mut app, vec![]);
        assert_eq!(displayed_root(&app), waiting_root, "Workspace preparation is not an OpenCode run");
        assert!(app.tabs.iter().find(|tab| tab.root == waiting_root).unwrap().loading.is_empty());

        let mut implementer = updated.commands[0].clone();
        let implementation_root = CommandId::new();
        implementer.id = implementation_root;
        implementer.stream_id = stream.id;
        implementer.state = CommandState::Pending;
        implementer.agent_spec.as_mut().unwrap().discussion = false;
        implementer.agent_progress = None;
        updated.tickets[0].revision.0 += 1;
        updated.tickets[0].status = TicketState::InProgress;
        updated.tickets[0].execution_command = Some(implementation_root);
        updated.commands.push(implementer);
        app.backend.emit_for_test(Event::Snapshot(Ok(updated.clone())));
        let _ = draw(&mut app, vec![]);
        assert_eq!(displayed_root(&app), waiting_root);

        updated.commands.last_mut().unwrap().state = CommandState::Accepted;
        app.tabs[0].next_poll=std::time::Instant::now();
        app.backend.emit_for_test(Event::Snapshot(Ok(updated)));
        let _ = draw(&mut app, vec![]);
        assert_eq!(displayed_root(&app), discussion_root,"Acceptance alone is not native output");
        assert_eq!(app.tabs.len(), 1);
        let tab = &app.tabs[0];
        let (archive_request, mode) = tab.loading[&implementation_root];
        assert_eq!(mode, ArchiveRead::Latest);
        app.backend.emit_for_test(Event::Archive(implementation_root,archive_request,mode,Ok(Box::new(ArchiveWindow {
            status:None,entries:vec![],next_after:0,next_before:None,latest_sequence:0,
            more_newer:false,positions:Default::default(),
        }))));
        let text=draw(&mut app,vec![]);
        assert_eq!(displayed_root(&app),discussion_root,"An empty initial archive is not a reason to clear history");
        assert!(text.iter().any(|text|text==discussion_history));
        app.tabs[0].next_poll=std::time::Instant::now();
        let _=draw(&mut app,vec![]);
        let (archive_request,mode)=app.tabs[0].loading[&implementation_root];
        assert_eq!(mode,ArchiveRead::Newer(0));
        let history = "Implementer prüft die vorhandene Projektstruktur.";
        app.backend.emit_for_test(Event::Archive(implementation_root, archive_request, mode, Ok(Box::new(ArchiveWindow {
            status: None,
            entries: vec![
                ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 9,
                    message: json!({"id":"first-prompt", "type":"user", "text":intent_prompt}) },
                ArchivedMessage { sequence: 2, sample_revision: 1, captured_unix_ms: 10,
                    message: json!({"id":"first-reply", "type":"assistant", "text":history, "finish":"stop"}) },
            ],
            next_after: 2, next_before: None, latest_sequence: 2, more_newer: false, positions: Default::default(),
        }))));
        let _ = draw(&mut app, vec![]);
        let text = draw(&mut app, vec![]);
        assert_eq!(displayed_root(&app),implementation_root);
        assert_eq!(app.tabs[0].selected_execution,Some(implementation_root));
        assert!(text.iter().any(|text| text == history), "{text:?}");
        assert!(!text.iter().any(|text|text==discussion_history),"Different native phases are not silently mixed");
        assert_eq!(text.iter().filter(|text| *text == &intent_prompt).count(), 1, "Show only the archived prompt after assignment");
        let phase=ctx.data(|data|data.get_temp::<egui::Rect>(
            egui::Id::new(("test-session-role","Discussion")))).expect("Discussion remains a reachable phase");
        let _=draw(&mut app,click_events(phase.center()));
        assert_eq!(displayed_root(&app),discussion_root);
        let text=draw(&mut app,vec![]);
        assert!(text.iter().any(|text|text==discussion_history),"Returning to discussion preserves loaded messages");
        assert!(app.settings.pending.is_empty(), "Switching views must not submit another write");
    }
}
