#[test]
fn topology_links_exact_runner_and_instance_and_marks_waiting_work() {
    let app = live_fixture();
    let s = app.snapshot.as_ref().unwrap();
    let graph = workers(&app, None, false, now_ms());
    assert_eq!(graph.columns[0].1.len(), 1);
    assert_eq!(graph.columns[1].1.len(), 1);
    assert_eq!(graph.edges[0].0, runner_key(s.runners[0].id));
    assert_eq!(
        graph.edges[0].1,
        instance_key(s.runners[0].id, "instance-one")
    );
    assert_eq!(graph.columns[0].1[0].activity, "1 wartet auf Antwort");
    assert_eq!(
        graph.columns[0].1[0].color, GREEN,
        "Connectivity stays green; work and compatibility have separate indicators"
    );
    assert!(graph.columns[1].1[0].detail.contains("Projekt 界"));
    assert!(graph.columns[1].1[0].detail.contains("Test-Runner"));
}

#[test]
fn topology_does_not_count_answer_delivery_or_a_previous_turn() {
    let mut app = live_fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    for question in &mut s.questions {
        question.state = factory_core::QuestionState::AnswerQueued;
    }
    let count = Activity::from_commands(s, s.commands.iter());
    assert_eq!((count.running, count.waiting), (0, 0));

    // A late question and an accepted state from the old turn do not make
    // it current again. Only the replacement is counted.
    s.questions[0].state = factory_core::QuestionState::Pending;
    let mut newer = s.commands[0].clone();
    let root = newer.id;
    newer.id = CommandId::new();
    newer.created_unix_ms += 1;
    newer.agent_spec.as_mut().unwrap().continuation = Some(factory_core::SessionContinuation {
        root_command_id: root,
        previous_command_id: root,
    });
    newer.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.commands.push(newer);
    let count = Activity::from_commands(s, s.commands.iter());
    assert_eq!((count.running, count.waiting), (1, 0));
}

#[test]
fn topology_uses_global_server_counts_instead_of_counting_the_current_page() {
    let mut app = live_fixture();
    let s = app.snapshot.as_ref().unwrap();
    app.header_presence = Some(crate::connection_info::HeaderPresence {
        connected_desktops: None,
        runners: s.runners.clone(),
        projects: None,
        work: None,
        activity: Some(
            [(
                s.runners[0].id,
                factory_protocol::RunnerActivity {
                    running: 2,
                    waiting: 0,
                    queued: 0,
                },
            )]
            .into(),
        ),
    });
    assert_eq!(
        infrastructure(&app, now_ms()).columns[1].1[0].activity,
        crate::tr!("{} aktiv", 2)
    );
    assert_eq!(
        workers(&app, None, false, now_ms()).columns[0].1[0].activity,
        crate::tr!("{} aktiv", 2)
    );
}

#[test]
fn shared_instances_are_scoped_per_project_without_hiding_unassigned_services() {
    let mut app = live_fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let first = s.projects[0].id;
    let mut other = s.projects[0].clone();
    other.id = ProjectId::new();
    other.name = "Anderes Projekt".into();
    let second = other.id;
    s.projects.push(other);
    let mut stream = s.streams[0].clone();
    stream.id = StreamId::new();
    stream.project_id = second;
    let mut command = s.commands[0].clone();
    command.id = CommandId::new();
    command.stream_id = stream.id;
    command.state = CommandState::Pending;
    command.agent_progress = None;
    let mut ticket = s.tickets[0].clone();
    ticket.id = TicketId::new();
    ticket.project_id = second;
    ticket.execution_command = Some(command.id);
    stream.ticket_ids = vec![ticket.id];
    s.tickets.push(ticket);
    app.instances[0].commands.push(command.id);
    s.streams.push(stream);
    s.commands.push(command);
    app.instances.push(OpenCodeInstance {
        id: "idle-service".into(),
        runner_id: s.runners[0].id,
        commands: vec![],
        observed_unix_ms: now_ms(),
    });
    let one = workers(&app, Some(first), false, now_ms());
    let two = workers(&app, Some(second), false, now_ms());
    assert!(one.columns[1].1[0]
        .activity
        .contains("1 wartet auf Antwort"));
    assert!(two.columns[1].1[0].activity.contains("1 eingereiht"));
    assert_eq!(one.columns[1].1.len(), 1);
    assert_eq!(two.columns[1].1.len(), 1);
    let unassigned = workers(&app, None, true, now_ms());
    assert_eq!(unassigned.columns[1].1.len(), 1);
    assert!(unassigned.columns[1].1[0].id.ends_with("idle-service"));
    assert!(!two.columns[1].1[0].detail.contains("Projekt 界"));
}

#[test]
fn runner_status_follows_factory_while_presence_ages_locally() {
    let mut app = live_fixture();
    let observed = app.instances[0].observed_unix_ms;
    let later = observed + RUNNER_LEASE_MS + 1;
    let graph = workers(&app, None, false, later);
    // Runner liveness is server-authoritative; a cached timestamp must not
    // manufacture an outage when the desktop clock advances.
    assert_eq!(graph.columns[0].1[0].status, "Online");
    assert_eq!(graph.columns[0].1[0].color, GREEN);
    assert_eq!(graph.columns[1].1[0].color, MUTED);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection =
        ConnectionState::Unreachable;
    assert_eq!(
        workers(&app, None, false, later).columns[0].1[0].color,
        MUTED
    );
    let infra = infrastructure(&app, later);
    assert_eq!(infra.columns[0].1[0].id, "this-desktop");
    assert_eq!(infra.edges[0].0, "this-desktop");

    app.online = false;
    let graph = workers(&app, None, false, observed);
    assert_eq!(graph.columns[0].1[0].status, "Offline");
    assert_eq!(graph.columns[0].1[0].color, MUTED);
    assert_eq!(graph.columns[1].1[0].color, MUTED);

    app.online = true;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection =
        ConnectionState::Unreachable;
    let graph = workers(&app, None, false, observed);
    assert_eq!(graph.columns[0].1[0].status, "Offline");
    assert_eq!(graph.columns[0].1[0].color, MUTED);
    assert_eq!(graph.columns[1].1[0].color, MUTED);

    app.instances.clear();
    let graph = workers(&app, None, false, observed);
    assert_eq!(graph.columns[1].1[0].status, "Keine Instanzmeldung");
}

#[test]
fn expired_contacts_leave_no_cards_edges_or_internet_badges() {
    let mut app = live_fixture();
    let now = app.clients[0].observed_unix_ms + 30_000;
    app.clients[0].reported_internet = true;
    let mut recent = app.clients[0].clone();
    recent.id = "recent".into();
    recent.observed_unix_ms += 1;
    app.clients.push(recent);
    let graph = infrastructure(&app, now);
    assert_eq!(graph.columns[0].1.len(), 1);
    assert_eq!(graph.columns[0].1[0].id, "client:recent");
    assert_eq!(graph.edges.len(), 1);
    assert_eq!(graph.edges[0].0, "client:recent");
    assert!(!graph.internet_clients.contains("client:client-test"));
    app.online = false;
    assert_eq!(infrastructure(&app, now).columns[0].1[0].id, "this-desktop");
}

#[test]
fn runner_and_instance_details_end_with_reported_activity_in_both_languages() {
    use crate::i18n::{set_language, Language};

    let mut app = live_fixture();
    let observed = app.instances[0].observed_unix_ms;
    for language in [Language::German, Language::English] {
        set_language(language);
        let s = app.snapshot.as_ref().unwrap();
        let commands = [&s.commands[0]];
        let activity = Activity::from_commands(s, commands.iter().copied());
        let expected_end = format!("\n{}{}", activity.text(), activity_details(s, &commands));
        let graph = workers(&app, None, false, observed);
        assert!(graph.columns[0].1[0].detail.ends_with(&expected_end));
        assert!(graph.columns[1].1[0].detail.ends_with(&expected_end));
    }

    app.instances.clear();
    for (language, status) in [
        (Language::German, "Keine Instanzmeldung"),
        (Language::English, "No instance report"),
    ] {
        set_language(language);
        let graph = workers(&app, None, false, observed);
        let node = &graph.columns[1].1[0];
        let runner = &app.snapshot.as_ref().unwrap().runners[0];
        assert_eq!(node.status, status);
        assert_eq!(node.detail, format!("Runner: {}", runner.name));
    }
}

#[test]
fn multiple_projects_and_servers_share_one_runner_tile() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let mut second = app.instances[0].clone();
    second.id = "instance-two".into();
    app.instances.push(second);
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = s.runners[0].id;
    let mut project = s.projects[0].clone();
    project.id = ProjectId::new();
    project.name = "Zweites Projekt".into();
    s.projects.push(project.clone());
    let mut stream = s.streams[0].clone();
    stream.id = StreamId::new();
    stream.project_id = project.id;
    let mut command = s.commands[0].clone();
    command.id = CommandId::new();
    command.stream_id = stream.id;
    s.streams.push(stream);
    s.commands.push(command.clone());
    app.instances.push(OpenCodeInstance {
        id: "other-project".into(),
        runner_id: runner,
        commands: vec![command.id],
        observed_unix_ms: now_ms(),
    });
    let worker = workers(&app, None, false, now_ms());
    assert_eq!(
        worker.columns[0].1[0].service.as_deref(),
        Some("OpenCode: 3 Server bestätigt")
    );
    let ctx = app.backend.context().clone();
    for _ in 0..4 {
        crate::tests::shell_frame(&mut app, Vec2::new(1800.0, 900.0), vec![]);
    }
    for name in ["instance-one", "instance-two", "other-project"] {
        assert!(
            ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
                "test-overview-node",
                "all",
                instance_key(runner, name),
            ))))
            .is_none(),
            "No separate service tile: {name}"
        );
    }
    assert!(ctx
        .data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
            "test-overview-node",
            "all",
            runner_key(runner),
        ))))
        .is_some());
    // A server shared across projects is counted only once.
    app.instances[0].commands.push(command.id);
    let worker = workers(&app, None, false, now_ms());
    assert_eq!(
        worker.columns[0].1[0].service.as_deref(),
        Some("OpenCode: 3 Server bestätigt")
    );
}

#[test]
fn overview_has_bottom_runner_action_no_legend_and_hover_details() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let ctx = app.backend.context().clone();
    let mut time = 0.0;
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for _ in 0..4 {
            time += 1.0;
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..crate::tests::frame_input(size, vec![])
                },
                |ctx| app.draw_shell(ctx),
            );
        }
        let group = "all";
        let node = ctx
            .data_mut(|d| {
                d.get_temp::<Rect>(egui::Id::new((
                    "test-overview-node",
                    group,
                    "client:client-test",
                )))
            })
            .unwrap();
        assert!(node.width() >= 200.0);
        let mut output = None;
        for frame in 0..6 {
            time += 1.0;
            output = Some(ctx.run(
                egui::RawInput {
                    time: Some(time),

                    events: if frame == 0 {
                        vec![egui::Event::PointerMoved(node.center())]
                    } else {
                        vec![]
                    },
                    ..crate::tests::frame_input(size, vec![])
                },
                |ctx| app.draw_shell(ctx),
            ));
        }
        fn has_detail(shape: &egui::epaint::Shape) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    t.galley.job.text.contains(crate::tr!("Probleme: keine"))
                }
                egui::epaint::Shape::Vec(s) => s.iter().any(has_detail),
                _ => false,
            }
        }
        let output = output.unwrap();
        assert!(
            output.shapes.iter().any(|s| has_detail(&s.shape)),
            "size={size:?} node={node:?}"
        );
        let text = output
            .shapes
            .iter()
            .filter_map(|s| {
                if let egui::epaint::Shape::Text(t) = &s.shape {
                    Some(t.galley.job.text.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let factory = text.iter().position(|t| *t == "FACTORY").unwrap();
        assert_eq!(text[factory + 1], crate::model::Page::Infrastructure.icon());
        assert_eq!(text[factory + 2], "Infrastructure");
        assert!(!text.contains(&"Nach Projekt gruppieren"));
        assert!(!text.iter().any(|t| t.contains("Clients → Server")));
        let action = ctx
            .data_mut(|d| d.get_temp::<Rect>(egui::Id::new("test-local-runner-add")))
            .unwrap();
        assert!(action.top() > node.bottom());
        assert!(action.bottom() > size.y - 150.0, "{size:?} {action:?}");
        assert!(!text.contains(&"Bereit / Kontakt"));
        assert!(!text.contains(&"Unbekannt / veraltet"));
        assert!(app.settings.pending.is_empty());
        assert!(app.in_flight.is_empty());
    }
}
