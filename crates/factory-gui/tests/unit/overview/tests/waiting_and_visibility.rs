#[test]
fn queued_intent_stays_in_orchestrator_when_waiting_for_session() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    s.commands.clear();
    s.questions.clear();
    s.tickets[0].status = TicketState::Backlog;
    s.tickets[0].execution_command = None;
    s.tickets[0].routing_note = "Wartet auf Orchestrator".into();
    let flow = FlowState::default();
    let visible = lanes(&s, &flow, None);
    let queued = &visible[Stage::Routing as usize].cards;
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].status_label(&s), crate::tr!("Eingereiht"));

    for note in [
        "Orchestrator: vorhandene Session. Passende Vorarbeit",
        "Wartet auf erfolgreichen Abschluss der ausgewaehlten Session",
        "Session wartet auf Abschluss/Archiv",
        "Fortsetzung wartet auf Tokenbudget",
    ] {
        s.tickets[0].routing_note = note.into();
        s.tickets[0].status = TicketState::WaitingSession;
        let visible = lanes(&s, &flow, None);
        let [tile] = visible[Stage::Routing as usize].cards.as_slice() else {
            panic!("{note}: expected one Orchestrator card");
        };
        assert_eq!(tile.ticket.id, s.tickets[0].id);
        assert_eq!(tile.status(&s), TicketState::WaitingSession.label_de());
        assert!(!tile.active);
    }
}

#[test]
fn opencode_initialization_replaces_implementation_pill_in_orchestrator() {
    let mut app = crate::tests::fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.commands[0].state = CommandState::Pending;
    s.commands[0].agent_progress = None;
    s.tickets[0].status = TicketState::DispatchPreparing;
    s.runners[0].opencode = OpenCodeStatus::Unavailable;
    let tile = card(s, &s.tickets[0]);
    assert_eq!(tile.stage, Stage::Routing);
    assert_eq!(tile.color(s), BLUE);

    app.set_page(Page::Overview);
    let output = frame(&mut app, egui::vec2(1800.0, 1000.0), vec![]);
    let text = crate::tests::frame_text(&output);
    assert!(text
        .iter()
        .any(|text| text == TicketState::DispatchPreparing.label_de()));
    assert!(!text.iter().any(|text| text == crate::tr!("Implementieren")));

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.runners[0].opencode = OpenCodeStatus::Ready {
        version: "test".into(),
    };
    assert_eq!(
        card(s, &s.tickets[0]).status_label(s),
        TicketState::DispatchPreparing.label_de()
    );
    s.runners[0].opencode = OpenCodeStatus::Unavailable;
    s.runners[0].connection = ConnectionState::Unreachable;
    assert_eq!(
        card(s, &s.tickets[0]).status_label(s),
        crate::tr!("Wartet auf Runner")
    );
    assert!(!card(s, &s.tickets[0]).working);
    assert_eq!(card(s, &s.tickets[0]).stage, Stage::Routing);
}

#[test]
fn opencode_initialization_uses_the_linked_orchestrator_run() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.questions.clear();
    s.tickets[0].status = TicketState::Ready;
    s.tickets[0].execution_command = None;
    s.streams[0].ticket_ids.clear();
    s.intent_routing_commands
        .insert(s.tickets[0].id, s.commands[0].id);
    s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
    let progress = s.commands[0].agent_progress.as_mut().unwrap();
    progress.phase = AgentPhase::Unknown;
    progress.summary = "Supported OpenCode service unavailable; no external write attempted".into();
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.stage, Stage::Routing);
    assert_eq!(tile.status_label(&s), TicketState::Ready.label_de());

    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.runners[0].opencode = OpenCodeStatus::Unavailable;
    s.tickets[0].status = TicketState::Dispatching;
    assert_eq!(
        card(&s, &s.tickets[0]).status_label(&s),
        TicketState::Dispatching.label_de()
    );
}

#[test]
fn session_wait_is_yellow_in_intent_details_and_overview() {
    let mut app = crate::tests::fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.commands.clear();
    s.questions.clear();
    let ticket = &mut s.tickets[0];
    ticket.status = TicketState::WaitingSession;
    ticket.execution_command = None;
    ticket.routing_note = "Wartet auf erfolgreichen Abschluss der ausgewählten Session".into();
    let id = ticket.id;

    let label = TicketState::WaitingSession.label_de();
    let size = egui::vec2(1800.0, 1000.0);
    for (page, fill) in [
        (Page::Tasks, design::pill_fill(AMBER)),
        (Page::Overview, design::pill_fill(AMBER)),
    ] {
        app.set_page(page);
        if page == Page::Tasks {
            app.detail = Some(id);
        }
        let output = frame(&mut app, size, vec![]);
        let text = crate::tests::frame_text(&output);
        assert!(text.iter().any(|text| text == label), "{page:?}");
        assert!(
            output.shapes.iter().any(|shape| match &shape.shape {
                egui::Shape::Rect(rect) => rect.fill == fill,
                _ => false,
            }),
            "{page:?} must render the expected status pill color"
        );
    }
}

#[test]
fn background_execution_does_not_light_up_routing() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    let project = Some(s.tickets[0].project_id);
    s.questions.clear();
    s.tickets.clear();
    s.streams[0].ticket_ids.clear();
    let command = &mut s.commands[0];
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    assert!(!orchestration_active(&s, project));

    s.commands[0].agent_spec.as_mut().unwrap().role = "supervisor".into();
    assert!(!orchestration_active(&s, project));
    s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
    assert!(orchestration_active(&s, project));

    s.commands[0].kind = CommandKind::PrepareWorkspace;
    s.commands[0].agent_progress = None;
    s.streams[0].goal = "Orchestrator".into();
    assert!(orchestration_active(&s, project));
}

#[test]
fn status_gear_follows_agent_activity_across_execution_and_validation() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    s.questions.clear();
    for phase in [
        AgentPhase::Starting,
        AgentPhase::Running,
        AgentPhase::Finalizing,
    ] {
        s.commands[0].agent_progress.as_mut().unwrap().phase = phase;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.starting_execution(), phase == AgentPhase::Starting);
        assert_eq!(tile.color(&s), BLUE);
        assert_eq!(
            tile.status_gear_angle(true, 300),
            Some(std::f32::consts::FRAC_PI_4)
        );
        assert_eq!(tile.status_gear_angle(false, 300), Some(0.0));
    }
    for (phase, state) in [
        (
            AgentPhase::WaitingInput,
            TicketState::ImplementationNeedsReply,
        ),
        (
            AgentPhase::Unknown,
            TicketState::ImplementationWaitingRunner,
        ),
        (AgentPhase::Succeeded, TicketState::WaitingAcceptance),
    ] {
        s.commands[0].agent_progress.as_mut().unwrap().phase = phase;
        s.tickets[0].status = state;
        assert_eq!(card(&s, &s.tickets[0]).status_gear_angle(true, 300), None);
    }

    s.commands[0].agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    s.tickets[0].status = TicketState::IntegrationRetry;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.stage, Stage::Validation);
    assert_eq!(
        tile.status_gear_angle(true, 300),
        Some(std::f32::consts::FRAC_PI_4)
    );
}

#[test]
fn untitled_submitted_intent_animates_only_when_the_factory_starts_work() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.commands.clear();
    s.tickets[0].execution_command = None;
    s.tickets[0].prompt = Some("Test prompt".into());
    for state in [TicketState::DispatchPreparing, TicketState::Dispatching] {
        s.tickets[0].status = state;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.status(&s), crate::tr!("Analysiere Intent"));
        assert!(tile.active && tile.working);
        assert_eq!(
            tile.status_gear_angle(true, 300),
            Some(std::f32::consts::FRAC_PI_4)
        );
        assert_ne!(
            tile.status_gear_angle(true, 600),
            tile.status_gear_angle(true, 300)
        );
    }
    for state in [
        TicketState::Backlog,
        TicketState::Ready,
        TicketState::Draft,
        TicketState::WaitingRunner,
        TicketState::DispatchBlocked,
    ] {
        s.tickets[0].status = state;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(
            tile.status(&s),
            crate::model::task_status(&s, &s.tickets[0])
        );
        assert_eq!(tile.status_gear_angle(true, 300), None);
    }
    s.tickets[0].status = TicketState::Backlog;
    s.tickets[0].intent_title = Some("Generated title".into());
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(
        tile.status(&s),
        crate::model::task_status(&s, &s.tickets[0])
    );
    assert_eq!(tile.status_gear_angle(true, 300), None);
}

#[test]
fn canonical_wait_does_not_inherit_active_work_from_an_old_command() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.questions.clear();
    s.commands[0].state = CommandState::Accepted;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    for &state in TicketState::ALL
        .iter()
        .filter(|state| state.pill_status() == "technical")
    {
        s.tickets[0].status = state;
        s.tickets[0].state_changed_unix_ms = now_ms();
        let tile = card(&s, &s.tickets[0]);
        assert!(!tile.working && !tile.active, "{state:?}");
        assert_eq!(tile.color(&s), BLUE, "{state:?}");
        assert_eq!(tile.status_gear_angle(true, 300), None);
        assert!(!state.milestone_working(), "{state:?}");
    }
}

#[test]
fn queued_intents_are_yellow_and_active_orchestration_gets_a_gear() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.questions.clear();
    s.streams[0].ticket_ids.clear();
    s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].execution_command = None;
    s.tickets[0].status = TicketState::Ready;
    for (note, status) in [
        (
            "Session wartet auf freien Platz",
            TicketState::WaitingSession,
        ),
        ("Wartet auf verfügbaren Runner", TicketState::WaitingRunner),
        ("Wartet auf laufenden Orchestrator", TicketState::Backlog),
    ] {
        s.tickets[0].routing_note = note.into();
        s.tickets[0].status = status;
        let tile = card(&s, &s.tickets[0]);
        assert_eq!(tile.status(&s), status.label_de());
        assert_eq!(tile.color(&s), crate::views::intent_pill_color(status));
        assert!(tile.status_gear_angle(true, 300).is_none());
    }
    s.tickets[0].routing_note = "Orchestrator entscheidet ueber die Session".into();
    s.tickets[0].status = TicketState::Dispatching;
    s.intent_routing_commands
        .insert(s.tickets[0].id, s.commands[0].id);
    let tile = card(&s, &s.tickets[0]);
    assert_eq!(tile.status(&s), crate::tr!("Analysiere Intent"));
    assert!(tile.status_gear_angle(true, 300).is_some());
    s.commands[0].state = CommandState::Pending;
    s.tickets[0].status = TicketState::DispatchWaiting;
    assert!(card(&s, &s.tickets[0])
        .status_gear_angle(true, 300)
        .is_none());
}

#[test]
fn errors_and_unanswered_work_stay_in_overview() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    let mut state = FlowState::default();
    state.observe("test", &s, true, 100_000);
    s.commands[0].state = CommandState::Failed;
    s.tickets[0].status = TicketState::HandoffBlocked;
    state.observe("test", &s, true, 222_000);
    state.observe("test", &s, true, 999_000);
    assert_eq!(flow_cards(&s, None).count(), 1);
    assert!(card(&s, &s.tickets[0]).failure.is_some());
    complete(&mut s);
    let mut question = crate::tests::fixture().snapshot.unwrap().questions[0].clone();
    question.command_id = s.commands[0].id;
    s.questions.push(question);
    s.tickets[0].status = TicketState::ImplementationNeedsReply;
    state.observe("test", &s, true, 1_000_000);
    assert_eq!(flow_cards(&s, None).count(), 1);
    assert_eq!(card(&s, &s.tickets[0]).stage, Stage::Execution);
}

#[test]
fn old_archive_stays_hidden_and_only_motion_freezes_offline() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    let mut state = FlowState::default();
    complete(&mut s);
    state.observe("test", &s, true, 300_000);
    assert_eq!(flow_cards(&s, None).count(), 0);
    s.commands[0].state = CommandState::Accepted;
    s.tickets[0].status = TicketState::InProgress;
    state.observe("test", &s, true, 301_000);
    complete(&mut s);
    s.tickets[0].state_changed_unix_ms = 302_000;
    state.observe("test", &s, true, 302_000);
    let id = s.tickets[0].id;
    assert_eq!(
        state.position(id, Stage::Routing, Vec2::ZERO, false),
        Vec2::ZERO
    );
    state.position(id, Stage::Execution, egui::vec2(100.0, 0.0), false);
    state.observe("test", &s, true, 302_200);
    let position = state.position(id, Stage::Execution, egui::vec2(100.0, 0.0), false);
    assert!(position.x > 0.0 && position.x < 100.0);
    state.observe("test", &s, false, 400_000);
    state.observe("test", &s, false, 900_000);
    assert_eq!(
        state.position(id, Stage::Execution, egui::vec2(100.0, 0.0), false),
        position
    );
    assert_eq!(flow_cards(&s, None).count(), 0);
    state.motion = false;
    assert_eq!(
        state.position(id, Stage::Result, egui::vec2(400.0, 20.0), false),
        egui::vec2(400.0, 20.0)
    );
}

#[test]
fn cancelled_intents_disappear_from_the_flow_and_remain_in_the_archive() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let state = FlowState::default();
    s.commands.clear();
    s.tickets[0].status = TicketState::Backlog;
    assert_eq!(
        lanes(&s, &state, None)[0].cards[0].ticket.id,
        s.tickets[0].id
    );
    s.tickets[0].draft = true;
    s.tickets[0].status = TicketState::Draft;
    assert!(
        lanes(&s, &state, None)
            .iter()
            .all(|lane| lane.cards.is_empty()),
        "Drafts must stay outside the Overview flow"
    );
    s.tickets[0].draft = false;
    s.tickets[0].status = TicketState::Cancelled;
    assert!(lanes(&s, &state, None)
        .iter()
        .all(|lane| lane.cards.is_empty()));
    assert_eq!(task_bucket(&s, &s.tickets[0]), TaskBucket::Archive);
    assert_eq!(
        crate::model::task_status(&s, &s.tickets[0]),
        crate::tr!("Abgebrochen")
    );
}

#[test]
fn project_filter_and_runner_stacks_prioritize_waiting_work() {
    let app = crate::tests::fixture();
    let mut s = (*app.snapshot.unwrap()).clone();
    let first = s.tickets[0].project_id;
    s.tickets[0].status = TicketState::ImplementationNeedsReply;
    let second = ProjectId::new();
    for index in 0..7 {
        let mut t = s.tickets[0].clone();
        t.id = TicketId::new();
        t.project_id = if index == 6 { second } else { first };
        t.execution_command = None;
        t.status = TicketState::InProgress;
        t.priority = 3;
        // Share the actual stream, except the task from another project.
        if index != 6 {
            s.streams[0].ticket_ids.push(t.id);
        }
        s.tickets.push(t);
    }
    let state = FlowState::default();
    let global = lanes(&s, &state, None);
    let scoped = lanes(&s, &state, Some(first));
    assert_eq!(global.iter().map(|l| l.cards.len()).sum::<usize>(), 8);
    assert_eq!(scoped.iter().map(|l| l.cards.len()).sum::<usize>(), 7);
    let executing = scoped.iter().find(|l| l.key == "implementation").unwrap();
    assert_eq!(executing.cards.len(), 7);
    assert!(executing.cards[0].waiting);
    assert_eq!(executing.key, "implementation");
    assert_eq!(executing.title, "Implementer");
    let other = lanes(&s, &state, Some(second));
    assert_eq!(other.iter().map(|l| l.cards.len()).sum::<usize>(), 1);
}

use crate::tests::shell_frame as frame;

#[test]
fn overview_phase_change_moves_the_card_and_reflows_both_lanes_together() {
    use factory_protocol::desktop_reads::{ViewQuery, SCROLL_CAPABILITY};
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    let project = app.settings.project;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(SCROLL_CAPABILITY.into());
    snapshot.commands.clear();
    snapshot.questions.clear();
    let moving = &mut snapshot.tickets[0];
    moving.status = TicketState::Backlog;
    moving.execution_command = None;
    let moving_id = moving.id;
    let mut source = moving.clone();
    source.id = TicketId::new();
    source.priority -= 1;
    let source_id = source.id;
    let mut destination = source.clone();
    destination.id = TicketId::new();
    destination.status = TicketState::Validating;
    let destination_id = destination.id;
    snapshot.tickets.extend([source, destination]);
    app.desktop_window = Some((
        ViewQuery {
            view: "overview".into(),
            project,
            navigation_project: project,
            overview_project: project,
            ..Default::default()
        },
        None,
        None,
        vec![],
        None,
    ));

    let size = egui::vec2(1800.0, 1000.0);
    let ctx = app.backend.context().clone();
    let card_rect = |id| -> Rect {
        ctx.data(|d| d.get_temp(egui::Id::new(("test-flow-task", id))))
            .unwrap()
    };
    frame(&mut app, size, vec![]);
    let before = [moving_id, source_id, destination_id].map(card_rect);

    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::Validating;
    app.factory_flow.last_wall = Some(u64::MAX);
    frame(&mut app, size, vec![]);
    assert_eq!(
        [moving_id, source_id, destination_id]
            .map(card_rect)
            .map(|r| r.min),
        before.map(|r| r.min)
    );

    app.factory_flow.clock += design::FLOW_TRANSITION_MS as u64 / 2;
    app.factory_flow.last_wall = Some(u64::MAX);
    frame(&mut app, size, vec![]);
    let halfway = [moving_id, source_id, destination_id].map(card_rect);

    app.factory_flow.clock += design::FLOW_TRANSITION_MS as u64 / 2;
    app.factory_flow.last_wall = Some(u64::MAX);
    frame(&mut app, size, vec![]);
    let after = [moving_id, source_id, destination_id].map(card_rect);
    assert_eq!(after[0].left(), before[2].left());
    assert!(after[1].top() < before[1].top());
    assert!(after[2].top() > before[2].top());
    for i in 0..3 {
        assert!(
            halfway[i]
                .min
                .distance(before[i].min.lerp(after[i].min, 0.5))
                < 0.1
        );
    }
}
