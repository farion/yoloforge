#[test]
fn overview_acceptance_keeps_order_when_a_result_leaves() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let mut result = s.tickets[0].clone();
    result.status = TicketState::WaitingAcceptance;
    result.created_unix_ms = 20;
    let mut same_time = result.clone();
    same_time.id = TicketId::new();
    let (first, second) = if result.id > same_time.id {
        (result, same_time)
    } else {
        (same_time, result)
    };
    let mut third = second.clone();
    third.id = TicketId::new();
    third.created_unix_ms = 10;
    third.priority = u8::MAX;
    let state = FlowState::default();
    let order = |s: &Snapshot| {
        lanes(s, &state, None)[Stage::Result as usize]
            .cards
            .iter()
            .map(|card| card.ticket.id)
            .collect::<Vec<_>>()
    };

    s.tickets = vec![second.clone(), first.clone(), third.clone()];
    assert_eq!(order(&s), [first.id, second.id, third.id]);

    // The accepted result leaves; the older result's priority does not move it up.
    s.tickets[1].status = TicketState::Accepted;
    assert_eq!(order(&s), [second.id, third.id]);
}

#[test]
fn overview_loading_shell_stays_still_without_scrollbars() {
    use egui::emath::GuiRounding;
    for pixels_per_point in [1.0, 1.25, 1.5, 2.0] {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.connecting = true;
        app.online = false;
        app.error = None;
        let ctx = app.backend.context().clone();
        let mut previous = None;
        for index in 0..8 {
            // Exercise both initial connection and reconnecting with old data.
            if index == 4 {
                app.snapshot = None;
            }
            let mut input = egui::RawInput {
                events: vec![egui::Event::PointerMoved(egui::pos2(950.0, 590.0))],
                time: Some(index as f64 * 0.04),
                ..crate::tests::frame_input(egui::vec2(973.3, 617.7), vec![])
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(pixels_per_point);
            let output = ctx.run(input, |ctx| app.draw_shell(ctx));
            assert!(crate::skeleton::tests::overview_visible(&output));
            let viewport = output
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Rect(rect)
                        if rect.rect.height() == 54.0 && rect.fill == design::FLOW_HEADER_FILL =>
                    {
                        Some(entry.clip_rect)
                    }
                    _ => None,
                })
                .unwrap();
            let mut geometry = Vec::new();
            for entry in &output.shapes {
                let egui::Shape::Rect(rect) = &entry.shape else {
                    continue;
                };
                if !rect
                    .rect
                    .intersect(entry.clip_rect)
                    .intersect(viewport)
                    .is_positive()
                    || rect.rect.contains_rect(viewport)
                {
                    continue;
                }
                let fill = rect.fill;
                assert!(
                    fill == design::FLOW_HEADER_FILL
                        || fill == Color32::from_rgb(27, 31, 39)
                        || ((43..=53).contains(&fill.r())
                            && fill.g() == fill.r() + 5
                            && fill.b() == fill.r() + 12),
                    "unexpected non-placeholder rectangle in loading viewport: {rect:?}"
                );
                // Header font metrics can settle on the first scaled frame.
                // The placeholders must stay fixed within the content viewport.
                geometry.push(
                    rect.rect
                        .translate(-viewport.min.to_vec2())
                        .round_to_pixels(pixels_per_point),
                );
            }
            if let Some(previous) = &previous {
                assert_eq!(
                    &geometry, previous,
                    "loading shell must not shift between frames"
                );
            }
            previous = Some(geometry);
        }
    }
}

#[test]
fn overview_loads_until_the_requested_project_arrives_even_when_empty() {
    use factory_protocol::desktop_reads::{ViewQuery, SCROLL_CAPABILITY};
    crate::i18n::set_language(crate::i18n::Language::German);
    let mut app = crate::tests::fixture();
    let mut snapshot = app.snapshot.as_deref().unwrap().clone();
    snapshot.server_capabilities.push(SCROLL_CAPABILITY.into());
    let other = ProjectId::new();
    let mut other_project = snapshot.projects[0].clone();
    other_project.id = other;
    snapshot.projects.push(other_project);
    app.snapshot = Some(Arc::new(snapshot.clone()));
    let project = app.settings.project;
    let query = ViewQuery {
        view: "overview".into(),
        project,
        navigation_project: project,
        overview_project: project,
        ..Default::default()
    };
    let size = egui::vec2(1680.0, 900.0);
    let rendered = |app: &mut App, label: &str| {
        let output = frame(app, size, vec![]);
        if label == crate::tr!("Wird geladen …") {
            return crate::skeleton::tests::overview_visible(&output);
        }
        let text = crate::tests::frame_text(&output);
        text.iter().any(|text| text == label)
    };
    let loading = crate::tr!("Wird geladen …");
    let title = crate::tr!("Warten auf Abnahme");
    let empty_lane = format!("{title} (0)");

    frame(&mut app, size, vec![]); // Request Intents for this same project.
    let publish = |app: &mut App, query: ViewQuery, empty| {
        let mut page = crate::scroll_window::tests::page(&snapshot, 100);
        if query.view == "overview" {
            page.next = None;
            page.previous = None;
        }
        if empty {
            page.rows.clear();
        }
        for row in &mut page.rows {
            row.project_id = query.project.unwrap();
            row.status = TicketState::WaitingAcceptance;
        }
        page.snapshot.tickets = page.rows.iter().map(|row| row.list_ticket()).collect();
        app.backend
            .emit_for_test(crate::backend::Event::DesktopView(query, page, vec![]));
        app.receive();
    };
    publish(
        &mut app,
        ViewQuery {
            view: "tasks".into(),
            ..query.clone()
        },
        false,
    );
    app.set_page(Page::Overview);
    assert!(rendered(&mut app, loading));
    assert!(!rendered(&mut app, &empty_lane));

    publish(&mut app, query.clone(), false);
    assert!(!rendered(&mut app, loading));
    assert!(rendered(&mut app, &format!("{title} (25)")));
    app.set_project(Some(other));
    assert!(rendered(&mut app, loading));

    publish(
        &mut app,
        ViewQuery {
            project: Some(other),
            navigation_project: Some(other),
            overview_project: Some(other),
            ..query
        },
        true,
    );
    assert!(!rendered(&mut app, loading));
    assert!(rendered(&mut app, &empty_lane));
}

#[test]
fn overview_opens_only_the_selected_lane_stack_without_page_navigation() {
    crate::i18n::set_language(crate::i18n::Language::German);
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let project = app.settings.project.unwrap();
    let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    snapshot
        .projects
        .iter_mut()
        .find(|p| p.id == project)
        .unwrap()
        .max_sessions = 8;
    let template = snapshot.tickets[0].clone();
    snapshot.tickets = (0..20)
        .map(|i| Ticket {
            id: TicketId::new(),
            project_id: project,
            status: TicketState::WaitingAcceptance,
            created_unix_ms: i,
            ..template.clone()
        })
        .collect();
    let oldest = snapshot.tickets[0].id;
    snapshot.tickets.push(Ticket {
        id: TicketId::new(),
        project_id: project,
        status: TicketState::InProgress,
        ..template
    });
    app.snapshot = Some(snapshot.into());
    let size = egui::vec2(1680.0, 5000.0);
    let text_rect = |output: &egui::FullOutput, text: &str| {
        output.shapes.iter().find_map(|entry| match &entry.shape {
            egui::Shape::Text(t) if t.galley.job.text == text => Some(t.visual_bounding_rect()),
            _ => None,
        })
    };
    let rendered = |app: &App| {
        app.backend.context().data_mut(|d| {
            let id = egui::Id::new(("test-flow-task", oldest));
            let present = d.get_temp::<Rect>(id).is_some();
            d.remove::<Rect>(id);
            present
        })
    };
    let output = frame(&mut app, size, vec![]);
    assert!(text_rect(&output, "Warten auf Abnahme (20)").is_some());
    assert!(rendered(&app));
    assert!(text_rect(&output, "1 weitere Intents").is_none());

    let snapshot = app.fixture_snapshot_mut();
    let template = snapshot.tickets[0].clone();
    snapshot.tickets.push(Ticket {
        id: TicketId::new(),
        created_unix_ms: 20,
        ..template
    });
    let output = frame(&mut app, size, vec![]);
    assert!(text_rect(&output, "Warten auf Abnahme (21)").is_some());
    assert!(text_rect(&output, "Implementer (1 Intents) · Limit 8").is_some());
    assert!(text_rect(&output, "Nächste Seite").is_none());
    assert!(text_rect(&output, "Erste Seite").is_none());
    assert!(!rendered(&app));
    click(
        &mut app,
        size,
        text_rect(&output, "1 weitere Intents").unwrap(),
    );
    let expanded = frame(&mut app, size, vec![]);
    assert!(rendered(&app));
    assert!(text_rect(&expanded, "Weniger anzeigen").is_some());
    assert!(text_rect(&expanded, "Implementer (1 Intents) · Limit 8").is_some());
}

#[test]
fn overview_capacity_header_does_not_count_or_hide_waiting_session_cards() {
    crate::i18n::set_language(crate::i18n::Language::German);
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let project = app.settings.project.unwrap();
    let snapshot = app.fixture_snapshot_mut();
    let template = snapshot.tickets[0].clone();
    snapshot.tickets = (0..13)
        .map(|i| Ticket {
            id: TicketId::new(),
            project_id: project,
            status: if i >= 4 {
                TicketState::WaitingSource
            } else if i == 3 {
                TicketState::ExecutionWaitingCapacity
            } else {
                TicketState::InProgress
            },
            ..template.clone()
        })
        .collect();
    snapshot.project_capacity.insert(
        project,
        factory_protocol::ProjectCapacity {
            occupied: 3,
            limit: 3,
            waiting: 1,
        },
    );
    let output = frame(&mut app, egui::vec2(1680.0, 1400.0), vec![]);
    assert!(output
        .shapes
        .iter()
        .any(|entry| matches!(&entry.shape,egui::Shape::Text(t)
        if t.galley.job.text=="Implementer (3/3) · 1 auf Platz wartend")));
    let snapshot = app.snapshot.as_ref().unwrap();
    let lanes = lanes(snapshot, &app.factory_flow, Some(project));
    assert_eq!(
        lanes
            .iter()
            .find(|lane| lane.stage == Stage::Routing)
            .unwrap()
            .cards
            .len(),
        9
    );
    assert_eq!(
        lanes
            .iter()
            .find(|lane| lane.stage == Stage::Execution)
            .unwrap()
            .cards
            .len(),
        4
    );
    assert_eq!(
        TicketState::ExecutionWaitingCapacity.pill_status(),
        "technical"
    );
    assert!(!TicketState::ExecutionWaitingCapacity.requires_attention());
}

#[test]
fn overview_menu_wait_colors_follow_every_intent_timeout() {
    use factory_protocol::desktop_reads::OverviewAttention;
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let since = 1_000_000;
    for &status in TicketState::ALL.iter().filter(|state| {
        state.visible_overview_column().is_some() && state.pill_status() == "technical"
    }) {
        s.tickets[0].status = status;
        s.tickets[0].state_changed_unix_ms = since;
        let deadline = status.wait_yellow_after_ms().map(|limit| since + limit);
        let tile = card(&s, &s.tickets[0]);
        for now in [
            since - 1,
            since,
            deadline.unwrap_or(since + 900_000) - 1,
            deadline.unwrap_or(since + 900_000),
            u64::MAX,
        ] {
            let expected = if status.presentation_status(since, now) == "technical" {
                FactoryAttention::Waiting
            } else {
                FactoryAttention::WaitingNormal
            };
            assert_eq!(tile.attention_at(now), expected, "{status:?}/{now}");
            assert_eq!(
                FactoryAttention::from_indexed(OverviewAttention::Waiting, false, deadline, now),
                expected,
                "{status:?}/{now}"
            );
            assert!(
                matches!(expected.indicator(), design::RowIndicator::Status(icon, color, _)
                if icon == icons::CLOCK && color == if expected == FactoryAttention::Waiting { AMBER } else { BLUE })
            );
        }
    }
}

#[test]
fn overview_waiting_uses_a_quiet_yellow_clock_unless_work_or_attention_takes_priority() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let project = Some(s.tickets[0].project_id);
    let flow = FlowState::default();
    s.tickets[0].status = TicketState::WaitingRunner;
    assert_eq!(
        factory_attention(&s, &flow, project),
        Some(FactoryAttention::Waiting)
    );
    assert!(matches!(FactoryAttention::Waiting.indicator(),
        design::RowIndicator::Status(icon, color, _) if icon == icons::CLOCK && color == AMBER));

    let mut other = s.tickets[0].clone();
    other.id = TicketId::new();
    s.tickets.push(other);
    for (status, expected) in [
        (TicketState::InProgress, FactoryAttention::Working),
        (TicketState::WaitingAcceptance, FactoryAttention::Waiting),
        (TicketState::TargetMainConfirmed, FactoryAttention::Waiting),
        (
            TicketState::ImplementationNeedsReply,
            FactoryAttention::Questions,
        ),
        (TicketState::HandoffBlocked, FactoryAttention::Blocked),
    ] {
        s.tickets[1].status = status;
        assert_eq!(factory_attention(&s, &flow, project), Some(expected));
    }
    assert!(matches!(FactoryAttention::Working.indicator(),
        design::RowIndicator::Activity(color, _) if color == BLUE));
}

#[test]
fn overview_attention_prefers_work_to_acceptance_but_not_to_questions() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let project = Some(s.tickets[0].project_id);
    let flow = FlowState::default();
    s.tickets[0].status = TicketState::WaitingAcceptance;
    assert_eq!(
        factory_attention(&s, &flow, project),
        Some(FactoryAttention::WaitingAcceptance)
    );

    let mut working = s.tickets[0].clone();
    working.id = TicketId::new();
    working.status = TicketState::InProgress;
    s.tickets.push(working);
    assert_eq!(
        factory_attention(&s, &flow, project),
        Some(FactoryAttention::Working)
    );

    for status in [
        TicketState::WaitingRunner,
        TicketState::RecoveryQueued,
        TicketState::IntegrationQueued,
    ] {
        s.tickets[1].status = status;
        assert_eq!(
            factory_attention(&s, &flow, project),
            Some(FactoryAttention::Waiting)
        );
    }
    s.tickets[1].status = TicketState::WaitingAcceptance;
    assert_eq!(
        factory_attention(&s, &flow, project),
        Some(FactoryAttention::WaitingAcceptance)
    );

    s.tickets[0].status = TicketState::ImplementationNeedsReply;
    assert_eq!(
        factory_attention(&s, &flow, project),
        Some(FactoryAttention::Questions)
    );
}

#[test]
fn overview_attention_excludes_cards_in_a_collapsed_stack() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.tickets[0].status = TicketState::ImplementationNeedsReply;
    let mut flow = FlowState::default();
    for _ in 1..design::FLOW_VISIBLE_CARDS {
        let mut question = s.tickets[0].clone();
        question.id = TicketId::new();
        s.tickets.push(question);
    }
    let mut failed = s.tickets[0].clone();
    failed.id = TicketId::new();
    failed.status = TicketState::ExecutionModelMissing;
    failed.routing_note = factory_protocol::DISCUSSION_OPEN_NOTE.into();
    failed.execution_command = None;
    s.tickets.push(failed);
    assert_eq!(
        factory_attention(&s, &flow, Some(s.tickets[0].project_id)),
        Some(FactoryAttention::Questions)
    );
    flow.expanded.insert("implementation".into());
    assert_eq!(
        factory_attention(&s, &flow, Some(s.tickets[0].project_id)),
        Some(FactoryAttention::Blocked)
    );
}

fn click(app: &mut App, size: Vec2, rect: Rect) {
    let pos = rect.center();
    for pressed in [true, false] {
        frame(
            app,
            size,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
}
