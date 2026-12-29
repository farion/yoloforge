#[test]
fn overview_cards_are_in_place_on_reflow_and_on_return() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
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
        ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-task", id)))).unwrap()
    };
    frame(&mut app, size, vec![]);
    let first = card_rect(id);

    let preceding_id = preceding.id;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets.push(preceding);
    frame(&mut app, size, vec![]);
    let second = card_rect(id);
    assert!(second.top() > first.top());
    assert!((second.top() - card_rect(preceding_id).bottom() - design::FLOW_CARD_GAP).abs() < 0.1);

    app.settings.page = Page::Tasks;
    frame(&mut app, size, vec![]);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::Validating;
    app.settings.page = Page::Overview;
    frame(&mut app, size, vec![]);
    let validation: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-lane", "validation")))).unwrap();
    let returned = card_rect(id);
    assert!((returned.left() - validation.left()).abs() < 0.1);
    assert!((returned.top() - validation.top() - 74.0).abs() < 0.1);
}

#[test]
fn acceptance_card_opens_the_indexed_session_without_accepting() {
    use factory_protocol::desktop_reads::{self, IntentContext, IntentIntegration, IntentIntegrationEvent, IntentIntegrationStep, IntentRow};
    use factory_protocol::project_sync::{IntegrationStatus, MergerIntegrationProgress};

    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.server_capabilities.push(desktop_reads::CAPABILITY.into());
    s.server_capabilities.push(factory_protocol::INTENT_ACTION_CAPABILITY.into());
    s.tickets[0].status = TicketState::WaitingAcceptance;
    s.questions.clear();
    let intent = IntentRow::from_ticket(&s.tickets[0]);
    let id = intent.id;
    let mut commands = std::mem::take(&mut s.commands);
    let root = commands[0].session_root();
    commands[0].state = CommandState::Succeeded;
    let streams = std::mem::take(&mut s.streams);

    let size = egui::vec2(1360.0, 900.0);
    for _ in 0..3 { frame(&mut app, size, vec![]); }
    let card: Rect = app.backend.context().data(|d|
        d.get_temp(egui::Id::new(("test-flow-task", id)))).unwrap();
    click(&mut app, size, card);
    assert_eq!(app.tabs.len(),1,"The compact card opens locally before its context arrives");

    app.backend.emit_for_test(crate::backend::Event::IntentContext(id, Ok(IntentContext {
        workspaces: Default::default(),
        integration_pending: false,
        intent, commands, streams, questions: vec![], next_before: None,
        problem: None, runner_offline: false, review_outcomes: Default::default(),
        integration: Some(IntentIntegration {
            timeline: None,
            progress: MergerIntegrationProgress {
                integration: 1, status: IntegrationStatus::Integrated, commit: None,
                validation_state: None, branch: Some("main".into()), target_confirmed: true,
                working: false, blocker: None, delivery_reason: None,
            },
            steps: vec![IntentIntegrationStep {
                at_ms: 1_786_000_000_000,
                log: None, validation_log_run: None, git_log_sequence: None,
                event: IntentIntegrationEvent::Integrated { commit: "a".repeat(40) },
            }],
        }),
    })));
    app.receive();
    assert_eq!(app.active_tab, 1);
    let tab = &app.tabs[0];
    assert_eq!(tab.intent, Some(id));
    assert_eq!(tab.root, root);
    assert_eq!(app.intent_integrations[&id].steps[0].at_ms, 1_786_000_000_000);
    assert!(app.settings.pending.is_empty(), "opening the card does not accept the Intent");
}

#[test]
fn optimistic_close_reflows_immediately_and_reverses_with_a_visible_error() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(factory_protocol::INTENT_ACTION_CAPABILITY.into());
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
    let rect = |id| ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", id)))).unwrap();
    let scroll = || ctx.data(|d| d.get_temp::<(Vec2, Vec2)>(egui::Id::new("test-flow-scroll-size"))).unwrap();
    for _ in 0..2 { frame(&mut app, size, vec![]); }
    let before = rect(id);
    let neighbor = rect(next_id);
    let original_scroll = scroll();
    let button = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-intent-accept", id)))).unwrap();
    click(&mut app, size, button);
    assert!(app.factory_flow.hidden.contains(&id), "click must hide before a response arrives");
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
    assert_eq!(scroll().0.x, original_scroll.0.x, "animation cannot widen scroll content");
    assert_eq!(scroll().1.x, original_scroll.1.x, "animation cannot add a vertical scrollbar");
    app.backend.emit_for_test(crate::backend::Event::Request(request, Err(crate::backend::Failure {
        message: "Acceptance rejected by server".into(), uncertain: false,
    })));
    app.receive();
    app.factory_flow.last_wall = Some(u64::MAX);
    let output = frame(&mut app, size, vec![]);
    assert!(!app.factory_flow.hidden.contains(&id));
    assert!((rect(id).left() - departing.left()).abs() < 0.1, "reverse from the current position");
    let mut texts = Vec::new();
    for shape in output.shapes { crate::tests::shape_text(&shape.shape, &mut texts); }
    assert!(texts.iter().any(|text| text.contains("Acceptance rejected by server")));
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
    state.observe("factory", &snapshot, false, 100 + design::FLOW_TRANSITION_MS as u64);
    assert_eq!(state.progress(since), 1.0, "offline restoration must complete");
    assert_eq!(state.clock, 0, "agent animation still freezes offline");
    assert_eq!(state.position(id, Stage::Result, egui::vec2(0.0, 100.0), false),
        egui::vec2(0.0, 100.0), "neighbor reflow must also finish offline");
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
        assert!(lanes(&snapshot, &state, None).iter().all(|lane|
            lane.cards.iter().all(|card| card.ticket.id != id)));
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
    state.visible.insert(ticket.id, DepartingCard {
        ticket: ticket.clone(), position: egui::vec2(800.0, 100.0),
        size: design::FLOW_CARD_SIZE, since: 0,
        activity: None,
    });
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
    for (page, width) in [(Page::Overview, 1360.0), (Page::Tasks, 820.0), (Page::Tasks, 1360.0)] {
        let mut app = crate::tests::fixture();
        app.settings.page = page;
        app.factory_flow.motion = false;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.push(factory_protocol::INTENT_ACTION_CAPABILITY.into());
        s.tickets[0].status = TicketState::WaitingAcceptance;
        s.tickets[0].key = "YOLO-226".into();
        let title = task_intent_text(&s.tickets[0]);
        let id = s.tickets[0].id;
        let revision = s.tickets[0].revision;
        let size = egui::vec2(width, 900.0);
        for _ in 0..2 { frame(&mut app, size, vec![]); }
        let output = frame(&mut app, size, vec![]);
        let ctx = app.backend.context().clone();
        let button: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-intent-accept", id)))).unwrap();
        let status_fill = design::pill_fill(crate::views::intent_pill_color(TicketState::WaitingAcceptance));
        let pill = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.fill == status_fill && r.rect.right() < button.left() => Some(r.rect),
            _ => None,
        }).unwrap();
        assert_eq!(button.width(), design::INTENT_ACCEPT_WIDTH);
        assert!(button.height() > pill.height());
        let card_key = if page == Page::Overview { "test-flow-task" } else { "test-task-card" };
        let card: Rect = ctx.data(|d| d.get_temp(egui::Id::new((card_key, id)))).unwrap();
        assert_eq!(button.left() - card.right(), design::INTENT_ACCEPT_GAP);
        assert_eq!(button.top(), card.top());
        assert_eq!(button.bottom(), card.bottom());
        let check = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == egui_phosphor::regular::CHECK
                && button.contains(text.pos) => Some(text),
            _ => None,
        }).unwrap();
        let ink = check.galley.mesh_bounds.translate(check.pos.to_vec2());
        assert!((ink.center().x - button.center().x).abs() < 0.01);
        assert!((ink.center().y - button.center().y).abs() < 0.01);
        assert_eq!(check.fallback_color, Color32::WHITE);
        assert!(check.galley.job.sections.iter().all(|section| section.format.color == Color32::WHITE));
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
            let card: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-task", id)))).unwrap();
            assert!(!card.intersects(button));
            assert!(card.contains_rect(pill));
            let title = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == title && card.contains(text.pos) => Some(text.pos),
                _ => None,
            }).unwrap();
            assert_eq!(title.x, pill.left());
            assert_eq!(title.y - pill.bottom(), 4.0);
        } else {
            let title: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-row-title", id)))).unwrap();
            assert!(title.right() < button.left());
        }
        let hovered = frame(&mut app, size, vec![egui::Event::PointerMoved(button.center())]);
        assert!(hovered.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.rect == button && rect.fill == design::HOVER_FILL)));
        click(&mut app, size, button);
        click(&mut app, size, button);
        assert!(app.tabs.is_empty() && app.detail.is_none());
        let [request] = app.settings.pending.as_slice() else { panic!("expected one acceptance") };
        assert_eq!(request.path, format!("/v1/tasks/{id}/action"));
        let body: factory_protocol::RunIntentAction = serde_json::from_value(request.body.clone()).unwrap();
        assert_eq!(body.action, factory_protocol::IntentAction::Accept);
        assert_eq!(body.expected_revision, revision);
    }
}

#[test]
fn overview_sidebar_replaces_clock_when_only_acceptance_cards_remain() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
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
        output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if row.contains(t.pos) => Some(t.galley.job.text.clone()),
            _ => None,
        }).collect()
    }

    let text = sidebar_icons(&mut app);
    assert!(text.iter().any(|s| s == design::ACCEPTANCE_ICON), "{text:?}");
    assert!(!text.iter().any(|s| s == icons::QUESTION));

    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[1].status = TicketState::WaitingAcceptance;
    let text = sidebar_icons(&mut app);
    assert!(text.iter().any(|s| s == design::ACCEPTANCE_ICON), "{text:?}");
    assert!(!text.iter().any(|s| s == icons::CLOCK));

    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[1].status = TicketState::ImplementationNeedsReply;
    let text = sidebar_icons(&mut app);
    assert!(text.iter().any(|s| s == icons::QUESTION), "{text:?}");
    assert!(!text.iter().any(|s| s == design::ACCEPTANCE_ICON));

    // After the last card is accepted, neither badge remains.
    for ticket in &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets {
        ticket.status = TicketState::Accepted;
    }
    let s = app.snapshot.as_ref().unwrap();
    assert_eq!(factory_attention(s, &app.factory_flow, app.settings.project), None);
}

#[test]
fn overview_sidebar_and_cards_follow_the_selected_project() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    app.settings.hide_overview_session_activity = false;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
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
    assert!(crate::model::active_intent_problems(s, project.id).next().is_some());
    s.projects.push(project);
    let preview = "Factory · Fehlgeschlagen";
    let size = egui::vec2(1680.0, 900.0);
    let ctx = app.backend.context().clone();
    let row = || ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-project-navigation", Page::Overview))).unwrap());
    let has_icon = |output: &egui::FullOutput, icon: &str, color| {
        output.shapes.iter().any(|entry| matches!(&entry.shape,
            egui::Shape::Text(t) if row().contains(t.pos) && t.galley.job.text == icon && t.galley.job.sections[0].format.color == color))
    };
    let selected = app.settings.project;
    let output = frame(&mut app, size, vec![]);
    assert!(has_icon(&output, icons::QUESTION, crate::app::PURPLE));
    assert!(ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-flow-task", running.id)))).is_none());
    app.set_project(Some(running.project_id));
    // Let the shell observe the initial snapshot before populating the preview cache.
    let _ = frame(&mut app, size, vec![]);
    app.factory_flow.activity.entry(run.id).or_default().lines = vec![
        LayoutJob::simple(preview.into(), activity_font(), Color32::LIGHT_GRAY, f32::INFINITY).into()];
    let output = frame(&mut app, size, vec![]);
    assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
        egui::Shape::Text(t) if t.galley.job.text == preview)));
    assert!(has_icon(&output, icons::GEAR_SIX, BLUE));

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.commands[1].state = CommandState::Failed;
    s.tickets.iter_mut().find(|t| t.id == running.id).unwrap().status = TicketState::HandoffBlocked;
    let output = frame(&mut app, size, vec![]);
    assert!(has_icon(&output, icons::WARNING_CIRCLE, RED));
    let failed_card: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-task", running.id)))).unwrap();
    assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
        egui::Shape::Text(t) if failed_card.contains(t.pos) && t.galley.job.text == TicketState::HandoffBlocked.label_de())));
    assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
        egui::Shape::Rect(r) if failed_card.contains_rect(r.rect) && r.fill == design::pill_fill(RED))));

    app.set_project(selected);
    assert!(has_icon(&frame(&mut app, size, vec![]), icons::QUESTION, crate::app::PURPLE));
}

#[test]
fn overview_acceptance_keeps_order_when_a_result_leaves() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let mut result = s.tickets[0].clone();
    result.status = TicketState::WaitingAcceptance;
    result.created_unix_ms = 20;
    let mut same_time = result.clone();
    same_time.id = TicketId::new();
    let (first, second) = if result.id > same_time.id { (result, same_time) } else { (same_time, result) };
    let mut third = second.clone();
    third.id = TicketId::new();
    third.created_unix_ms = 10;
    third.priority = u8::MAX;
    let state = FlowState::default();
    let order = |s: &Snapshot| lanes(s, &state, None)[Stage::Result as usize].cards.iter()
        .map(|card| card.ticket.id).collect::<Vec<_>>();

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
            if index == 4 { app.snapshot = None; }
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(973.3, 617.7))),
                events: vec![egui::Event::PointerMoved(egui::pos2(950.0, 590.0))],
                time: Some(index as f64 * 0.04),
                ..Default::default()
            };
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap()
                .native_pixels_per_point = Some(pixels_per_point);
            let output = ctx.run(input, |ctx| app.draw_shell(ctx));
            assert!(crate::skeleton::tests::overview_visible(&output));
            let viewport = output.shapes.iter().find_map(|entry| match &entry.shape {
                egui::Shape::Rect(rect) if rect.rect.height() == 54.0
                    && rect.fill == design::FLOW_HEADER_FILL => Some(entry.clip_rect),
                _ => None,
            }).unwrap();
            let mut geometry = Vec::new();
            for entry in &output.shapes {
                let egui::Shape::Rect(rect) = &entry.shape else { continue };
                if !rect.rect.intersect(entry.clip_rect).intersect(viewport).is_positive()
                    || rect.rect.contains_rect(viewport) { continue; }
                let fill = rect.fill;
                assert!(fill == design::FLOW_HEADER_FILL
                    || fill == Color32::from_rgb(27, 31, 39)
                    || ((43..=53).contains(&fill.r())
                        && fill.g() == fill.r() + 5 && fill.b() == fill.r() + 12),
                    "unexpected non-placeholder rectangle in loading viewport: {rect:?}");
                // Header font metrics can settle on the first scaled frame.
                // The placeholders must stay fixed within the content viewport.
                geometry.push(rect.rect.translate(-viewport.min.to_vec2())
                    .round_to_pixels(pixels_per_point));
            }
            if let Some(previous) = &previous {
                assert_eq!(&geometry, previous, "loading shell must not shift between frames");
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
    let query = ViewQuery { view: "overview".into(), project, navigation_project: project,
        overview_project: project, ..Default::default() };
    let size = egui::vec2(1680.0, 900.0);
    let rendered = |app: &mut App, label: &str| {
        let output = frame(app, size, vec![]);
        if label == crate::tr!("Wird geladen …") {
            return crate::skeleton::tests::overview_visible(&output);
        }
        let mut text = vec![];
        for entry in &output.shapes { crate::tests::shape_text(&entry.shape, &mut text); }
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
        app.backend.emit_for_test(crate::backend::Event::DesktopView(query, page, vec![]));
        app.receive();
    };
    publish(&mut app, ViewQuery { view: "tasks".into(), ..query.clone() }, false);
    app.set_page(Page::Overview);
    assert!(rendered(&mut app, loading));
    assert!(!rendered(&mut app, &empty_lane));

    publish(&mut app, query.clone(), false);
    assert!(!rendered(&mut app, loading));
    assert!(rendered(&mut app, &format!("{title} (25)")));
    app.set_project(Some(other));
    assert!(rendered(&mut app, loading));

    publish(&mut app, ViewQuery { project: Some(other), navigation_project: Some(other),
        overview_project: Some(other), ..query }, true);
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
    snapshot.projects.iter_mut().find(|p| p.id == project).unwrap().max_sessions = 8;
    let template = snapshot.tickets[0].clone();
    snapshot.tickets = (0..20).map(|i| Ticket {
        id: TicketId::new(), project_id: project, status: TicketState::WaitingAcceptance,
        created_unix_ms: i, ..template.clone()
    }).collect();
    let oldest = snapshot.tickets[0].id;
    snapshot.tickets.push(Ticket {
        id: TicketId::new(), project_id: project, status: TicketState::InProgress, ..template
    });
    app.snapshot = Some(snapshot.into());
    let size = egui::vec2(1680.0, 5000.0);
    let text_rect = |output: &egui::FullOutput, text: &str| output.shapes.iter().find_map(|entry| match &entry.shape {
        egui::Shape::Text(t) if t.galley.job.text == text => Some(t.visual_bounding_rect()),
        _ => None,
    });
    let rendered = |app: &App| app.backend.context().data_mut(|d| {
        let id = egui::Id::new(("test-flow-task", oldest));
        let present = d.get_temp::<Rect>(id).is_some();
        d.remove::<Rect>(id);
        present
    });
    let output = frame(&mut app, size, vec![]);
    assert!(text_rect(&output, "Warten auf Abnahme (20)").is_some());
    assert!(rendered(&app));
    assert!(text_rect(&output, "1 weitere Intents").is_none());

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let template = snapshot.tickets[0].clone();
    snapshot.tickets.push(Ticket {
        id: TicketId::new(), created_unix_ms: 20, ..template
    });
    let output = frame(&mut app, size, vec![]);
    assert!(text_rect(&output, "Warten auf Abnahme (21)").is_some());
    assert!(text_rect(&output, "Implementer (1 Intents) · Limit 8").is_some());
    assert!(text_rect(&output, "Nächste Seite").is_none());
    assert!(text_rect(&output, "Erste Seite").is_none());
    assert!(!rendered(&app));
    click(&mut app, size, text_rect(&output, "1 weitere Intents").unwrap());
    let expanded = frame(&mut app, size, vec![]);
    assert!(rendered(&app));
    assert!(text_rect(&expanded, "Weniger anzeigen").is_some());
    assert!(text_rect(&expanded, "Implementer (1 Intents) · Limit 8").is_some());
}

#[test]
fn overview_capacity_header_does_not_count_or_hide_waiting_session_cards() {
    crate::i18n::set_language(crate::i18n::Language::German);
    let mut app=crate::tests::fixture();
    app.settings.page=Page::Overview;
    app.factory_flow.motion=false;
    let project=app.settings.project.unwrap();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    let template=snapshot.tickets[0].clone();
    snapshot.tickets=(0..4).map(|i| Ticket {
        id:TicketId::new(),project_id:project,
        status:if i==3 {TicketState::ExecutionWaitingCapacity} else {TicketState::InProgress},
        ..template.clone()
    }).collect();
    snapshot.project_capacity.insert(project,factory_protocol::ProjectCapacity {occupied:3,limit:3,waiting:1});
    let output=frame(&mut app,egui::vec2(1680.0,1400.0),vec![]);
    assert!(output.shapes.iter().any(|entry|matches!(&entry.shape,egui::Shape::Text(t)
        if t.galley.job.text=="Implementer (3/3) · 1 wartend")));
    let snapshot=app.snapshot.as_ref().unwrap();
    let lanes=lanes(snapshot,&app.factory_flow,Some(project));
    assert_eq!(lanes.iter().find(|lane|lane.stage==Stage::Execution).unwrap().cards.len(),4);
    assert_eq!(TicketState::ExecutionWaitingCapacity.pill_status(),"technical");
    assert!(!TicketState::ExecutionWaitingCapacity.requires_attention());
}

#[test]
fn overview_menu_wait_colors_follow_every_intent_timeout() {
    use factory_protocol::desktop_reads::OverviewAttention;
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let since = 1_000_000;
    for &status in TicketState::ALL.iter().filter(|state|
        state.visible_overview_column().is_some() && state.pill_status() == "technical")
    {
        s.tickets[0].status = status;
        s.tickets[0].state_changed_unix_ms = since;
        let deadline = status.wait_yellow_after_ms().map(|limit| since + limit);
        let tile = card(&s, &s.tickets[0]);
        for now in [since - 1, since, deadline.unwrap_or(since + 900_000) - 1,
            deadline.unwrap_or(since + 900_000), u64::MAX]
        {
            let expected = if status.presentation_status(since, now) == "technical" {
                FactoryAttention::Waiting
            } else { FactoryAttention::WaitingNormal };
            assert_eq!(tile.attention_at(now), expected, "{status:?}/{now}");
            assert_eq!(FactoryAttention::from_indexed(OverviewAttention::Waiting, false, deadline, now),
                expected, "{status:?}/{now}");
            assert!(matches!(expected.indicator(), design::RowIndicator::Status(icon, color, _)
                if icon == icons::CLOCK && color == if expected == FactoryAttention::Waiting { AMBER } else { BLUE }));
        }
    }
}

#[test]
fn overview_waiting_uses_a_quiet_yellow_clock_unless_work_or_attention_takes_priority() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let project = Some(s.tickets[0].project_id);
    let flow = FlowState::default();
    s.tickets[0].status = TicketState::WaitingRunner;
    assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::Waiting));
    assert!(matches!(FactoryAttention::Waiting.indicator(),
        design::RowIndicator::Status(icon, color, _) if icon == icons::CLOCK && color == AMBER));

    let mut other = s.tickets[0].clone();
    other.id = TicketId::new();
    s.tickets.push(other);
    for (status, expected) in [
        (TicketState::InProgress, FactoryAttention::Working),
        (TicketState::WaitingAcceptance, FactoryAttention::Waiting),
        (TicketState::TargetMainConfirmed, FactoryAttention::Waiting),
        (TicketState::ImplementationNeedsReply, FactoryAttention::Questions),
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
    assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::WaitingAcceptance));

    let mut working = s.tickets[0].clone();
    working.id = TicketId::new();
    working.status = TicketState::InProgress;
    s.tickets.push(working);
    assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::Working));

    for status in [TicketState::WaitingRunner, TicketState::RecoveryQueued, TicketState::IntegrationQueued] {
        s.tickets[1].status = status;
        assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::Waiting));
    }
    s.tickets[1].status = TicketState::WaitingAcceptance;
    assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::WaitingAcceptance));

    s.tickets[0].status = TicketState::ImplementationNeedsReply;
    assert_eq!(factory_attention(&s, &flow, project), Some(FactoryAttention::Questions));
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
    assert_eq!(factory_attention(&s, &flow, Some(s.tickets[0].project_id)), Some(FactoryAttention::Questions));
    flow.expanded.insert("implementation".into());
    assert_eq!(factory_attention(&s, &flow, Some(s.tickets[0].project_id)), Some(FactoryAttention::Blocked));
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
