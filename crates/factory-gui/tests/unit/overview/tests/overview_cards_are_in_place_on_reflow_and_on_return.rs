#[test]
fn overview_cards_are_in_place_on_reflow_and_on_return() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    let snapshot = app.fixture_snapshot_mut();
    snapshot.commands.clear();
    snapshot.questions.clear();
    let ticket = &mut snapshot.tickets[0];
    ticket.status = TicketState::Backlog;
    ticket.execution_command = None;
    let id = ticket.id;
    let mut preceding = ticket.clone();
    preceding.id = TicketId::new();
    preceding.priority += 1;

    let size = egui::vec2(1800.0, 1000.0);
    let ctx = app.backend.context().clone();
    let card_rect = |id| -> Rect {
        ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-task", id))))
            .unwrap()
    };
    frame(&mut app, size, vec![]);
    let first = card_rect(id);

    let preceding_id = preceding.id;
    app.fixture_snapshot_mut().tickets.push(preceding);
    frame(&mut app, size, vec![]);
    let second = card_rect(id);
    assert!(second.top() > first.top());
    assert!((second.top() - card_rect(preceding_id).bottom() - design::FLOW_CARD_GAP).abs() < 0.1);

    app.settings.page = Page::Tasks;
    frame(&mut app, size, vec![]);
    app.fixture_snapshot_mut().tickets[0].status = TicketState::Validating;
    app.settings.page = Page::Overview;
    frame(&mut app, size, vec![]);
    let validation: Rect = ctx
        .data(|d| d.get_temp(egui::Id::new(("test-flow-lane", "validation"))))
        .unwrap();
    let returned = card_rect(id);
    assert!((returned.left() - validation.left()).abs() < 0.1);
    assert!((returned.top() - validation.top() - 74.0).abs() < 0.1);
}

#[test]
fn acceptance_card_opens_the_indexed_session_without_accepting() {
    use factory_protocol::desktop_reads::{
        self, IntentContext, IntentIntegration, IntentIntegrationEvent, IntentIntegrationStep,
        IntentRow,
    };
    use factory_protocol::project_sync::{IntegrationStatus, MergerIntegrationProgress};

    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let s = app.fixture_snapshot_mut();
    s.server_capabilities.push(desktop_reads::CAPABILITY.into());
    s.server_capabilities
        .push(factory_protocol::INTENT_ACTION_CAPABILITY.into());
    s.tickets[0].status = TicketState::WaitingAcceptance;
    s.questions.clear();
    let intent = IntentRow::from_ticket(&s.tickets[0]);
    let id = intent.id;
    let mut commands = std::mem::take(&mut s.commands);
    let root = commands[0].session_root();
    commands[0].state = CommandState::Succeeded;
    let streams = std::mem::take(&mut s.streams);

    let size = egui::vec2(1360.0, 900.0);
    for _ in 0..3 {
        frame(&mut app, size, vec![]);
    }
    let card: Rect = app
        .backend
        .context()
        .data(|d| d.get_temp(egui::Id::new(("test-flow-task", id))))
        .unwrap();
    click(&mut app, size, card);
    assert_eq!(
        app.tabs.len(),
        1,
        "The compact card opens locally before its context arrives"
    );

    app.backend
        .emit_for_test(crate::backend::Event::IntentContext(
            id,
            Ok(IntentContext {
                workspaces: Default::default(),
                integration_pending: false,
                intent,
                commands,
                streams,
                questions: vec![],
                next_before: None,
                problem: None,
                runner_offline: false,
                review_outcomes: Default::default(),
                integration: Some(IntentIntegration {
                    timeline: None,
                    progress: MergerIntegrationProgress {
                        integration: 1,
                        status: IntegrationStatus::Integrated,
                        commit: None,
                        validation_state: None,
                        branch: Some("main".into()),
                        target_confirmed: true,
                        working: false,
                        blocker: None,
                        delivery_reason: None,
                    },
                    steps: vec![IntentIntegrationStep {
                        at_ms: 1_786_000_000_000,
                        log: None,
                        validation_log_run: None,
                        git_log_sequence: None,
                        event: IntentIntegrationEvent::Integrated {
                            commit: "a".repeat(40),
                        },
                    }],
                }),
            }),
        ));
    app.receive();
    assert_eq!(app.active_tab, 1);
    let tab = &app.tabs[0];
    assert_eq!(tab.intent, Some(id));
    assert_eq!(tab.root, root);
    assert_eq!(
        app.intent_integrations[&id].steps[0].at_ms,
        1_786_000_000_000
    );
    assert!(
        app.settings.pending.is_empty(),
        "opening the card does not accept the Intent"
    );
}

#[test]
fn optimistic_close_reflows_immediately_and_reverses_with_a_visible_error() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    let snapshot = app.fixture_snapshot_mut();
    snapshot
        .server_capabilities
        .push(factory_protocol::INTENT_ACTION_CAPABILITY.into());
    snapshot.commands.clear();
    snapshot.questions.clear();
    snapshot.tickets[0].status = TicketState::WaitingAcceptance;
    snapshot.tickets[0].created_unix_ms = 2;
    let id = snapshot.tickets[0].id;
    let mut next = snapshot.tickets[0].clone();
    next.id = TicketId::new();
    next.created_unix_ms -= 1;
    let next_id = next.id;
    snapshot.tickets.push(next);
    let size = egui::vec2(1800.0, 1000.0);
    let ctx = app.backend.context().clone();
    let rect = |id| {
        ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id))))
            .unwrap()
    };
    let scroll = || {
        ctx.data(|d| d.get_temp::<(Vec2, Vec2)>(egui::Id::new("test-flow-scroll-size")))
            .unwrap()
    };
    for _ in 0..2 {
        frame(&mut app, size, vec![]);
    }
    let before = rect(id);
    let neighbor = rect(next_id);
    let original_scroll = scroll();
    let button = ctx
        .data(|d| d.get_temp::<Rect>(egui::Id::new(("test-intent-accept", id))))
        .unwrap();
    click(&mut app, size, button);
    assert!(
        app.factory_flow.hidden.contains(&id),
        "click must hide before a response arrives"
    );
    let request = app.settings.pending[0].id;
    app.factory_flow.last_wall = Some(u64::MAX);
    frame(&mut app, size, vec![]);
    assert!(!app.factory_flow.visible.contains_key(&id));
    app.factory_flow.clock += design::FLOW_TRANSITION_MS as u64 / 2;
    app.factory_flow.dismissal_clock += design::FLOW_TRANSITION_MS as u64 / 2;
    app.factory_flow.last_wall = Some(u64::MAX);
    frame(&mut app, size, vec![]);
    let departing = rect(id);
    assert!(departing.left() > before.left());
    assert!(rect(next_id).top() < neighbor.top());
    assert!(rect(next_id).top() > before.top());
    assert_eq!(
        scroll().0.x,
        original_scroll.0.x,
        "animation cannot widen scroll content"
    );
    assert_eq!(
        scroll().1.x,
        original_scroll.1.x,
        "animation cannot add a vertical scrollbar"
    );
    app.backend.emit_for_test(crate::backend::Event::Request(
        request,
        Err(crate::backend::Failure {
            message: "Acceptance rejected by server".into(),
            uncertain: false,
        }),
    ));
    app.receive();
    app.factory_flow.last_wall = Some(u64::MAX);
    let output = frame(&mut app, size, vec![]);
    assert!(!app.factory_flow.hidden.contains(&id));
    assert!(
        (rect(id).left() - departing.left()).abs() < 0.1,
        "reverse from the current position"
    );
    let texts = crate::tests::frame_text(&output);
    assert!(texts
        .iter()
        .any(|text| text.contains("Acceptance rejected by server")));
    app.factory_flow.clock += design::FLOW_TRANSITION_MS as u64;
    app.factory_flow.dismissal_clock += design::FLOW_TRANSITION_MS as u64;
    app.factory_flow.last_wall = Some(u64::MAX);
    frame(&mut app, size, vec![]);
    assert_eq!(rect(id).left(), before.left());
    assert!(app.factory_flow.close_errors.contains_key(&id));
}

#[test]
fn failed_close_returns_even_offline_and_repeated_delivery_errors_do_not_restart_it() {
    let snapshot = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let id = snapshot.tickets[0].id;
    let mut state = FlowState::default();
    state.observe("factory", &snapshot, true, 100);
    state.position(id, Stage::Result, Vec2::ZERO, false);
    state.dismissal_lanes[Stage::Result as usize] = true;
    state.position(id, Stage::Result, egui::vec2(0.0, 100.0), true);
    state.accept_started(id, 17);
    state.accept_result(17, Some("Connection failed"), true);
    let (since, _) = state.returning[&id];
    state.observe(
        "factory",
        &snapshot,
        false,
        100 + design::FLOW_TRANSITION_MS as u64,
    );
    assert_eq!(
        state.progress(since),
        1.0,
        "offline restoration must complete"
    );
    assert_eq!(state.clock, 0, "agent animation still freezes offline");
    assert_eq!(
        state.position(id, Stage::Result, egui::vec2(0.0, 100.0), false),
        egui::vec2(0.0, 100.0),
        "neighbor reflow must also finish offline"
    );
    state.accept_result(17, Some("Still offline"), true);
    assert_eq!(state.returning[&id].0, since);
    assert_eq!(state.close_errors[&id], "Still offline");
    state.accept_result(17, None, false);
    assert!(state.hidden.contains(&id));
    assert!(!state.close_errors.contains_key(&id));
}

#[test]
fn successful_close_stays_hidden_until_the_snapshot_catches_up() {
    let snapshot = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let id = snapshot.tickets[0].id;
    let mut state = FlowState::default();
    state.accept_started(id, 17);
    state.accept_result(17, None, false);
    for _ in 0..3 {
        assert!(lanes(&snapshot, &state, None)
            .iter()
            .all(|lane| lane.cards.iter().all(|card| card.ticket.id != id)));
    }
    assert!(!state.accept_requests.contains_key(&17));
    assert!(state.close_errors.is_empty());
}

#[test]
fn externally_removed_card_keeps_an_exit_visual_and_reflows_its_lane() {
    let mut snapshot = (*crate::tests::fixture().snapshot.unwrap()).clone();
    snapshot.tickets[0].status = TicketState::WaitingAcceptance;
    let ticket = snapshot.tickets[0].clone();
    let mut state = FlowState::default();
    state.changed_lanes(&lanes(&snapshot, &state, None));
    state.visible.insert(
        ticket.id,
        DepartingCard {
            ticket: ticket.clone(),
            position: egui::vec2(800.0, 100.0),
            size: design::FLOW_CARD_SIZE,
            since: 0,
            activity: None,
        },
    );
    snapshot.tickets.clear();
    state.reconcile_cards(&BTreeSet::new());
    assert!(state.departures.contains_key(&ticket.id));
    assert!(state.changed_lanes(&lanes(&snapshot, &state, None))[Stage::Result as usize]);
    state.clock = design::FLOW_TRANSITION_MS as u64;
    state.dismissal_clock = design::FLOW_TRANSITION_MS as u64;
    state.reconcile_cards(&BTreeSet::new());
    assert!(state.departures.is_empty());
}

#[test]
fn acceptance_checkmark_submits_once_from_overview_and_list_without_opening_the_intent() {
    for (page, width) in [
        (Page::Overview, 1360.0),
        (Page::Tasks, 820.0),
        (Page::Tasks, 1360.0),
    ] {
        let mut app = crate::tests::fixture();
        app.settings.page = page;
        app.factory_flow.motion = false;
        let s = app.fixture_snapshot_mut();
        s.server_capabilities
            .push(factory_protocol::INTENT_ACTION_CAPABILITY.into());
        s.tickets[0].status = TicketState::WaitingAcceptance;
        s.tickets[0].key = "YOLO-226".into();
        let title = task_intent_text(&s.tickets[0]);
        let id = s.tickets[0].id;
        let revision = s.tickets[0].revision;
        let size = egui::vec2(width, 900.0);
        for _ in 0..2 {
            frame(&mut app, size, vec![]);
        }
        let output = frame(&mut app, size, vec![]);
        let ctx = app.backend.context().clone();
        let button: Rect = ctx
            .data(|d| d.get_temp(egui::Id::new(("test-intent-accept", id))))
            .unwrap();
        let status_fill = design::pill_fill(crate::views::intent_pill_color(
            TicketState::WaitingAcceptance,
        ));
        let pill = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(r) if r.fill == status_fill && r.rect.right() < button.left() => {
                    Some(r.rect)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(button.width(), design::INTENT_ACCEPT_WIDTH);
        assert!(button.height() > pill.height());
        let card_key = if page == Page::Overview {
            "test-flow-task"
        } else {
            "test-task-card"
        };
        let card: Rect = ctx
            .data(|d| d.get_temp(egui::Id::new((card_key, id))))
            .unwrap();
        assert_eq!(button.left() - card.right(), design::INTENT_ACCEPT_GAP);
        assert_eq!(button.top(), card.top());
        assert_eq!(button.bottom(), card.bottom());
        let check = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.job.text == egui_phosphor::regular::CHECK
                        && button.contains(text.pos) =>
                {
                    Some(text)
                }
                _ => None,
            })
            .unwrap();
        let ink = check.galley.mesh_bounds.translate(check.pos.to_vec2());
        assert!((ink.center().x - button.center().x).abs() < 0.01);
        assert!((ink.center().y - button.center().y).abs() < 0.01);
        assert_eq!(check.fallback_color, Color32::WHITE);
        assert!(check
            .galley
            .job
            .sections
            .iter()
            .all(|section| section.format.color == Color32::WHITE));
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.rect == button && rect.fill == crate::app::PURPLE)));
        // Cards use a subdued status border; only the action has full intensity.
        let border = crate::app::PURPLE.gamma_multiply(0.8);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.rect == card && rect.stroke.color == border)));
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if card.contains_rect(rect.rect)
                && rect.rect.width() == 3.0 && rect.fill == border)));
        if page == Page::Overview {
            let card: Rect = ctx
                .data(|d| d.get_temp(egui::Id::new(("test-flow-task", id))))
                .unwrap();
            assert!(!card.intersects(button));
            assert!(card.contains_rect(pill));
            let title = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if text.galley.job.text == title && card.contains(text.pos) =>
                    {
                        Some(text.pos)
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(title.x, pill.left());
            let explanation = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if card.contains(text.pos)
                            && text.galley.job.text
                                == TicketState::WaitingAcceptance
                                    .explanation(crate::i18n::is_german()) =>
                    {
                        Some(text)
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(explanation.pos.y - pill.bottom(), 4.0);
            assert!(title.y > explanation.pos.y + explanation.galley.size().y);
        } else {
            let title: Rect = ctx
                .data(|d| d.get_temp(egui::Id::new(("test-task-row-title", id))))
                .unwrap();
            assert!(title.right() < button.left());
        }
        let hovered = frame(
            &mut app,
            size,
            vec![egui::Event::PointerMoved(button.center())],
        );
        assert!(hovered.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.rect == button && rect.fill == design::HOVER_FILL)));
        click(&mut app, size, button);
        click(&mut app, size, button);
        assert!(app.tabs.is_empty() && app.detail.is_none());
        let [request] = app.settings.pending.as_slice() else {
            panic!("expected one acceptance")
        };
        assert_eq!(request.path, format!("/v1/tasks/{id}/action"));
        let body: factory_protocol::RunIntentAction =
            serde_json::from_value(request.body.clone()).unwrap();
        assert_eq!(body.action, factory_protocol::IntentAction::Accept);
        assert_eq!(body.expected_revision, revision);
    }
}

#[test]
fn overview_sidebar_replaces_clock_when_only_acceptance_cards_remain() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let s = app.fixture_snapshot_mut();
    complete(s);
    s.tickets[0].status = TicketState::TargetMainConfirmed;
    s.tickets[0].state_changed_unix_ms = now_ms();
    let mut other = s.tickets[0].clone();
    other.id = TicketId::new();
    other.execution_command = None;
    other.status = TicketState::Accepted;
    s.tickets.push(other);

    fn sidebar_icons(app: &mut App) -> Vec<String> {
        let output = frame(app, egui::vec2(1360.0, 900.0), vec![]);
        let row = app.backend.context().data(|d| {
            d.get_temp::<Rect>(egui::Id::new(("test-project-navigation", Page::Overview)))
                .unwrap()
        });
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if row.contains(t.pos) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect()
    }

    let text = sidebar_icons(&mut app);
    assert!(
        text.iter().any(|s| s == design::ACCEPTANCE_ICON),
        "{text:?}"
    );
    assert!(!text.iter().any(|s| s == icons::QUESTION));

    app.fixture_snapshot_mut().tickets[1].status = TicketState::WaitingAcceptance;
    let text = sidebar_icons(&mut app);
    assert!(
        text.iter().any(|s| s == design::ACCEPTANCE_ICON),
        "{text:?}"
    );
    assert!(!text.iter().any(|s| s == icons::CLOCK));

    app.fixture_snapshot_mut().tickets[1].status = TicketState::ImplementationNeedsReply;
    let text = sidebar_icons(&mut app);
    assert!(text.iter().any(|s| s == icons::QUESTION), "{text:?}");
    assert!(!text.iter().any(|s| s == design::ACCEPTANCE_ICON));

    // After the last card is accepted, neither badge remains.
    for ticket in &mut app.fixture_snapshot_mut().tickets {
        ticket.status = TicketState::Accepted;
    }
    let s = app.snapshot.as_ref().unwrap();
    assert_eq!(
        factory_attention(s, &app.factory_flow, app.settings.project),
        None
    );
}

#[test]
fn overview_sidebar_and_cards_follow_the_selected_project() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    app.settings.hide_overview_session_activity = false;
    let s = app.fixture_without_questions();
    s.tickets[0].routing_note = factory_protocol::DISCUSSION_OPEN_NOTE.into();
    s.tickets[0].status = TicketState::DiscussionNeedsDecision;
    let discussion = s.commands[0].agent_spec.as_mut().unwrap();
    discussion.discussion = true;
    discussion.read_only = true;
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;

    let mut project = s.projects[0].clone();
    project.id = ProjectId::new();
    s.projects.push(project.clone());
    let mut running = s.tickets[0].clone();
    running.id = TicketId::new();
    running.project_id = project.id;
    running.routing_note.clear();
    running.status = TicketState::InProgress;
    let mut stream = s.streams[0].clone();
    stream.id = StreamId::new();
    stream.project_id = project.id;
    stream.ticket_ids = vec![running.id];
    let mut run = s.commands[0].clone();
    run.id = CommandId::new();
    run.stream_id = stream.id;
    run.state = CommandState::Accepted;
    run.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let spec = run.agent_spec.as_mut().unwrap();
    spec.discussion = false;
    spec.read_only = false;
    running.execution_command = Some(run.id);
    s.tickets.push(running.clone());
    s.streams.push(stream);
    s.commands.push(run.clone());

    // This Inbox blocker is from a project that has no cards on the board.
    project.id = ProjectId::new();
    project.deleted = true;
    let mut inbox_only = running.clone();
    inbox_only.id = TicketId::new();
    inbox_only.project_id = project.id;
    inbox_only.status = TicketState::HandoffBlocked;
    s.intent_problems.push(factory_protocol::IntentProblem {
        ticket_id: inbox_only.id,
        command_id: run.id,
        reason: "Blocked".into(),
        solution: None,
        mcp: None,
    });
    s.tickets.push(inbox_only);
    assert!(crate::model::active_intent_problems(s, project.id)
        .next()
        .is_some());
    s.projects.push(project);
    let preview = "Factory · Fehlgeschlagen";
    let size = egui::vec2(1680.0, 900.0);
    let ctx = app.backend.context().clone();
    let row = || {
        ctx.data(|d| {
            d.get_temp::<Rect>(egui::Id::new(("test-project-navigation", Page::Overview)))
                .unwrap()
        })
    };
    let has_icon = |output: &egui::FullOutput, icon: &str, color| {
        output.shapes.iter().any(|entry| matches!(&entry.shape,
            egui::Shape::Text(t) if row().contains(t.pos) && t.galley.job.text == icon && t.galley.job.sections[0].format.color == color))
    };
    let selected = app.settings.project;
    let output = frame(&mut app, size, vec![]);
    assert!(has_icon(&output, icons::QUESTION, crate::app::PURPLE));
    assert!(ctx
        .data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", running.id))))
        .is_none());
    app.set_project(Some(running.project_id));
    // Let the shell observe the initial snapshot before populating the preview cache.
    let _ = frame(&mut app, size, vec![]);
    app.factory_flow.activity.entry(run.id).or_default().lines = vec![LayoutJob::simple(
        preview.into(),
        activity_font(),
        Color32::LIGHT_GRAY,
        f32::INFINITY,
    )
    .into()];
    let output = frame(&mut app, size, vec![]);
    assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
        egui::Shape::Text(t) if t.galley.job.text == preview)));
    assert!(has_icon(&output, icons::GEAR_SIX, BLUE));

    let s = app.fixture_snapshot_mut();
    s.commands[1].state = CommandState::Failed;
    s.tickets
        .iter_mut()
        .find(|t| t.id == running.id)
        .unwrap()
        .status = TicketState::HandoffBlocked;
    let output = frame(&mut app, size, vec![]);
    assert!(has_icon(&output, icons::WARNING_CIRCLE, RED));
    let failed_card: Rect = ctx
        .data(|d| d.get_temp(egui::Id::new(("test-flow-task", running.id))))
        .unwrap();
    assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
        egui::Shape::Text(t) if failed_card.contains(t.pos) && t.galley.job.text == TicketState::HandoffBlocked.label_de())));
    assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
        egui::Shape::Rect(r) if failed_card.contains_rect(r.rect) && r.fill == design::pill_fill(RED))));

    app.set_project(selected);
    assert!(has_icon(
        &frame(&mut app, size, vec![]),
        icons::QUESTION,
        crate::app::PURPLE
    ));
}
