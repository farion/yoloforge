#[test]
fn sidebar_shows_only_intent_drafts_and_working_agents() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project = s.projects[0].id;
    let worker = s.commands[0].clone();
    let mut add_run = |role: &str, state, phase| {
        let mut command = worker.clone();
        command.id = CommandId::new();
        command.state = state;
        command.agent_progress.as_mut().unwrap().phase = phase;
        let spec = command.agent_spec.as_mut().unwrap();
        spec.read_only = !role.is_empty();
        spec.role = role.into();
        let id = command.id;
        s.commands.push(command);
        id
    };
    let running = add_run("", CommandState::Accepted, AgentPhase::Running);
    add_run("", CommandState::Failed, AgentPhase::Failed);
    let answered = add_run("", CommandState::Succeeded, AgentPhase::Succeeded);
    for role in ["orchestrator", "supervisor", "memorizer"] {
        add_run(role, CommandState::Accepted, AgentPhase::Running);
        add_run(role, CommandState::Pending, AgentPhase::Starting);
        add_run(role, CommandState::Failed, AgentPhase::Failed); // archived
    }
    let mut preparation = worker.clone();
    preparation.id = CommandId::new();
    preparation.kind = CommandKind::PrepareWorkspace;
    preparation.state = CommandState::Failed;
    preparation.agent_progress = None;
    preparation.agent_spec = None;
    s.command_failed_unix_ms
        .insert(preparation.id, crate::overview::now_ms());
    s.streams[0].goal = "Orchestrator".into();
    s.commands.push(preparation);

    let mut question = s.questions[0].clone();
    question.id = QuestionId::new();
    question.state = QuestionState::Answered;
    s.questions.push(question.clone()); // partially answered group
    question.id = QuestionId::new();
    question.command_id = answered;
    s.questions.push(question.clone()); // archived group
    question.id = QuestionId::new();
    question.command_id = s
        .commands
        .iter()
        .find(|c| {
            c.agent_spec
                .as_ref()
                .is_some_and(|spec| spec.role == "supervisor")
                && c.state == CommandState::Pending
        })
        .unwrap()
        .id;
    question.state = QuestionState::AnswerQueued; // open, even though no action is needed
    s.questions.push(question);

    s.tickets[0].execution_command = Some(running);
    let mut waiting = s.tickets[0].clone();
    waiting.id = TicketId::new();
    waiting.status = TicketState::Backlog;
    waiting.execution_command = None;
    waiting.routing_note = "Wartet auf erfolgreichen Abschluss der ausgewaehlten Session".into();
    s.tickets.push(waiting.clone());
    s.tickets.push(Ticket {
        id: TicketId::new(),
        status: TicketState::HandoffBlocked,
        ..waiting.clone()
    });
    s.tickets.push(Ticket {
        id: TicketId::new(),
        status: TicketState::Validating,
        ..waiting.clone()
    });
    for (draft, status, project_id) in [
        (true, TicketState::Draft, project),
        (false, TicketState::Cancelled, project),
        (false, TicketState::Validating, ProjectId::new()),
        (true, TicketState::Draft, ProjectId::new()),
    ] {
        s.tickets.push(Ticket {
            id: TicketId::new(),
            draft,
            status,
            project_id,
            ..waiting.clone()
        });
    }

    app.task_filter = TaskBucket::Archive.index();
    app.query = "does not match any current item".into();
    app.settings.page = Page::Overview;
    let ctx = app.backend.context().clone();
    let mut output = None;
    for _ in 0..4 {
        output = Some(shell_frame(&mut app, egui::vec2(1360.0, 1200.0), vec![]));
    }
    let output = output.unwrap();
    let mut width = None;
    for (page, expected) in [
        (Page::Tasks, &[(1, egui::Color32::WHITE)][..]),
        (Page::Sessions, &[][..]),
        (Page::ProjectActivity, &[(3, egui::Color32::WHITE)][..]),
    ] {
        let rect: egui::Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new(("test-project-navigation", page))))
            .unwrap();
        assert_eq!(*width.get_or_insert(rect.width()), rect.width());
        let mut badges: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(t) if rect.contains(t.pos) => t
                    .galley
                    .job
                    .text
                    .parse::<usize>()
                    .ok()
                    .map(|n| (t.pos.x, (n, t.galley.job.sections[0].format.color))),
                _ => None,
            })
            .collect();
        badges.sort_by(|(x, _), (other, _)| x.total_cmp(other));
        if page == Page::Tasks {
            let action = |label| {
                ctx.data(|d| {
                    d.get_temp::<egui::Rect>(egui::Id::new(("test-navigation-action", label)))
                })
                .unwrap()
            };
            let plus = action(crate::tr!("+ Intent"));
            assert!(rect.contains_rect(plus));
            assert_eq!(plus.x_range(), action(crate::tr!("+ Chat")).x_range());
            for (label, icon) in [
                (crate::tr!("+ Intent"), egui_phosphor::regular::PLUS),
                (crate::tr!("+ Chat"), egui_phosphor::regular::CHAT_CIRCLE),
            ] {
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                    if text.galley.text() == icon && action(label).contains_rect(text.visual_bounding_rect()))));
            }
            for shape in &output.shapes {
                if let egui::Shape::Text(text) = &shape.shape {
                    if rect.contains(text.pos) && text.galley.text().parse::<usize>().is_ok() {
                        assert!(text.pos.x + text.galley.size().x <= plus.left());
                    }
                }
            }
            let page_before = app.page();
            shell_frame(
                &mut app,
                egui::vec2(1360.0, 1200.0),
                click_events(plus.center()),
            );
            assert!(matches!(app.dialog, Some(Dialog::Task(_))));
            assert_eq!(app.page(), page_before, "the add action must not navigate");
        }
        assert_eq!(
            badges
                .into_iter()
                .map(|(_, badge)| badge)
                .collect::<Vec<_>>(),
            expected,
            "{page:?}"
        );
    }
    let project_rows = [
        Page::Sessions,
        Page::Tasks,
        Page::Overview,
        Page::ProjectActivity,
    ]
    .map(|page| {
        ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", page))))
            .unwrap()
    });
    assert!(project_rows
        .windows(2)
        .all(|rows| rows[0].bottom() < rows[1].top()));
    for page in [
        Page::Orchestrator,
        Page::Reviewer,
        Page::Merger,
        Page::Supervisor,
        Page::Memorizer,
    ] {
        assert!(
            ctx.data_mut(
                |d| d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", page)),)
            )
            .is_none(),
            "{page:?} must not appear in the sidebar"
        );
    }
}

#[test]
fn agents_dashboard_shows_all_roles_and_assigned_intent_counts() {
    let mut app = fixture();
    let ticket = &app.snapshot.as_ref().unwrap().tickets[0];
    let assignment = factory_protocol::project_agents::Assignment {
        id: ticket.id,
        title: "Assigned intent".into(),
        key: "TEST-42".into(),
        working: true,
    };
    let legacy = serde_json::from_value(
        serde_json::json!({"id": TicketId::new(), "title": "Legacy assignment"}),
    )
    .unwrap();
    crate::project_agents::set_test_data(
        &mut app,
        factory_protocol::project_agents::ProjectAgents {
            implementer: vec![assignment, legacy],
            ..Default::default()
        },
    );
    app.set_page(Page::ProjectActivity);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1360., 900.), events);
    let _ = draw(&mut app, vec![]);
    let output = draw(&mut app, vec![]);
    let text = frame_text(&output);
    use egui_phosphor::regular as icons;
    let card = |role: &'static str| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-agent-card", role))))
            .unwrap()
    };
    for (role, icon) in [
        ("Orchestrator", icons::FUNNEL_SIMPLE),
        ("Implementer", icons::PENCIL_SIMPLE),
        ("Reviewer", icons::SHIELD_CHECK),
        ("Integrator", icons::PLUGS_CONNECTED),
        ("Memorizer", icons::TRAY),
        ("Supervisor", icons::PULSE),
        ("Chats", icons::TERMINAL_WINDOW),
    ] {
        assert!(
            text.iter().any(|label| label == role),
            "missing tile: {role}"
        );
        assert!(
            text.iter().any(|label| label == icon),
            "missing icon: {role}"
        );
    }
    assert!(text
        .iter()
        .any(|label| label == "2 aktiv · im Rahmen eines Intents"));
    assert!(text
        .iter()
        .any(|label| label == "0 aktiv · im Rahmen eines Intents"));
    let first = card("orchestrator");
    let second = card("implementer");
    let third = card("reviewer");
    for (rect, color) in [
        (first, design::SEPARATOR_COLOR),
        (second, crate::app::BLUE),
        (third, design::IDLE_AGENT_BORDER),
    ] {
        assert!(
            output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(r) if r.rect == rect && r.stroke.color == color)),
            "missing border {color:?} at {rect:?}"
        );
    }
    assert_eq!(first.top(), second.top());
    assert_eq!(second.top(), third.top());
    assert!((first.width() - second.width()).abs() < 1.0);
    assert!((second.left() - first.right() - design::FLOW_COLUMN_GAP).abs() < 1.0);
    assert!((third.left() - second.right() - design::FLOW_COLUMN_GAP).abs() < 1.0);
    assert!(card("merger").top() > first.bottom().max(second.bottom()).max(third.bottom()));

    let _ = draw(
        &mut app,
        click_events(second.left_center() + egui::vec2(6.0, 0.0)),
    );
    let text = frame_text(&draw(&mut app, vec![]));
    assert!(text.iter().any(|label| label == "TEST-42: Assigned intent"));
    assert!(text.iter().any(|label| label == "Legacy assignment"));
}

#[test]
fn agent_navigation_activity_tracks_each_role_and_ignores_waiting_sessions() {
    use factory_protocol::project_agents::{AgentSession, ProjectAgents};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let roles = ["merger", "orchestrator", "memorizer", "supervisor"];
    for (state, expected) in [
        ("accepted", true),
        ("finalizing", true),
        ("pending", false),
        ("waiting_input", false),
        ("succeeded", false),
        ("failed", false),
    ] {
        for role in roles {
            let root = CommandId::new();
            crate::project_agents::set_test_data(
                &mut app,
                ProjectAgents {
                    sessions: vec![AgentSession {
                        role: role.into(),
                        root,
                        latest: root,
                        state: state.into(),
                        created_unix_ms: 1,
                    }],
                    ..Default::default()
                },
            );
            assert_eq!(
                roles.map(|r| crate::project_agents::navigation_role_working(&app, project, r)),
                roles.map(|r| expected && role == r)
            );
        }
    }
    app.online = false;
    assert_eq!(
        roles.map(|r| crate::project_agents::navigation_role_working(&app, project, r)),
        [false; 4]
    );
}

#[test]
fn agent_navigation_has_no_role_shortcuts_and_keeps_agents_page_accessible() {
    use factory_protocol::directs::{Direct, DirectState};
    use factory_protocol::project_agents::{AgentSession, ProjectAgents};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let root = CommandId::new();
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: CommandId::new(),
        reference: None,
        project_id: project,
        release_agent: true,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: Some(root),
        current_command_id: Some(root),
        preparation_failed: false,
    };
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .directs
        .push(direct.clone());
    crate::project_agents::set_test_data(
        &mut app,
        ProjectAgents {
            sessions: vec![AgentSession {
                role: "engineer".into(),
                root,
                latest: root,
                state: "accepted".into(),
                created_unix_ms: 1,
            }],
            ..Default::default()
        },
    );
    app.set_page(Page::Overview);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1100.0, 750.0), events);
    let _ = draw(&mut app, vec![]);
    let agents: egui::Rect = ctx
        .data(|d| {
            d.get_temp(egui::Id::new((
                "test-project-navigation",
                Page::ProjectActivity,
            )))
        })
        .unwrap();
    let sync: egui::Rect = ctx
        .data(|d| {
            d.get_temp(egui::Id::new((
                "test-project-navigation",
                Page::Synchronization,
            )))
        })
        .unwrap();
    assert!(agents.top() > sync.bottom());
    for name in [
        "Integrator",
        "Orchestrator",
        "Memorizer",
        "Supervisor",
        "Engineer",
    ] {
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-agent-navigation", name))))
            .is_none());
    }
    assert!(app.tabs.is_empty());
    let _ = draw(&mut app, click_events(agents.center()));
    assert_eq!(app.page(), Page::ProjectActivity);
}
