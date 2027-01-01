#[test]
fn completed_intent_cards_show_colored_net_lines_and_tokens_once() {
    for (page, status) in [
        (Page::Overview, TicketState::WaitingAcceptance),
        (Page::Overview, TicketState::TargetMainConfirmed),
        (Page::Tasks, TicketState::WaitingAcceptance),
    ] {
        let mut app = crate::tests::fixture();
        app.settings.page = page;
        app.factory_flow.motion = false;
        let s = app.fixture_without_questions();
        s.tickets[0].status = status;
        let id = s.tickets[0].id;
        s.token_totals.by_intent.insert(id, 987654);
        s.intent_line_counts.insert(
            id,
            factory_protocol::IntentLineCounts {
                added: "321".into(),
                removed: "0".into(),
            },
        );
        let size = egui::vec2(1920.0, 900.0);
        frame(&mut app, size, vec![]);
        let output = frame(&mut app, size, vec![]);
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.job.text.contains("987.654 Tks") => {
                    Some(&t.galley.job)
                }
                _ => None,
            })
            .collect();
        assert_eq!(labels.len(), 1, "{page:?}");
        assert_eq!(labels[0].text, "987.654 Tks  +321  -0");
        assert_eq!(labels[0].sections[0].format.color, crate::app::MUTED);
        assert_eq!(labels[0].sections[1].format.color, crate::app::GREEN);
        assert_eq!(labels[0].sections[2].format.color, crate::app::RED);
    }
}

#[test]
fn overview_scrolls_at_the_edges_with_compact_canvas_insets() {
    for size in [egui::vec2(800.0, 600.0), egui::vec2(1680.0, 900.0)] {
        for right_edge in [false, true] {
            let mut app = crate::tests::fixture();
            app.settings.page = Page::Overview;
            app.factory_flow.motion = false;
            let snapshot = app.fixture_snapshot_mut();
            let mut ticket = snapshot.tickets[0].clone();
            ticket.status = TicketState::WaitingAcceptance;
            snapshot.tickets = (0..8)
                .map(|_| {
                    let mut ticket = ticket.clone();
                    ticket.id = TicketId::new();
                    ticket
                })
                .collect();
            let ctx = app.backend.context().clone();
            frame(&mut app, size, vec![]);
            let rect = |key| {
                ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(key)))
                    .unwrap()
            };
            let content = rect("test-page-content");
            let viewport = rect("test-flow-scroll-rect");
            assert_eq!(content.right(), size.x);
            assert_eq!(content.bottom(), size.y);
            assert_eq!(viewport.left(), content.left());
            assert_eq!(viewport.top(), content.top());
            assert!((viewport.right() - content.right()).abs() <= 16.0);
            assert!((viewport.bottom() - content.bottom()).abs() <= 16.0);
            let header = || {
                ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-lane", "routing"))))
                    .unwrap()
            };
            let before = header();
            assert_eq!(before.left() - viewport.left(), 12.0);
            assert_eq!(before.top() - viewport.top(), 12.0);
            let pos = egui::pos2(
                if right_edge {
                    content.right() - 2.0
                } else {
                    content.left() + 2.0
                },
                content.center().y,
            );
            frame(
                &mut app,
                size,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -300.0),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            frame(&mut app, size, vec![]);
            assert!(
                header().top() < before.top(),
                "scrolling must work at either page edge"
            );
        }
    }
}

#[test]
fn overview_validation_notice_scrolls_with_the_canvas() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let project = app.settings.project.unwrap();
    app.project_picker
        .entry(project)
        .or_default()
        .validation_script = Some(false);
    let size = egui::vec2(800.0, 400.0);
    let ctx = app.backend.context().clone();
    frame(&mut app, size, vec![]);
    let link = || {
        ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("test-validation-chat-link")))
            .unwrap()
    };
    let before = link();
    let viewport = ctx
        .data(|d| d.get_temp::<Rect>(egui::Id::new("test-flow-scroll-rect")))
        .unwrap();
    frame(
        &mut app,
        size,
        vec![
            egui::Event::PointerMoved(viewport.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -100.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    frame(&mut app, size, vec![]);
    assert!(
        link().top() < before.top(),
        "the notice must not sit outside the scroll area"
    );
}

#[test]
fn overview_widens_cards_without_stretching_connectors() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let ticket = app.snapshot.as_ref().unwrap().tickets[0].id;
    let ctx = app.backend.context().clone();
    let mut render = |width| {
        frame(&mut app, egui::vec2(width, 900.0), vec![]);
        let (headers, card) = ctx.data(|d| {
            let headers = ["routing", "implementation", "validation", "completed"].map(|key| {
                d.get_temp::<Rect>(egui::Id::new(("test-flow-lane", key)))
                    .unwrap()
            });
            let card = d
                .get_temp::<Rect>(egui::Id::new(("test-flow-task", ticket)))
                .unwrap();
            (headers, card)
        });
        let column_width = headers[0].width();
        assert!((card.width() - column_width).abs() < 0.01);
        for pair in headers.windows(2) {
            assert!((pair[1].width() - column_width).abs() < 0.01);
            let gap = pair[1].left() - pair[0].right();
            assert!((gap - design::FLOW_COLUMN_GAP).abs() < 0.01);
        }
        column_width
    };

    assert_eq!(render(800.0), design::FLOW_MIN_CARD_WIDTH);
    let medium = render(1340.0);
    let wide = render(2000.0);
    assert!(wide > design::FLOW_CARD_SIZE.x);
    assert!((4.0 * (wide - medium) - (2000.0 - 1340.0)).abs() < 1.0);
}

#[test]
fn overview_reuses_the_intent_tab_when_the_target_session_changes() {
    let mut app = crate::tests::fixture();
    app.factory_flow.motion = false;
    let s = app.fixture_snapshot_mut();
    let intent = s.tickets[0].id;
    let first = s.commands[0].id;
    let mut next = s.commands[0].clone();
    next.id = CommandId::new();
    let second = next.id;
    s.commands.push(next);
    let questions = std::mem::take(&mut s.questions);

    let size = egui::vec2(1340.0, 900.0);
    let ctx = app.backend.context().clone();
    let reopen = |app: &mut App| {
        app.set_page(Page::Overview);
        assert_eq!(app.active_tab, 0);
        for _ in 0..3 {
            frame(app, size, vec![]);
        }
        let card = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", intent))))
            .unwrap();
        click(app, size, card);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.active_tab, 1);
        assert_eq!(app.tabs[0].intent, Some(intent));
    };

    reopen(&mut app);
    assert_eq!(app.tabs[0].root, first);
    app.tabs[0].sidebar_visible = true;
    app.tabs[0].initialized.insert(first);

    let s = app.fixture_snapshot_mut();
    s.tickets[0].execution_command = Some(second);
    s.intent_routing_commands.insert(intent, second);
    reopen(&mut app);
    assert_eq!(app.tabs[0].root, second);
    assert!(app.tabs[0].sidebar_visible);
    assert!(
        app.tabs[0].initialized.contains(&first),
        "Changing phase must preserve already opened history"
    );
    assert!(
        !app.tabs[0].archive_in_phase(app.snapshot.as_deref(), first),
        "Preserved history must not leak into a different native session"
    );

    // A question can send the card back to an earlier session of the same Intent.
    let s = app.fixture_snapshot_mut();
    s.tickets[0].execution_command = Some(first);
    s.questions = questions;
    reopen(&mut app);
    assert_eq!(app.tabs[0].root, first);
    assert_eq!(app.tabs[0].selected_execution, None);
}

#[test]
fn overview_uses_one_implementation_lane_and_keeps_intents_clickable() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let size = egui::vec2(1340.0, 1100.0);
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.projects
        .iter_mut()
        .find(|p| Some(p.id) == app.settings.project)
        .unwrap()
        .max_sessions = 5;
    let ticket = s.tickets[0].id;
    let runner = s.commands[0].runner_id;
    let mut other = s.runners[0].clone();
    other.id = RunnerId::new();
    let other_runner = other.id;
    s.runners.push(other);
    let mut add_execution = |runner_id| {
        let mut t = s.tickets[0].clone();
        t.id = TicketId::new();
        let mut stream = s.streams[0].clone();
        stream.id = StreamId::new();
        stream.runner_id = runner_id;
        stream.ticket_ids = vec![t.id];
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        command.stream_id = stream.id;
        command.runner_id = runner_id;
        let progress = command.agent_progress.as_mut().unwrap();
        progress.session_id = agent_session_id(command.id);
        progress.message_id = agent_message_id(command.id);
        progress.phase = AgentPhase::Running;
        t.execution_command = Some(command.id);
        let id = t.id;
        s.tickets.push(t);
        s.streams.push(stream);
        s.commands.push(command);
        id
    };
    let second_ticket = add_execution(runner);
    let third_ticket = add_execution(other_runner);
    s.tickets[0].status = TicketState::ImplementationNeedsReply;
    assert_ne!(s.commands[0].session_root(), s.commands[1].session_root());
    let lanes = lanes(s, &app.factory_flow, None);
    assert_eq!(
        lanes
            .iter()
            .map(|lane| (lane.title.as_str(), lane.icon))
            .collect::<Vec<_>>(),
        [
            ("Orchestrator", icons::ROBOT),
            ("Implementer", icons::ROBOT),
            (crate::tr!("Validierung"), icons::SHIELD_CHECK),
            (crate::tr!("Warten auf Abnahme"), icons::CHECK_CIRCLE),
        ]
    );
    let execution: Vec<_> = lanes
        .iter()
        .filter(|lane| lane.key == "implementation")
        .collect();
    assert_eq!(execution.len(), 1);
    assert_eq!(execution[0].key, "implementation");
    assert!(execution[0].cards[0].waiting);
    assert!(execution[0].cards[1..].iter().all(|card| card.working));
    assert_eq!(
        execution[0]
            .cards
            .iter()
            .map(|c| c.ticket.id)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([ticket, second_ticket, third_ticket])
    );
    let filtered = self::lanes(s, &app.factory_flow, Some(ProjectId::new()));
    let filtered_execution = filtered
        .iter()
        .find(|lane| lane.key == "implementation")
        .unwrap();
    assert!(filtered_execution.cards.is_empty());

    for _ in 0..4 {
        frame(&mut app, size, vec![]);
    }
    let ctx = app.backend.context().clone();
    let output = frame(&mut app, size, vec![]);
    let labels: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    for label in [
        "Orchestrator (0)",
        "Implementer (3 Intents) · Limit 5",
        "Validierung (0)",
        "Warten auf Abnahme (0)",
    ] {
        assert!(labels.contains(&label), "Missing {label}: {labels:?}");
    }
    for label in [
        "Eingang (0)",
        "Reviewer (0)",
        "Integrator (0)",
        "Verteilung",
        "Ausführung",
        "Ergebnis",
        "Test-Runner (2)",
        "Idle-Runner (0)",
    ] {
        assert!(
            !labels.contains(&label),
            "Redundant column heading: {label}"
        );
    }
    for subtitle in [
        "Entwürfe & neue Aufgaben",
        "Orchestrierung & Start",
        "Textprüfung vor dem Ergebnis",
        "Git-Konflikte auflösen",
        "Erfolg bleibt 2 Minuten",
    ] {
        assert!(
            !labels.contains(&subtitle),
            "Unexpected header subtitle: {subtitle}"
        );
    }
    let header = ctx
        .data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-lane", "implementation"))))
        .unwrap();
    let card = |id| {
        ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id))))
            .unwrap()
    };
    let first = card(ticket);
    let second = card(second_ticket);
    assert!(first.width() >= design::FLOW_MIN_CARD_WIDTH - 0.01);
    assert!((first.width() - header.width()).abs() < 0.01);
    let first_text: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if first.contains(text.pos) => Some(text),
            _ => None,
        })
        .collect();
    assert!(first_text.iter().any(|text| text.galley.text() == "— Tks"));
    assert!(first_text
        .iter()
        .all(|text| first.contains_rect(text.visual_bounding_rect())));
    assert!((second.width() - first.width()).abs() < 0.01);
    assert!(second.height() >= design::FLOW_CARD_SIZE.y - 32.0);
    assert_eq!(header.left(), first.left());
    assert_eq!(first.left(), second.left());
    assert!(header.bottom() < first.top() && first.bottom() < second.top());
    let header_text: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if header.contains(text.pos) => Some(text),
            _ => None,
        })
        .collect();
    assert!(header_text
        .iter()
        .any(|text| text.galley.job.text == "Implementer (3 Intents) · Limit 5"));
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Circle(circle) if header.shrink(6.0).contains(circle.center))));
    assert!(second.right() < size.x && second.bottom() < size.y);
    click(&mut app, size, header);
    assert!(app.tabs.is_empty(), "A lane heading has no task target");
    click(&mut app, size, second);
    assert!(app.dialog.is_none());
    assert_eq!(app.tabs[app.active_tab - 1].intent, Some(second_ticket));
    app.active_tab = 0;
    let question_root = app.snapshot.as_ref().unwrap().commands[0].session_root();
    click(&mut app, size, first);
    assert!(
        app.dialog.is_none(),
        "An open question belongs in the normal OpenCode tab"
    );
    assert_eq!(app.tabs[app.active_tab - 1].root, question_root);
    assert!(app.settings.pending.is_empty());
    assert!(app.in_flight.is_empty());
}

#[test]
fn reviewer_queue_start_and_recovery_keep_their_server_status_and_never_turn_red() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    for state in [
        TicketState::ValidationQueued,
        TicketState::ValidationStarting,
        TicketState::Validating,
        TicketState::ValidationRecovering,
        TicketState::ValidationFinalizing,
    ] {
        s.tickets[0].status = state;
        s.tickets[0].routing_note = "In Validierung (stale prose)".into();
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.stage, Stage::Validation);
        assert_eq!(tile.status(&s), state.label_de());
        assert_ne!(tile.color(&s), RED);
    }
}

#[test]
fn validation_renders_distinct_review_and_merger_statuses_in_one_column() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let s = app.fixture_without_questions();
    let command = &mut s.commands[0];
    command.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].status = TicketState::IntegrationQueued;
    let merge_id = s.tickets[0].id;
    let mut review = s.tickets[0].clone();
    review.id = TicketId::new();
    review.execution_command = None;
    review.status = TicketState::Validating;
    let review_id = review.id;
    s.tickets.push(review);

    let output = frame(&mut app, egui::vec2(1340.0, 900.0), vec![]);
    let ctx = app.backend.context().clone();
    let header = ctx
        .data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-lane", "validation"))))
        .unwrap();
    for (id, status) in [
        (merge_id, TicketState::IntegrationQueued.label_de()),
        (review_id, TicketState::Validating.label_de()),
    ] {
        let card = ctx
            .data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id))))
            .unwrap();
        assert_eq!(card.left(), header.left());
        assert!((card.width() - header.width()).abs() < 0.01);
        assert!(
            output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if card.contains(text.pos) && text.galley.job.text == status
            )),
            "Missing status {status}"
        );
    }
}

#[test]
fn active_header_pulses_between_dark_blues_only_with_motion_enabled() {
    assert_eq!(header_fill(false, true, 1050), design::FLOW_HEADER_FILL);
    assert_eq!(header_fill(true, true, 0), design::FLOW_HEADER_BUSY_LOW);
    assert_eq!(header_fill(true, true, 1050), design::FLOW_HEADER_BUSY_HIGH);
    assert_eq!(header_fill(true, false, 0), header_fill(true, false, 1050));
}

#[test]
fn stack_click_expands_and_collapses_without_mutating_tasks() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let s = app.fixture_snapshot_mut();
    for _ in 0..design::FLOW_VISIBLE_CARDS {
        let mut t = s.tickets[0].clone();
        t.id = TicketId::new();
        s.streams[0].ticket_ids.push(t.id);
        s.tickets.push(t);
    }
    let key = "implementation".to_owned();
    let original = s.tickets.clone();
    let size = egui::vec2(1800.0, 5000.0);
    for _ in 0..4 {
        frame(&mut app, size, vec![]);
    }
    let ctx = app.backend.context().clone();
    let stack = |ctx: &egui::Context| {
        ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-stack", &key))))
            .unwrap()
    };
    click(&mut app, size, stack(&ctx));
    assert!(app.factory_flow.expanded.contains(&key));
    frame(&mut app, size, vec![]);
    click(&mut app, size, stack(&ctx));
    assert!(!app.factory_flow.expanded.contains(&key));
    assert_eq!(app.snapshot.as_ref().unwrap().tickets, original);
    assert!(app.settings.pending.is_empty());
    assert!(app.in_flight.is_empty());
}

#[test]
fn persisted_infrastructure_destination_survives_the_overview_rename() {
    assert_eq!(
        serde_json::from_str::<Page>("\"Overview\"").unwrap(),
        Page::Infrastructure
    );
    assert_eq!(
        serde_json::from_str::<Page>("\"Infrastructure\"").unwrap(),
        Page::Infrastructure
    );
    for page in [Page::Overview, Page::Infrastructure] {
        assert_eq!(page.global(), page == Page::Infrastructure);
        let encoded = serde_json::to_string(&page).unwrap();
        assert_eq!(serde_json::from_str::<Page>(&encoded).unwrap(), page);
    }
}
