#[test]
fn legacy_intent_tab_has_a_separate_history_dialog_and_is_reused() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = app.fixture_without_questions();
        let root = snapshot.commands[0].id;
        snapshot.manual_sessions.push(root);
        snapshot.commands[0].state = CommandState::Succeeded;
        let id = snapshot.tickets[0].id;
        snapshot.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
        snapshot.tickets[0].title = "Ein sehr langer Intent-Titel ".repeat(12);
        let mut related = snapshot.tickets[0].clone();
        related.id = TicketId::new();
        related.title = "Zweiter Intent".into();
        snapshot.tickets.push(related);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            ctx.run(frame_input(size, events), |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            })
        };
        let rect = |id| {
            ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(id)))
                .unwrap()
        };
        let texts = frame_text;

        app.view_intent(id);
        complete_session_archive_reads(&mut app);
        let _ = draw(&mut app, vec![]);
        assert!(app.dialog.is_none());
        let outer_gap = crate::design::DIALOG_OUTER_GAP;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size).shrink(outer_gap - 1.0);
        let output = draw(&mut app, vec![]);
        assert!(!texts(&output).iter().any(|text| text == "Zweiter Intent"));
        assert!(texts(&output)
            .iter()
            .any(|text| text == Page::Tasks.title()));
        let title = rect("test-intent-title");
        let pill = rect("test-intent-title-pill");
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.pos == title.min
                && text.galley.job.sections[0].format.font_id == egui::FontId::proportional(crate::design::PAGE_TITLE_FONT_SIZE)
                && text.galley.rows.len() == 1
                && text.galley.elided
        )), "The OpenCode tab uses a compact title at {size:?}");
        assert!(title.right() < pill.left() && pill.right() < rect("test-session-more").left());
        assert!(title.y_range().intersects(pill.y_range()));
        let more = rect("test-session-more");
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-history-button")))
            .is_none());
        let submit = ctx
            .data(|data| {
                data.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))
            })
            .unwrap();
        let (_, transcript) = ctx
            .data(|data| {
                data.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))
            })
            .unwrap();
        let surface = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill.r() == 0 && rect.fill.g() == 0 && rect.fill.b() == 0 && rect.fill.a() > 0
                && rect.rect.expand(1.0).contains_rect(transcript) && rect.rect.expand(1.0).contains_rect(submit)
                && (rect.rect.left() - transcript.left()).abs() <= 1.0 => Some(rect.rect),
            _ => None,
        }).unwrap_or_else(|| panic!("The transcript {transcript:?} and composer {submit:?} should share one black surface; found {:?}",
            output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill.r() == 0 && rect.fill.g() == 0 && rect.fill.b() == 0 && rect.fill.a() > 0 => Some(rect.rect),
                _ => None,
            }).collect::<Vec<_>>()));
        let editor_surface = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Vec(shapes) => match shapes.as_slice() {
                    [egui::Shape::Rect(surface), egui::Shape::Rect(accent)]
                        if accent.rect.width() == 6.0
                            && surface.rect.top() >= transcript.bottom() - 1.0
                            && accent.rect.left_top() == surface.rect.left_top()
                            && accent.rect.bottom() == surface.rect.bottom() =>
                    {
                        Some(surface.rect)
                    }
                    _ => None,
                },
                _ => None,
            })
            .expect("Prompt editor should be below the transcript");
        assert!(surface.contains_rect(editor_surface));
        let (dots, _) = opencode_indicator(&ctx);
        assert!(editor_surface.bottom() <= submit.top() && editor_surface.bottom() <= dots.top());
        assert!(
            (editor_surface.right() - submit.right()).abs() <= 1.0,
            "{size:?}: {editor_surface:?} vs {submit:?}"
        );
        assert!((editor_surface.left() - dots.left()).abs() <= 1.0);
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        let history = rect("test-intent-history-button");
        assert!(history.top() < screen.center().y);
        let _ = draw(&mut app, click_events(history.center()));
        let Some(Dialog::IntentHistory { task }) = &app.dialog else {
            panic!("Expected a separate history dialog");
        };
        let dialog = task.id;
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        let event = crate::backend::Event::TaskHistory(
            dialog,
            None,
            Ok(TaskHistoryPage {
                next_before: Some(2),
                entries: vec![TaskHistoryEntry {
                    sequence: 2,
                    created_unix_ms: 1,
                    message: "Intent wurde eingeplant".into(),
                    level: TaskHistoryLevel::Info,
                    command_id: None,
                    factory_order: None,
                    review_rework: false,
                    log: None,
                    command_state: None,
                }],
            }),
        );
        app.backend.emit_for_test(event);
        app.receive();
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let text = texts(&output);
        let history_bounds = rect("test-intent-history-bounds");
        assert!(
            screen.contains_rect(history_bounds),
            "{size:?}: {history_bounds:?}"
        );
        assert!(text
            .iter()
            .any(|text| text == &task_intent_text(&app.snapshot.as_ref().unwrap().tickets[0])));
        assert!(text.iter().any(|text| text == "Intent wurde eingeplant"));
        assert!(!text
            .iter()
            .any(|text| text.contains("Vollständiger Prompt") || text == "Prompten"));
        let older = crate::tr!("Ältere Einträge laden");
        let load = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == older => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            _ => None,
        });
        let _ = draw(
            &mut app,
            click_events(load.expect("legacy pagination button")),
        );
        let output = draw(&mut app, vec![]);
        assert!(texts(&output)
            .iter()
            .any(|text| text == crate::tr!("Verlauf wird geladen …")));
        app.backend
            .emit_for_test(crate::backend::Event::TaskHistory(
                dialog,
                Some(2),
                Ok(TaskHistoryPage {
                    next_before: None,
                    entries: vec![TaskHistoryEntry {
                        sequence: 1,
                        created_unix_ms: 0,
                        message: "Earlier factory event".into(),
                        level: TaskHistoryLevel::Info,
                        command_id: None,
                        factory_order: None,
                        review_rework: false,
                        log: None,
                        command_state: None,
                    }],
                }),
            ));
        app.receive();
        let text = texts(&draw(&mut app, vec![]));
        assert!(text.iter().any(|text| text == "Intent wurde eingeplant"));
        assert!(text.iter().any(|text| text == "Earlier factory event"));
        assert!(!text.iter().any(|text| text == older));
        let _ = draw(
            &mut app,
            click_events(rect("test-dialog-close-rect").center()),
        );
        assert!(app.dialog.is_none());
        assert_eq!(app.active_tab, 1);
        app.active_tab = 0;
        app.view_intent(id);
        assert!(app.dialog.is_none());
        assert_eq!(app.active_tab, 1);
        assert_eq!(app.tabs.len(), 1);
    }
}

#[test]
fn opencode_tab_fills_main_pane_without_an_extra_intent_sidebar() {
    let mut app = fixture();
    let snapshot = app.fixture_without_questions();
    let root = snapshot.commands[0].id;
    let ticket = &mut snapshot.tickets[0];
    ticket.execution_command = Some(root);
    ticket.key = "TEST-42".into();
    let ticket = ticket.id;
    app.view_intent(ticket);
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let transcript = || {
        ctx.data(|data| {
            data.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))
        })
        .unwrap()
    };
    let sidebar_is_drawn = |output: &egui::FullOutput| {
        let text = frame_text(&output);
        text.iter().any(|text| text == "TEST-42")
    };
    let session_surface = |output: &egui::FullOutput, transcript: egui::Rect| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.fill.r() == 0
                        && rect.fill.g() == 0
                        && rect.fill.b() == 0
                        && rect.fill.a() > 0
                        && rect.rect.expand(1.0).contains_rect(transcript)
                        && (rect.rect.left() - transcript.left()).abs() <= 1.0 =>
                {
                    Some(rect.rect.intersect(shape.clip_rect))
                }
                _ => None,
            })
            .expect("OpenCode should paint a black session surface")
    };

    for size in [
        egui::vec2(820.0, 560.0),
        egui::vec2(1920.0, 1080.0),
        egui::vec2(820.0, 560.0),
    ] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            )
        };
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        assert!(!sidebar_is_drawn(&output));
        let (_, expanded) = transcript();
        assert!(ctx
            .data(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-intent-sidebar-toggle")))
            .is_none());
        let expanded_surface = session_surface(&output, expanded);
        let menu = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-sidebar-panel")))
            .unwrap();
        assert!(menu.width() >= 300.0);
        assert!((expanded_surface.left() - menu.right()).abs() <= 1.0);

        assert!((expanded_surface.right() - screen.right()).abs() <= 1.0);
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        assert_eq!(app.tabs[0].intent, Some(ticket));
    }
}

#[test]
fn discussion_is_selectable_and_implementation_is_unnumbered() {
    let mut app = fixture();
    let snapshot = app.fixture_without_questions();
    let intent = snapshot.tickets[0].id;
    let mut run = snapshot.commands[0].clone();
    let first = run.id;
    run.created_unix_ms = 2;
    snapshot.commands[0] = run.clone();

    let mut discussion = run.clone();
    discussion.id = CommandId::new();
    discussion.created_unix_ms = 0;
    discussion.agent_spec.as_mut().unwrap().discussion = true;
    discussion.agent_spec.as_mut().unwrap().read_only = true;
    let mut reply = discussion.clone();
    reply.id = CommandId::new();
    reply.created_unix_ms = 1;
    reply.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: discussion.id,
        previous_command_id: discussion.id,
    });
    let reply_id = reply.id;
    snapshot.commands.extend([discussion, reply]);

    let mut continued = run.clone();
    continued.id = CommandId::new();
    continued.created_unix_ms = 3;
    continued.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: first,
        previous_command_id: first,
    });
    snapshot.tickets[0].execution_command = Some(continued.id);
    let continued_id = continued.id;
    snapshot.commands.push(continued);
    assert!(
        !crate::overview::intent_status_label(snapshot, &snapshot.tickets[0]).contains("Versuch 2")
    );

    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(820.0, 560.0), events);
    let texts = |output: egui::FullOutput| frame_text(&output);
    let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(id)).unwrap();
    let discussion = egui::Id::new(("test-session-role", "Discussion"));
    let implementation = egui::Id::new(("test-session-role", "Implementer"));
    app.view_intent(intent);
    let _ = draw(&mut app, vec![]);
    let text = texts(draw(&mut app, vec![]));
    assert!(text.iter().any(|text| text == "Diskussion"));
    assert!(text.iter().any(|text| text == "Implementierung"));
    let (discussion_rect, implementation_rect) = (rect(discussion), rect(implementation));
    assert!(discussion_rect.bottom() <= implementation_rect.top()
        || (discussion_rect.y_range().intersects(implementation_rect.y_range())
            && discussion_rect.right() <= implementation_rect.left()),
        "Discussion must precede Implementation without overlap, even when the row wraps: {discussion_rect:?}, {implementation_rect:?}");
    assert!(!text
        .iter()
        .any(|text| text.starts_with("Implementierung –")));

    let _ = draw(&mut app, click_events(rect(discussion).center()));
    assert_eq!(
        app.tabs[app.active_tab - 1].selected_execution,
        Some(reply_id)
    );
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, click_events(rect(implementation).center()));
    assert_eq!(
        app.tabs[app.active_tab - 1].selected_execution,
        Some(continued_id)
    );

    let snapshot = app.fixture_snapshot_mut();
    run.id = CommandId::new();
    run.created_unix_ms = 4;
    snapshot.tickets[0].execution_command = Some(run.id);
    snapshot.commands.push(run);
    assert_eq!(
        crate::overview::intent_status_label(snapshot, &snapshot.tickets[0]),
        task_display_status(snapshot, &snapshot.tickets[0])
    );
    app.view_intent(intent);
    let _ = draw(&mut app, vec![]);
    let text = texts(draw(&mut app, vec![]));
    assert!(text.iter().any(|text| text == "Implementierung"));
    let menu = rect(egui::Id::new("test-session-attempt-menu"));
    let _ = draw(&mut app, click_events(menu.center()));
    let _ = draw(&mut app, vec![]);
    let first_choice = rect(egui::Id::new(("test-session-attempt", continued_id)));
    let _ = draw(&mut app, click_events(first_choice.center()));
    assert_eq!(
        app.tabs[app.active_tab - 1].selected_execution,
        Some(continued_id)
    );
}

#[test]
fn intent_phase_tabs_show_live_work_and_actual_outcomes() {
    for size in [egui::vec2(620.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = app.fixture_snapshot_mut();
        let intent = snapshot.tickets[0].id;
        let implementation = snapshot.commands[0].id;
        let mut question = snapshot.questions.remove(0);
        snapshot.questions.clear();
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;

        let mut orchestrator = snapshot.commands[0].clone();
        orchestrator.id = CommandId::new();
        orchestrator.created_unix_ms = 0;
        orchestrator.state = CommandState::Succeeded;
        orchestrator.agent_progress = None;
        orchestrator.agent_spec.as_mut().unwrap().role = "orchestrator".into();
        orchestrator.agent_spec.as_mut().unwrap().read_only = true;
        // The Intent owns the routing attempt as well as its implementation.
        snapshot
            .intent_routing_commands
            .insert(intent, orchestrator.id);

        let mut discussion = snapshot.commands[0].clone();
        discussion.id = CommandId::new();
        discussion.created_unix_ms = 1;
        discussion.state = CommandState::Succeeded;
        discussion.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        let spec = discussion.agent_spec.as_mut().unwrap();
        spec.discussion = true;
        spec.read_only = true;
        let discussion_id = discussion.id;
        snapshot.manual_sessions.push(discussion_id);
        question.command_id = discussion_id;
        question.session_id = agent_session_id(discussion_id);

        let mut review = snapshot.commands[0].clone();
        review.id = CommandId::new();
        review.created_unix_ms = 2;
        review.state = CommandState::Succeeded;
        review.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        let spec = review.agent_spec.as_mut().unwrap();
        spec.role = "reviewer".into();
        spec.read_only = true;
        spec.review_of = Some(intent);
        let review_id = review.id;

        let mut git = snapshot.commands[0].clone();
        git.id = CommandId::new();
        git.created_unix_ms = 3;
        git.agent_progress = None;
        let spec = git.agent_spec.as_mut().unwrap();
        spec.role = MERGER_ROLE.into();
        spec.prompt = format!("{DIRECT_MERGE_PREFIX}{implementation}");
        snapshot
            .commands
            .extend([orchestrator, discussion, review, git]);
        use factory_protocol::desktop_reads::ReviewOutcome;
        app.intent_review_outcomes
            .entry(intent)
            .or_default()
            .insert(review_id, ReviewOutcome::Approved);

        app.view_intent_run(intent, Some(review_id));
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, time, events| {
            ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..frame_input(size, events)
                },
                |ctx| app.draw_shell(ctx),
            )
        };
        let rect = |role| {
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", role))))
                .unwrap()
        };
        let gear = |output: &egui::FullOutput, bounds: egui::Rect| {
            output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.job.text == egui_phosphor::regular::GEAR_SIX
                        && bounds.contains(t.pos) =>
                {
                    Some((t.angle, t.galley.job.sections[0].format.color))
                }
                _ => None,
            })
        };
        let moon = |output: &egui::FullOutput, role| {
            output.shapes.iter().any(|s| matches!(&s.shape,
             egui::Shape::Text(t) if t.galley.job.text == egui_phosphor::regular::MOON_STARS && rect(role).contains(t.pos)))
        };
        let icon = |output: &egui::FullOutput, role, glyph, color| {
            output.shapes.iter().any(|s| {
                matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == glyph && rect(role).contains(t.pos)
                && t.galley.job.sections[0].format.color == color)
            })
        };
        use egui_phosphor::regular::{CHECK, CLOCK, LIGHTBULB, QUESTION, X};
        let logo = |output: &egui::FullOutput, role| {
            output.shapes.iter().filter(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.fill == egui::Color32::from_gray(238) && rect(role).contains_rect(r.rect))).count() == 4
        };
        let selected = |output: &egui::FullOutput, role| {
            output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.fill == crate::app::BLUE && r.rect.height() == 3.0 && rect(role).contains_rect(r.rect)))
        };

        let _ = draw(&mut app, 0.0, vec![]);
        let first = draw(&mut app, 0.1, vec![]);
        let second = draw(&mut app, 0.3, vec![]);
        assert!(icon(&second, "Intent", LIGHTBULB, crate::app::MUTED));
        assert!(second.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == "Intent" && rect("Intent").contains(t.pos))));
        assert!(selected(&second, "Reviewer"));
        assert!(icon(&second, "Reviewer", CHECK, crate::app::GREEN));
        assert!(icon(&second, "Orchestrator", CHECK, crate::app::GREEN));
        assert!(logo(&second, "Discussion"));
        for role in ["Implementer", "Integrator"] {
            assert!(gear(&second, rect(role)).unwrap().0 > gear(&first, rect(role)).unwrap().0);
            assert!(!selected(&second, role));
        }
        let roles = [
            "Intent",
            "Orchestrator",
            "Discussion",
            "Implementer",
            "Reviewer",
            "Integrator",
        ];
        for (i, role) in roles.iter().enumerate() {
            assert_eq!(rect(*role).height(), crate::design::SECTION_TAB_HEIGHT);
            assert!(rect(*role).right() < size.x);
            for other in &roles[..i] {
                assert!(!rect(*role).intersects(rect(*other)));
            }
        }

        let _ = draw(&mut app, 0.35, click_events(rect("Implementer").center()));
        let running = draw(&mut app, 0.4, vec![]);
        let (header, _) = ctx
            .data(|d| {
                d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-header-tab", app.active_tab)))
            })
            .unwrap();
        let (header_angle, header_color) = gear(&running, header).expect("running session gear");
        assert_eq!(header_color, crate::app::BLUE);
        assert_eq!(
            gear(&running, rect("Implementer")).unwrap(),
            (header_angle, header_color)
        );
        let later = draw(&mut app, 0.42, vec![]);
        assert_ne!(gear(&later, header).unwrap().0, header_angle);
        app.factory_flow.motion = false;
        let still = draw(&mut app, 0.425, vec![]);
        assert_eq!(gear(&still, header).unwrap().0, 0.0);
        assert_eq!(gear(&still, rect("Implementer")).unwrap().0, 0.0);
        app.factory_flow.motion = true;

        app.fixture_snapshot_mut().runners[0].connection = ConnectionState::Unreachable;
        let waiting = draw(&mut app, 0.43, vec![]);
        assert!(gear(&waiting, header).is_none());
        assert!(icon(&waiting, "Implementer", CLOCK, crate::app::MUTED));
        let status = app.top_tab_status(app.active_tab - 1);
        assert_eq!(
            (status.glyph, status.color, status.working),
            (CLOCK, crate::app::MUTED, false)
        );
        app.fixture_snapshot_mut().runners[0].connection = ConnectionState::Online;
        assert_eq!(
            app.top_tab_status(app.active_tab - 1).color,
            crate::app::BLUE
        );

        let _ = draw(&mut app, 0.45, click_events(rect("Discussion").center()));
        assert_eq!(
            app.tabs[app.active_tab - 1].selected_execution,
            Some(discussion_id)
        );
        let _ = draw(&mut app, 0.5, vec![]);
        let output = draw(&mut app, 0.6, vec![]);
        assert!(selected(&output, "Discussion"));
        assert!(ctx
            .data(|d| d.get_temp::<bool>(egui::Id::new((
                "test-session-prompt-enabled",
                discussion_id
            ))))
            .unwrap());

        let snapshot = app.fixture_snapshot_mut();
        question.command_id = implementation;
        question.session_id = agent_session_id(implementation);
        snapshot.commands.last_mut().unwrap().state = CommandState::Pending;
        snapshot.questions.push(question);
        app.intent_review_outcomes
            .get_mut(&intent)
            .unwrap()
            .insert(review_id, ReviewOutcome::NotApproved);
        let blocked = draw(&mut app, 0.8, vec![]);
        assert!(moon(&blocked, "Integrator"));
        assert!(icon(&blocked, "Implementer", QUESTION, crate::app::PURPLE));
        assert!(icon(&blocked, "Reviewer", X, crate::app::RED));
        assert!(gear(&blocked, rect("Implementer")).is_none());

        let snapshot = app.fixture_without_questions();
        snapshot.commands[0].state = CommandState::Succeeded;
        snapshot.commands.last_mut().unwrap().state = CommandState::Succeeded;
        app.intent_review_outcomes.clear();
        let finished = draw(&mut app, 1.0, vec![]);
        for role in ["Implementer", "Integrator"] {
            assert!(icon(&finished, role, CHECK, crate::app::GREEN));
        }
        assert!(icon(&finished, "Reviewer", CLOCK, crate::app::AMBER));

        app.fixture_snapshot_mut().tickets[0].status = TicketState::IntegrationAgentMerge;
        let merging = draw(&mut app, 1.05, vec![]);
        assert_eq!(
            gear(&merging, header).expect("active Intent workflow").1,
            crate::app::BLUE
        );
        assert_eq!(
            app.top_tab_status(app.active_tab - 1).label.as_deref(),
            Some("Agent Merge")
        );

        app.fixture_snapshot_mut().tickets[0].status = TicketState::IntegrationQueued;
        let integration = serde_json::from_value(json!({
            "progress":{"integration":1,"status":"queued","target_confirmed":false,"working":false},
            "steps":[]
        }))
        .unwrap();
        app.intent_integrations
            .insert(intent, Arc::new(integration));
        let _ = draw(&mut app, 1.1, click_events(rect("Integrator").center()));
        let queued = draw(&mut app, 1.2, vec![]);
        assert!(selected(&queued, "Integrator"));
        assert!(icon(&queued, "Integrator", CLOCK, crate::app::AMBER));
        assert!(queued.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == CLOCK && header.contains(t.pos)
                && t.galley.job.sections[0].format.color == crate::app::AMBER)));

        // A delayed progress poll must not leave the Integrator blue while
        // Overview and the Intent header already await acceptance.
        app.fixture_snapshot_mut().tickets[0].status = TicketState::TargetMainConfirmed;
        let progress =
            &mut Arc::make_mut(app.intent_integrations.get_mut(&intent).unwrap()).progress;
        progress.status = factory_protocol::project_sync::IntegrationStatus::Proposed;
        progress.working = true;
        let acceptance = draw(&mut app, 1.3, vec![]);
        assert!(icon(
            &acceptance,
            "Integrator",
            crate::design::ACCEPTANCE_ICON,
            crate::app::PURPLE
        ));
        assert!(gear(&acceptance, rect("Integrator")).is_none());
        let status = app.top_tab_status(app.active_tab - 1);
        assert_eq!(
            (status.glyph, status.color, status.working),
            (crate::design::ACCEPTANCE_ICON, crate::app::PURPLE, false)
        );
    }
}

#[test]
fn reviewed_git_submission_does_not_render_its_waiting_receipt_as_an_agent_answer() {
    let app = fixture();
    let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
    let source = command.id;
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = MERGER_ROLE.into();
    spec.prompt = format!("{DIRECT_MERGE_PREFIX}{source}");
    command.state = CommandState::Succeeded;
    command.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase: AgentPhase::Succeeded,
            summary: INTEGRATION_WAITING_NOTE.into(),
        },
    });
    assert!(crate::conversation::execution_outcome(&command, &[], false).is_none());
    command.agent_spec.as_mut().unwrap().role = APPROVED_PUBLICATION_ROLE.into();
    assert!(crate::conversation::execution_outcome(&command, &[], false).is_none());
    command.agent_spec.as_mut().unwrap().role = "implementer".into();
    assert!(crate::conversation::execution_outcome(&command, &[], false).is_some());
}
