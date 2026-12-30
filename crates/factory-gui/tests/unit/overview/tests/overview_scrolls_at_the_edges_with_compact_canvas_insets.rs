#[test]
fn acceptance_cards_show_colored_net_lines_and_tokens_once() {
    for page in [Page::Overview, Page::Tasks] {
        let mut app = crate::tests::fixture();
        app.settings.page = page;
        app.factory_flow.motion = false;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.tickets[0].status = TicketState::WaitingAcceptance;
        let id = s.tickets[0].id;
        s.token_totals.by_intent.insert(id, 987654);
        s.intent_line_counts.insert(id, factory_protocol::IntentLineCounts {
            added: "321".into(), removed: "0".into(),
        });
        let size = egui::vec2(1920.0, 900.0);
        frame(&mut app, size, vec![]);
        let output = frame(&mut app, size, vec![]);
        let labels: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.job.text.contains("987.654 Tks") => Some(&t.galley.job),
            _ => None,
        }).collect();
        assert_eq!(labels.len(), 1, "{page:?}");
        assert_eq!(labels[0].text, "+321  -0  987.654 Tks");
        assert_eq!(labels[0].sections[0].format.color, crate::app::GREEN);
        assert_eq!(labels[0].sections[1].format.color, crate::app::RED);
    }
}

#[test]
fn overview_scrolls_at_the_edges_with_compact_canvas_insets() {
    for size in [egui::vec2(800.0, 600.0), egui::vec2(1680.0, 900.0)] {
        for right_edge in [false, true] {
            let mut app = crate::tests::fixture();
            app.settings.page = Page::Overview;
            app.factory_flow.motion = false;
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            let mut ticket = snapshot.tickets[0].clone();
            ticket.status = TicketState::WaitingAcceptance;
            snapshot.tickets = (0..8).map(|_| {
                let mut ticket = ticket.clone();
                ticket.id = TicketId::new();
                ticket
            }).collect();
            let ctx = app.backend.context().clone();
            frame(&mut app, size, vec![]);
            let rect = |key| ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(key))).unwrap();
            let content = rect("test-page-content");
            let viewport = rect("test-flow-scroll-rect");
            assert_eq!(content.right(), size.x);
            assert_eq!(content.bottom(), size.y);
            assert_eq!(viewport.min, content.min);
            assert!((viewport.right() - content.right()).abs() <= 16.0);
            assert!((viewport.bottom() - content.bottom()).abs() <= 16.0);
            let header = || ctx.data(|d| d.get_temp::<Rect>(
                egui::Id::new(("test-flow-lane", "routing")))).unwrap();
            let before = header();
            assert_eq!(before.left() - viewport.left(), 12.0);
            assert_eq!(before.top() - viewport.top(), 12.0);
            let pos = egui::pos2(
                if right_edge { content.right() - 2.0 } else { content.left() + 2.0 },
                content.center().y,
            );
            frame(&mut app, size, vec![
                egui::Event::PointerMoved(pos),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -300.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            frame(&mut app, size, vec![]);
            assert!(header().top() < before.top(), "scrolling must work at either page edge");
        }
    }
}

#[test]
fn overview_validation_notice_scrolls_with_the_canvas() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let project = app.settings.project.unwrap();
    app.project_picker.entry(project).or_default().validation_script = Some(false);
    let size = egui::vec2(800.0, 400.0);
    let ctx = app.backend.context().clone();
    frame(&mut app, size, vec![]);
    let link = || ctx.data(|d| d.get_temp::<Rect>(
        egui::Id::new("test-validation-chat-link"))).unwrap();
    let before = link();
    let viewport = ctx.data(|d| d.get_temp::<Rect>(
        egui::Id::new("test-flow-scroll-rect"))).unwrap();
    frame(&mut app, size, vec![
        egui::Event::PointerMoved(viewport.center()),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -100.0),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    frame(&mut app, size, vec![]);
    assert!(link().top() < before.top(), "the notice must not sit outside the scroll area");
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
                d.get_temp::<Rect>(egui::Id::new(("test-flow-lane", key))).unwrap()
            });
            let card = d.get_temp::<Rect>(egui::Id::new(("test-flow-task", ticket))).unwrap();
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
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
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
        for _ in 0..3 { frame(app, size, vec![]); }
        let card = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", intent)))).unwrap();
        click(app, size, card);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.active_tab, 1);
        assert_eq!(app.tabs[0].intent, Some(intent));
    };

    reopen(&mut app);
    assert_eq!(app.tabs[0].root, first);
    app.tabs[0].sidebar_visible = true;
    app.tabs[0].initialized.insert(first);

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].execution_command = Some(second);
    s.intent_routing_commands.insert(intent, second);
    reopen(&mut app);
    assert_eq!(app.tabs[0].root, second);
    assert!(app.tabs[0].sidebar_visible);
    assert!(app.tabs[0].initialized.contains(&first),"Changing phase must preserve already opened history");
    assert!(!app.tabs[0].archive_in_phase(app.snapshot.as_deref(),first),
        "Preserved history must not leak into a different native session");

    // A question can send the card back to an earlier session of the same Intent.
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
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
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.projects.iter_mut().find(|p| Some(p.id) == app.settings.project).unwrap().max_sessions = 5;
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
        lanes.iter().map(|lane| (lane.title.as_str(), lane.icon)).collect::<Vec<_>>(),
        [
            ("Orchestrator", icons::ROBOT),
            ("Implementer", icons::ROBOT),
            (crate::tr!("Validierung"), icons::SHIELD_CHECK),
            (crate::tr!("Warten auf Abnahme"), icons::CHECK_CIRCLE),
        ]
    );
    let execution: Vec<_> = lanes.iter().filter(|lane| lane.key == "implementation").collect();
    assert_eq!(execution.len(), 1);
    assert_eq!(execution[0].key, "implementation");
    assert!(execution[0].cards[0].waiting);
    assert!(execution[0].cards[1..].iter().all(|card| card.working));
    assert_eq!(
        execution[0].cards.iter().map(|c| c.ticket.id).collect::<BTreeSet<_>>(),
        BTreeSet::from([ticket, second_ticket, third_ticket])
    );
    let filtered = self::lanes(s, &app.factory_flow, Some(ProjectId::new()));
    let filtered_execution = filtered.iter().find(|lane| lane.key == "implementation").unwrap();
    assert!(filtered_execution.cards.is_empty());

    for _ in 0..4 {
        frame(&mut app, size, vec![]);
    }
    let ctx = app.backend.context().clone();
    let output = frame(&mut app, size, vec![]);
    let labels: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
        _ => None,
    }).collect();
    for label in ["Orchestrator (0)", "Implementer (3 Intents) · Limit 5", "Validierung (0)", "Warten auf Abnahme (0)"] {
        assert!(labels.contains(&label), "Missing {label}: {labels:?}");
    }
    for label in ["Eingang (0)", "Reviewer (0)", "Integrator (0)", "Verteilung", "Ausführung", "Ergebnis", "Test-Runner (2)", "Idle-Runner (0)"] {
        assert!(!labels.contains(&label), "Redundant column heading: {label}");
    }
    for subtitle in [
        "Entwürfe & neue Aufgaben",
        "Orchestrierung & Start",
        "Textprüfung vor dem Ergebnis",
        "Git-Konflikte auflösen",
        "Erfolg bleibt 2 Minuten",
    ] {
        assert!(!labels.contains(&subtitle), "Unexpected header subtitle: {subtitle}");
    }
    let header = ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
        "test-flow-lane", "implementation",
    )))).unwrap();
    let card = |id| ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id)))).unwrap();
    let first = card(ticket);
    let second = card(second_ticket);
    assert!(first.width() >= design::FLOW_MIN_CARD_WIDTH - 0.01);
    assert!((first.width() - header.width()).abs() < 0.01);
    assert!((design::FLOW_CARD_SIZE.y - 32.0..=design::FLOW_CARD_SIZE.y).contains(&first.height()));
    assert!((second.width() - first.width()).abs() < 0.01);
    assert_eq!(second.height(), first.height());
    assert_eq!(header.left(), first.left());
    assert_eq!(first.left(), second.left());
    assert!(header.bottom() < first.top() && first.bottom() < second.top());
    let header_text: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if header.contains(text.pos) => Some(text),
        _ => None,
    }).collect();
    assert!(header_text.iter().any(|text| text.galley.job.text == "Implementer (3 Intents) · Limit 5"));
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
    assert!(app.dialog.is_none(), "An open question belongs in the normal OpenCode tab");
    assert_eq!(app.tabs[app.active_tab - 1].root, question_root);
    assert!(app.settings.pending.is_empty());
    assert!(app.in_flight.is_empty());
}

#[test]
fn reviewer_queue_start_and_recovery_keep_their_server_status_and_never_turn_red() {
    let app=crate::tests::fixture();
    let mut s=(*app.snapshot.unwrap()).clone();
    for state in [TicketState::ValidationQueued,TicketState::ValidationStarting,
        TicketState::Validating,TicketState::ValidationRecovering,TicketState::ValidationFinalizing] {
        s.tickets[0].status=state;
        s.tickets[0].routing_note="In Validierung (stale prose)".into();
        let tile=card(&s,&s.tickets[0]);
        assert_eq!(tile.stage,Stage::Validation);
        assert_eq!(tile.status(&s),state.label_de());
        assert_ne!(tile.color(&s),RED);
    }
}

#[test]
fn validation_renders_distinct_review_and_merger_statuses_in_one_column() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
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
    let header = ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-lane", "validation")))).unwrap();
    for (id, status) in [
        (merge_id, TicketState::IntegrationQueued.label_de()),
        (review_id, TicketState::Validating.label_de()),
    ] {
        let card = ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id)))).unwrap();
        assert_eq!(card.left(), header.left());
        assert!((card.width() - header.width()).abs() < 0.01);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if card.contains(text.pos) && text.galley.job.text == status
        )), "Missing status {status}");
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
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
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

#[test]
fn tasks_have_their_own_surface_and_a_single_status_colored_pill() {
    let mut app = crate::tests::fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    app.settings.page = Page::Overview;
    let output = frame(&mut app, egui::vec2(1800.0, 1000.0), vec![]);
    let fills: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::epaint::Shape::Rect(rect) => Some(rect.fill),
            _ => None,
        })
        .collect();
    assert!(
        fills.contains(&design::FLOW_HEADER_FILL),
        "Neutral stage header"
    );
    assert!(fills.contains(&design::FLOW_TASK_FILL.gamma_multiply(0.8)), "Translucent blue task surface");
    assert!(!fills.contains(&design::FLOW_TASK_FILL), "No opaque idle task surface");
    let snapshot = app.snapshot.as_ref().unwrap();
    let tile = card(snapshot, &snapshot.tickets[0]);
    let border = card_border_color(
        snapshot,
        &tile,
        app.online && app.factory_flow.animations_enabled(),
        app.factory_flow.clock,
    );
    assert!(
        fills.contains(&border),
        "Identity stripe uses the card border color"
    );
    assert!(
        fills.contains(&design::pill_fill(crate::app::PURPLE)),
        "Colored question pill"
    );
    assert_ne!(design::FLOW_TASK_FILL, design::FLOW_HEADER_FILL);

    let mut s = (*app.snapshot.unwrap()).clone();
    s.commands.clear();
    s.streams.clear();
    s.tickets[0].execution_command = None;
    s.tickets[0].draft = true;
    s.tickets[0].status = TicketState::Draft;
    assert_eq!(card(&s, &s.tickets[0]).color(&s), MUTED);
    s.tickets[0].draft = false;
    s.tickets[0].status = TicketState::Validating;
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.status(&s), TicketState::Validating.label_de());
    assert_eq!(tile.color(&s), BLUE);
    s.tickets[0].status = TicketState::Ready;
    assert_eq!(card(&s, &s.tickets[0]).color(&s), GREEN);
    s.tickets[0].routing_note = "Orchestrator kann noch nicht starten".into();
    assert_eq!(card(&s, &s.tickets[0]).color(&s), GREEN);

    fn luminance(color: Color32) -> f32 {
        let linear = |value: u8| {
            let c = value as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
    }
    let contrast = |text, fill| (luminance(text) + 0.05) / (luminance(fill) + 0.05);
    assert!(contrast(design::FLOW_ACTION_TEXT, design::FLOW_ACTION_FILL) >= 4.5);
    for color in [
        MUTED,
        BLUE,
        AMBER,
        RED,
        GREEN,
        crate::app::PURPLE,
    ] {
        assert!(
            contrast(design::FLOW_STATUS_TEXT, design::pill_fill(color)) >= 4.5,
            "Pill contrast for {color:?}"
        );
    }
    assert!(app.settings.pending.is_empty());
    assert!(app.in_flight.is_empty());
}

#[test]
fn overview_offers_the_rightmost_header_activity_toggle() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    let selected = app.settings.project;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut other = s.tickets[0].clone();
    other.id = TicketId::new();
    other.project_id = ProjectId::new();
    other.execution_command = None;
    s.tickets.push(other);
    let size = egui::vec2(1360.0, 900.0);
    let ctx = app.backend.context().clone();
    for _ in 0..4 {
        frame(&mut app, size, vec![]);
    }
    let (activity, right): (Rect, f32) = ctx.data(|d| (
        d.get_temp(egui::Id::new("test-flow-session-activity")).unwrap(),
        d.get_temp(egui::Id::new("test-flow-right-edge")).unwrap(),
    ));
    assert!((activity.right() - right).abs() < 1.0);
    let chat: Rect = ctx.data(|d|
        d.get_temp(egui::Id::new("test-header-new-chat")).unwrap());
    assert!(activity.left() > chat.right());
    assert!((activity.center().y - chat.center().y).abs() < 1.0);
    assert!((activity.width() - activity.height()).abs() < 1.0);

    let output = frame(&mut app, size, vec![]);
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape,
        egui::epaint::Shape::Text(text) if ["Animation", "weitere aktive Jobs", "erfolgreich gesamt", "Alle Projekte"]
            .iter().any(|label| text.galley.job.text.contains(label))
    )));
    let was_hidden = app.settings.hide_overview_session_activity;
    click(&mut app, size, activity);
    assert_ne!(app.settings.hide_overview_session_activity, was_hidden);
    click(&mut app, size, activity);
    assert_eq!(app.settings.hide_overview_session_activity, was_hidden);
    assert_eq!(app.settings.project, selected);
    assert!(app.factory_flow.animations_enabled());
    assert!(app.settings.pending.is_empty());
}
#[test]
fn tile_tooltip_shows_prompt_metadata_and_ten_clipped_log_rows_without_headings() {
    let routing_note = "Kein Runner mit bestätigtem Projektstand: Online-Runner und Git-Quelle prüfen.";
    for size in [egui::vec2(1100.0, 720.0), egui::vec2(1800.0, 1000.0)] {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.settings.hide_overview_session_activity = true;
        app.factory_flow.motion = false;
        let ctx = app.backend.context().clone();
        ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        let ticket = &mut s.tickets[0];
        ticket.key = "WOAI-7".into();
        ticket.routing_note = routing_note.into();
        let prompt = format!("Original prompt {}\nSecond paragraph", "long text ".repeat(60));
        ticket.prompt = Some(prompt.clone());
        let id = ticket.id;
        s.token_totals.by_intent.insert(id,987654);
        let root = s.commands[0].id;
        s.commands[0].agent_spec.as_mut().unwrap().profile.model_id = "test-model".into();
        let status = card(s, &s.tickets[0]).status_label(s).into_owned();
        let milestones = intent_milestones(&s.tickets[0], card(s, &s.tickets[0]).offline).summary();
        let long = format!("Log 10 {}", "long line ".repeat(100));
        let log_text = (0..10).map(|row| format!("Log {row}"))
            .chain(std::iter::once(long.clone())).collect::<Vec<_>>().join("\n\n");
        frame(&mut app, size, vec![]);
        app.factory_flow.activity.entry(root).or_default().request = Some(1);
        receive_activity(&mut app, root, 1, Ok(vec![(root, factory_protocol::ArchiveWindow {
            status: None,
            entries: vec![ArchivedMessage {
                sequence: 1, sample_revision: 1, captured_unix_ms: 1,
                message: serde_json::json!({"id":"response", "type":"assistant",
                    "text": log_text}),
            }],
            latest_sequence: 1, next_after: 1, next_before: None, more_newer: false, positions: Default::default(),
        })]));

        frame(&mut app, size, vec![]);
        let tile = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id))).unwrap());
        frame(&mut app, size, vec![egui::Event::PointerMoved(tile.center())]);
        let output = (0..7).map(|_| frame(&mut app, size, vec![])).last().unwrap();
        let panel = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.fill == Color32::BLACK && !tile.contains_rect(r.rect) => Some(r.rect),
            _ => None,
        }).unwrap_or_else(|| {
            let mut text = vec![];
            for shape in &output.shapes {
                crate::tests::shape_text(&shape.shape, &mut text);
            }
            panic!("hover should show logs even with inline activity disabled; tile={tile:?}, activity={:?}, text={text:?}", app.factory_flow.activity_lines(Some(root)));
        });
        assert!(Rect::from_min_size(Pos2::ZERO, size).contains_rect(panel));
        let text: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(t) => Some((t, shape.clip_rect)),
            _ => None,
        }).collect();
        let log: Vec<_> = text.iter().filter(|(t, clip)| panel.contains(t.pos) && *clip == panel.shrink(ACTIVITY_PADDING)).collect();
        assert_eq!(log.len(), 10);
        for (row, (line, _)) in log.iter().enumerate() {
            assert!(line.galley.job.text.starts_with(&format!("Log {}", row + 1)));
            assert_eq!(line.galley.rows.len(), 1);
            assert!(!line.galley.elided);
        }
        let (last, clip) = log[9];
        assert!(last.pos.x + last.galley.size().x > clip.right());

        let tooltip_text = |label: &str| text.iter().find(|(t, _)| {
            t.galley.job.text.starts_with(label) && !tile.contains(t.pos)
        }).unwrap_or_else(|| panic!("Missing tooltip text: {label}")).0;
        assert!(text.iter().any(|(t,_)|t.galley.job.text.contains(routing_note)));
        for omitted in [&milestones] {
            assert!(text.iter().all(|(t, _)| !t.galley.job.text.contains(omitted)),
                "Unexpected tooltip text: {omitted}");
        }
        for heading in [crate::tr!("Status"), crate::tr!("Prompt"),
            crate::tr!("Ausführung"), crate::tr!("Letzte Aktivität")] {
            assert!(text.iter().all(|(t, _)| tile.contains(t.pos) || t.galley.job.text != heading),
                "Unexpected tooltip heading: {heading}");
        }
        let status = tooltip_text(&format!("WOAI-7: {}", design::flow_status_text(&status)));
        tooltip_text("987.654 Tks");
        let prompt = tooltip_text(&prompt);
        assert_eq!(prompt.galley.rows.len(), 5);
        assert!(prompt.galley.elided);
        let runner = tooltip_text("Runner: Test-Runner");
        let model = tooltip_text(&crate::tr!("Modell: {}", "test-model"));
        assert!((runner.pos.y - model.pos.y).abs() < 1.0 && runner.pos.x < model.pos.x);
        assert!(status.pos.y < prompt.pos.y);
        assert!(prompt.pos.y + prompt.galley.size().y < runner.pos.y && runner.pos.y < panel.top());
    }
}

#[test]
fn question_answer_preview_preserves_unicode_from_the_archive() {
    let mut app = crate::tests::fixture();
    let root = app.snapshot.as_ref().unwrap().commands[0].id;
    for answer in ["Standardlizenz bestätigen", "ÄÖÜ äöü ß € 日本語", "Originaltext: Ã¤"] {
        let question = "Welche Lizenz soll verwendet werden?";
        let message = serde_json::json!({"id":"response", "type":"assistant", "content":[
            {"type":"tool", "name":"question", "state":{
                "status":"completed",
                "input":{"questions":[{"header":"Lizenz", "question":question,
                    "options":[{"label":answer}]}]},
                "metadata":{"answers":[[answer]]},
                "content":[{"type":"text", "text":format!(
                    "User has answered your questions: \"{question}\"=\"{answer}\". You can now continue with the user's answers in mind."
                )}]
            }},
            {"type":"tool", "name":"shell", "state":{"status":"completed"}}
        ]});
        let entry = Arc::new(ArchivedMessage {
            sequence: 1, sample_revision: 1, captured_unix_ms: 0, message,
        });
        let lines = crate::conversation::preview_lines(&mut app, root, vec![(root, entry)], 3);
        let texts: Vec<_> = lines.iter().map(|line| line.job.text.as_str()).collect();
        assert_eq!(texts, [crate::tr!("Antwort"), answer, &format!("+ {}", crate::tr!("1 Befehl"))]);
    }
}

#[test]
fn session_activity_uses_three_text_rows_and_the_checkbox_restores_compact_cards() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let ticket = snapshot.tickets[0].id;
    let root = snapshot.commands[0].id;
    let archive = |app: &mut App, revision, messages: Vec<serde_json::Value>| {
        app.factory_flow.activity.entry(root).or_default().request = Some(revision);
        receive_activity(app, root, revision, Ok(vec![(root, factory_protocol::ArchiveWindow {
            status: None,
            entries: messages.into_iter().enumerate().map(|(index, message)| ArchivedMessage {
                sequence: index as u64 + 1, sample_revision: revision, captured_unix_ms: index as u64, message,
            }).collect(),
            latest_sequence: revision, next_after: revision, next_before: None, more_newer: false, positions: Default::default(),
        })]));
    };
    let long = "Letzte Ausgabe ".repeat(30);
    let tool_group = format!("+ {}", crate::tr!("1 Befehl"));
    let ctx = app.backend.context().clone();
    let card = || ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", ticket))).unwrap());
    for size in [egui::vec2(1100.0, 720.0), egui::vec2(1800.0, 1000.0)] {
        let read = |output: &egui::FullOutput| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.fill == Color32::BLACK && card().contains_rect(r.rect) => Some(r.rect),
            _ => None,
        });
        frame(&mut app, size, vec![]);
        let compact = card();
        archive(&mut app, 1, vec![
            serde_json::json!({"id":"prompt", "type":"user", "text":"Nicht mehr sichtbar"}),
            serde_json::json!({"id":"response", "type":"assistant", "content":[
                {"type":"tool", "name":"shell", "state":{"status":"completed"}},
                {"type":"text", "text":format!("**{}**\n\nNeue Zeile", long.trim_end())}
            ]}),
        ]);
        let visible = frame(&mut app, size, vec![]);
        let panel = read(&visible).expect("Black activity panel inside the card");
        assert!(card().height() > compact.height());
        let lines: Vec<_> = visible.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if panel.contains(t.pos) =>
                Some((t.galley.rows[0].text(), t.galley.rows.len())),
            _ => None,
        }).collect();
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0], (tool_group.clone(), 1));
        assert_eq!(lines[1], (long.trim_end().into(), 1));
        assert_eq!(lines[2], ("Neue Zeile".into(), 1));
        archive(&mut app, 2, vec![serde_json::json!({"id":"response", "type":"assistant", "text":"Neue Tool-Aktivität"})]);
        let live = frame(&mut app, size, vec![]);
        assert!(live.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == "Neue Tool-Aktivität")));
        assert_eq!(read(&live).unwrap().height(), panel.height());
        archive(&mut app, 3, vec![serde_json::json!({"id":"response", "type":"assistant", "text":long})]);
        let single = frame(&mut app, size, vec![]);
        let line = single.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.job.text.starts_with("Letzte Ausgabe") => Some((t, shape.clip_rect)),
            _ => None,
        }).unwrap();
        assert_eq!(line.0.galley.rows.len(), 1);
        assert!(line.0.pos.x + line.0.galley.size().x > line.1.right());
        assert!(line.1.right() < panel.right());
        assert!(single.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(t)
            if t.galley.job.text == "Implementer" && (t.pos.x-panel.left()).abs()<1.0
                && t.pos.y < panel.top() && t.pos.y > panel.top()-ACTIVITY_HEADER_HEIGHT-1.0)));
        let checkbox = ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new("test-flow-session-activity")).unwrap());
        click(&mut app, size, checkbox);
        let hidden = frame(&mut app, size, vec![]);
        assert!(app.settings.hide_overview_session_activity && read(&hidden).is_none());
        assert_eq!(card().height(), compact.height());
        click(&mut app, size, checkbox);
        assert!(!app.settings.hide_overview_session_activity);
        archive(&mut app, 4, vec![]);
        assert!(read(&frame(&mut app, size, vec![])).is_none());
    }
}

#[test]
fn indexed_overview_follows_the_active_agent_and_ignores_server_captions() {
    let mut app=crate::tests::fixture();
    app.settings.page=Page::Overview;
    app.settings.hide_overview_session_activity=false;
    app.factory_flow.motion=false;
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(factory_protocol::desktop_reads::CAPABILITY.into());
    snapshot.questions.clear();
    snapshot.commands[0].state=CommandState::Accepted;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::Running;
    let ticket=snapshot.tickets[0].id;
    let implementer=snapshot.commands[0].id;
    let mut review=snapshot.commands[0].clone();
    review.id=CommandId::new();
    review.agent_spec.as_mut().unwrap().role="reviewer".into();
    review.agent_spec.as_mut().unwrap().review_of=Some(ticket);
    let reviewer=review.id;
    snapshot.commands.push(review);
    let caption="$ read crates/factory-gui/src/app.rs";
    snapshot.intent_session_activity.insert(ticket,caption.into());
    let size=egui::vec2(1800.0,1000.0);
    let texts=|app: &mut App| {
        let mut text=Vec::new();
        for shape in frame(app,size,vec![]).shapes {crate::tests::shape_text(&shape.shape,&mut text);}
        text
    };
    let seed=|app: &mut App, id, text: &str| {
        app.factory_flow.activity.entry(id).or_default().lines=vec![
            LayoutJob::simple(text.into(), activity_font(), Color32::LIGHT_GRAY, f32::INFINITY).into()];
    };
    texts(&mut app);
    seed(&mut app, implementer, "Implementation output");
    let text=texts(&mut app);
    assert!(text.iter().any(|t|t=="Implementation output"));
    assert!(!text.iter().any(|t|t==caption));

    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status=TicketState::Validating;
    assert!(!texts(&mut app).iter().any(|t|t=="Implementation output"));
    seed(&mut app, reviewer, "Review output");
    let text=texts(&mut app);
    assert!(text.iter().any(|t|t=="Reviewer") && text.iter().any(|t|t=="Review output"));
    assert!(!text.iter().any(|t|t==caption));
}

#[test]
fn server_rollback_clears_the_preview_and_ignores_an_in_flight_archive() {
    use crate::backend::Event;
    let mut app = crate::tests::fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.event_cursor = 10;
    let root = snapshot.commands[0].id;
    let mut rolled_back = snapshot.clone();
    rolled_back.boot_id = BootId::new();
    rolled_back.event_cursor = 5;

    app.factory_flow.activity.insert(root, ActivityPreview {
        request: Some(42),
        lines: vec![LayoutJob::simple("Before rollback".into(), activity_font(), Color32::LIGHT_GRAY, f32::INFINITY).into()],
        ..Default::default()
    });
    app.backend.emit_for_test(Event::Snapshot(Ok(rolled_back)));
    app.backend.emit_for_test(Event::OverviewArchive(root, 42, Ok(vec![])));
    app.receive();

    assert!(!app.factory_flow.activity.contains_key(&root));
}
