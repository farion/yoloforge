#[test]
fn versions_and_compatibility_are_visible_without_confusing_them_with_connectivity() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_version = "0.1.5".into();
    snapshot.server_capabilities = vec![TARGET_GIT_CAPABILITY.into()];
    snapshot.runners[0].version = "0.1.5".into();
    snapshot.runners[0].capabilities = vec!["target-git-v1".into()];
    snapshot.runners[0].opencode = OpenCodeStatus::Ready { version:"2.4.1".into() };
    snapshot.commands[0].kind = CommandKind::TargetGit;
    snapshot.commands[0].state = CommandState::Pending;
    snapshot.commands[0].agent_spec = None;
    snapshot.commands[0].agent_progress = None;
    snapshot.tickets[0].key = "YOLO-8".into();
    let runner = runner_key(snapshot.runners[0].id);
    let worker = workers(&app,None,false,now_ms());
    let node = &worker.columns[0].1[0];
    assert_eq!(node.status,"Online");
    assert_eq!(node.color,GREEN);
    assert!(node.version.contains("0.1.5") && node.version.contains("2.4.1"));
    let compatibility = node.compatibility.as_ref().unwrap();
    assert_eq!(compatibility.state,CompatibilityState::Blocked);
    assert!(compatibility.detail.contains("YOLO-8") && compatibility.detail.contains(TARGET_GIT_CAPABILITY));
    let ctx = app.backend.context().clone();
    for size in [Vec2::new(820.0,560.0),Vec2::new(1360.0,900.0)] {
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput {
                screen_rect:Some(Rect::from_min_size(Pos2::ZERO,size)),..Default::default()
            },|ctx|app.draw_shell(ctx));
        }
        for id in ["client:client-test","server",runner.as_str()] {
            let card:Rect = ctx.data_mut(|d|d.get_temp(egui::Id::new(("test-overview-node","all",id)))).unwrap();
            let version:Rect = ctx.data_mut(|d|d.get_temp(egui::Id::new(("test-infrastructure-version",id)))).unwrap();
            let status:Rect = ctx.data_mut(|d|d.get_temp(egui::Id::new(("test-infrastructure-row",id,"availability")))).unwrap();
            assert!(card.contains_rect(version) && card.contains_rect(status));
            assert!(status.bottom()<version.top(),"Availability must precede the combined versions");
            assert!(ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("test-infrastructure-compatibility",id)))).is_none(),
                "Compatibility is retained on the edge and in its tooltip, not inserted into the card rows");
        }
        assert!(ctx.data_mut(|d|d.get_temp::<Rect>(egui::Id::new((
            "test-infrastructure-compatibility-edge","server",&runner)))).is_some());
    }
    assert!(app.settings.pending.is_empty());
    assert!(!app.local_runners_busy);
}

#[test]
fn cached_versions_remain_visible_but_compatibility_turns_unknown_offline() {
    let mut app = live_fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_version = "0.1.5".into();
    snapshot.runners[0].version = "0.1.4".into();
    app.online = false;
    let infra = infrastructure(&app,now_ms());
    assert!(infra.columns[1].1[0].version.contains("0.1.5"));
    assert_eq!(infra.columns[1].1[0].compatibility.as_ref().unwrap().state,CompatibilityState::Unknown);
    let worker = workers(&app,None,false,now_ms());
    assert!(worker.columns[0].1[0].version.contains("0.1.4"));
    assert_eq!(worker.columns[0].1[0].compatibility.as_ref().unwrap().state,CompatibilityState::Unknown);
}

#[test]
fn opencode_status_distinguishes_missing_configuration_from_unavailable_service() {
    let mut app = live_fixture();
    app.instances.clear();
    for (status, expected) in [
        (OpenCodeStatus::NotConfigured, "OpenCode: nicht eingerichtet"),
        (OpenCodeStatus::Unavailable, "OpenCode: nicht erreichbar"),
        (OpenCodeStatus::Unsupported { version: "old".into() }, "OpenCode: Version nicht unterstützt"),
        (OpenCodeStatus::Ready { version: "test".into() }, "OpenCode: bereit"),
    ] {
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].opencode = status;
        assert_eq!(workers(&app, None, false, now_ms()).columns[0].1[0].service.as_deref(), Some(expected));
    }
    app.online = false;
    assert_eq!(workers(&app, None, false, now_ms()).columns[0].1[0].service.as_deref(), Some("OpenCode: Stand veraltet"));
}

#[test]
fn owned_runner_has_circular_corner_remove_action_that_only_opens_confirmation() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = render(&mut app, vec![]);
    let _ = render(&mut app, vec![]);
    let remove_id = egui::Id::new(("test-local-runner-remove", id));
    assert!(ctx.data_mut(|d| d.get_temp::<Rect>(remove_id)).is_none(), "Foreign runners have no remove action");
    app.local_runners.push(crate::local_runners::fixture(id, &app.server));
    let cached = app.snapshot.clone().unwrap();
    let _ = render(&mut app, vec![]);
    let card: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", runner_key(id))))).unwrap();
    let remove: Rect = ctx.data_mut(|d| d.get_temp(remove_id)).unwrap();
    assert_eq!(remove.center(), card.right_top());
    assert_eq!(remove.width(), remove.height());
    assert!(remove.right() > card.right() && remove.top() < card.top());
    let pos = remove.center();
    let _ = render(&mut app, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::RemoveLocalRunner { id: selected, .. }) if selected == id));
    assert!(!app.local_runners_busy);
    assert!(Arc::ptr_eq(&cached, app.snapshot.as_ref().unwrap()));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn owned_runner_restart_icon_opens_a_distinct_confirmation_without_process_actions() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = render(&mut app, vec![]);
    let key = egui::Id::new(("test-local-runner-restart", id));
    assert!(ctx.data_mut(|d| d.get_temp::<Rect>(key)).is_none());
    app.local_runners.push(crate::local_runners::fixture(id, &app.server));
    let _ = render(&mut app, vec![]);
    let restart: Rect = ctx.data_mut(|d| d.get_temp(key)).unwrap();
    let remove: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-local-runner-remove", id)))).unwrap();
    assert!(!restart.intersects(remove), "Restart and removal must have separate hit targets");
    Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.clear();
    let _ = render(&mut app, crate::tests::click_events(restart.center()));
    assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::RestartLocalRunner { id: selected, .. }) if selected == id));
    assert!(!app.local_runners_busy);
    assert!(app.settings.pending.is_empty());
    app.dialog = None;
    let card: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", runner_key(id))))).unwrap();
    let _ = render(&mut app, crate::tests::click_events(card.center()));
    assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::RunnerDetails(_))), "The card itself still opens Runner details");
}

#[test]
fn restart_replaces_only_the_target_card_until_local_and_factory_confirmation() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    let mut target = crate::local_runners::fixture(id, &app.server);
    let mut other = crate::local_runners::fixture(RunnerId::new(), &app.server);
    other.name = "Anderer Runner".into();
    app.local_runners = vec![target.clone(), other.clone()];

    let ctx = app.backend.context().clone();
    let mut time = 0.5;
    let mut draw = |app: &mut App| {
        time += 0.03;
        let frame = ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
            time: Some(time),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let card: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", runner_key(id))))).unwrap();
        let mut labels = Vec::new();
        let mut spinner = None;
        for shape in frame.shapes {
            match &shape.shape {
                egui::Shape::Text(text) => labels.push(text.galley.job.text.clone()),
                egui::Shape::Path(path) if card.contains_rect(shape.shape.visual_bounding_rect()) => {
                    spinner = Some(path.points.clone());
                }
                _ => {}
            }
        }
        (card, labels, spinner)
    };

    let _ = draw(&mut app);
    let (idle_card, labels, spinner) = draw(&mut app);
    assert!(labels.iter().any(|label| label == "Test-Runner"));
    assert!(spinner.is_none());
    let assert_same_card = |card: Rect| {
        assert!((card.center() - idle_card.center()).length() < 1.0);
        // The scroll area's animated gutter can change the available width
        // between frames even though the restart uses the same card layout.
        assert!((card.width() - idle_card.width()).abs() < 1.0);
        assert_eq!(card.height(), idle_card.height());
    };

    let snapshot = app.snapshot.clone();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = ConnectionState::Unreachable;
    app.restore_local_runners_at = Some(std::time::Instant::now());
    assert_eq!(runner_loading(&app, now_ms()).len(), 2);
    app.restore_local_runners_at = None;
    app.local_runners_busy = true;
    app.restoring_local_runners = true;
    assert!(!start_action_loading(&app));
    let (card, labels, spinner) = draw(&mut app);
    assert_same_card(card);
    assert!(labels.iter().any(|label| label == "Runner wird gestartet …"));
    assert!(!labels.iter().any(|label| label == "Neustart läuft …"));
    assert!(labels.iter().any(|label| label == &other.name));
    assert_ne!(draw(&mut app).2.unwrap(), spinner.unwrap(), "Startup spinner should animate in the card");
    app.snapshot = snapshot;
    assert!(runner_loading(&app, now_ms()).iter().all(|(key, _)| key != &runner_key(id)),
        "A healthy runner must stop showing startup progress");
    app.backend.emit_for_test(crate::backend::Event::LocalRunners(crate::local_runners::Report {
        runners: None,
        outcome: crate::local_runners::Outcome::Failed { diagnostic: "start failed".into(), message: None },
    }));
    app.receive();
    assert!(!app.restoring_local_runners);
    assert!(runner_loading(&app, now_ms()).is_empty());
    assert!(draw(&mut app).2.is_none());

    let expected=InstanceId::new();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].instance_id=Some(InstanceId::new());
    for result in [Ok(None), Err("restart timed out".into())] {
        app.local_runners_busy = true;
        app.restarting_runner = Some(id);
        assert!(!start_action_loading(&app));
        let (card, labels, spinner) = draw(&mut app);
        assert_same_card(card);
        assert!(labels.iter().any(|label| label == "Neustart läuft …"));
        assert!(labels.iter().any(|label| label == &other.name));
        assert!(labels.iter().any(|label| label == "Test-Runner"));
        assert_ne!(draw(&mut app).2.unwrap(), spinner.unwrap(), "The spinner should animate");

        // An unsuccessful attempt can still have a durable restart intent.
        target.restarting = result.is_err().then(RequestId::new);
        target.startup=result.is_ok().then(||crate::local_runners::Startup::Waiting {
            instance:Some(expected),since:std::time::Instant::now(),previous_seen:None,error:None,
        });
        app.backend.emit_for_test(crate::backend::Event::LocalRunners(crate::local_runners::Report {
            runners: Some(vec![target.clone(), other.clone()]),
            outcome: match result {
                Ok(message) => crate::local_runners::Outcome::Finished(message),
                Err(diagnostic) => crate::local_runners::Outcome::Failed { diagnostic, message: None },
            },
        }));
        app.receive();
        let (card, labels, spinner) = draw(&mut app);
        assert!(labels.iter().any(|label| label == "Test-Runner"));
        assert!(!labels.iter().any(|label| label == "Neustart läuft …"));
        if target.restarting.is_some() {
            assert!(spinner.is_none());
            assert!(labels.iter().any(|s|s.contains("restart timed out")),"{labels:?}");
            assert!(labels.iter().any(|s|s=="Start fehlgeschlagen"));
        } else {
            assert_same_card(card);
            assert!(spinner.is_some(),"An old Online row must not confirm the new process");
            let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.runners[0].connection=ConnectionState::Unreachable;
            snapshot.runners[0].starting=true;
            crate::local_runners::reconcile(&mut app.local_runners,&app.server,&snapshot.runners);
            assert_ne!(draw(&mut app).2.unwrap(),spinner.unwrap());
            let Some(crate::local_runners::Startup::Waiting {since,..})=target.startup else {panic!()};
            app.backend.emit_for_test(crate::backend::Event::RunnerStartupError(
                id,since,"Factory-Anmeldung: HTTP 403".into()));
            app.receive();
            let (_,labels,spinner)=draw(&mut app);
            assert!(spinner.is_none());
            assert!(labels.iter().any(|label|label.contains("HTTP 403")),"{labels:?}");
            let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.runners[0].instance_id=Some(expected);
            snapshot.runners[0].starting=false;
            snapshot.runners[0].connection=ConnectionState::Online;
            crate::local_runners::reconcile(&mut app.local_runners,&app.server,&snapshot.runners);
            let (_,labels,spinner)=draw(&mut app);
            assert!(spinner.is_none());
            assert!(!labels.iter().any(|label|label.contains("HTTP 403")));
            app.backend.emit_for_test(crate::backend::Event::RunnerStartupError(
                id,since,"Fehler des alten Startversuchs".into()));
            app.receive();
            assert!(!draw(&mut app).1.iter().any(|label|label.contains("alten Startversuchs")));
            Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection=ConnectionState::Unreachable;
            assert!(draw(&mut app).2.is_none(),"Ordinary offline is not a new startup");
        }
    }
}

#[test]
fn restart_confirmation_is_independent_of_work_server_connection_role_and_capabilities() {
    let mut app = live_fixture();
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands[0].state = CommandState::Pending;
    snapshot.commands[0].agent_progress = None;
    snapshot.streams[0].status = StreamState::Queued;
    let mut dialog = crate::dialogs::Dialog::RestartLocalRunner { id, name: "Local".into() };
    let ctx = app.backend.context().clone();
    for (online, admin, runner_connection, running, enabled) in [
        (true, true, ConnectionState::Online, false, true),
        (true, true, ConnectionState::Online, true, true),
        (true, true, ConnectionState::Unreachable, true, true),
        (false, true, ConnectionState::Unreachable, true, true),
        (true, false, ConnectionState::Unreachable, true, true),
    ] {
        app.online = online;
        app.access.as_mut().unwrap().role = if admin { DeviceRole::Admin } else { DeviceRole::Operator };
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.runners[0].connection = runner_connection;
        snapshot.commands[0].state =
            if running { CommandState::Accepted } else { CommandState::Pending };
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(820.0, 560.0))),
                ..Default::default()
            }, |ctx| { assert!(!dialog.show(ctx, &mut app)); });
        }
        assert_eq!(ctx.data_mut(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))), Some(enabled));
    }
    app.access.as_mut().unwrap().role = DeviceRole::Admin;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners.clear();
    let _ = ctx.run(egui::RawInput::default(), |ctx| { assert!(!dialog.show(ctx, &mut app)); });
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))), Some(true));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.clear();
    let _ = ctx.run(egui::RawInput::default(), |ctx| { assert!(!dialog.show(ctx, &mut app)); });
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))), Some(true));
    for state in [StreamState::WaitingInput, StreamState::Paused, StreamState::Pausing, StreamState::Blocked] {
        Arc::make_mut(app.snapshot.as_mut().unwrap()).streams[0].status = state;
        let _ = ctx.run(egui::RawInput::default(), |ctx| { assert!(!dialog.show(ctx, &mut app)); });
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))), Some(true));
    }
    assert!(app.settings.pending.is_empty());
    assert!(!app.local_runners_busy);
}

#[test]
fn restart_confirmation_stays_compact_and_keeps_footer_visible_with_long_content() {
    let mut app = live_fixture();
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands[0].state = CommandState::Pending;
    snapshot.streams[0].status = StreamState::Queued;
    let ctx = app.backend.context().clone();
    let modal = egui::Id::new(("factory-runner-restart", id));
    let render = |dialog: &mut crate::dialogs::Dialog, app: &mut App, size| {
        for _ in 0..4 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| { assert!(!dialog.show(ctx, app)); });
        }
        let rect = ctx.memory(|m| m.area_rect(modal)).unwrap();
        let button: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-runner-restart-confirm"))).unwrap();
        assert!(rect.contains_rect(button));
        assert!(rect.bottom() - button.bottom() < 40.0, "Footer should sit above the dialog padding: {rect:?} {button:?}");
        rect
    };
    let mut dialog = crate::dialogs::Dialog::RestartLocalRunner { id, name: "Lokaler Runner 5".into() };
    let compact = render(&mut dialog, &mut app, Vec2::new(1100.0, 1200.0));
    assert!(compact.width() <= 540.0 && compact.height() < 320.0, "{compact:?}");
    let mut long = crate::dialogs::Dialog::RestartLocalRunner { id, name: "Langer Runner-Name ".repeat(100) };
    let screen = Vec2::new(520.0, 400.0);
    let constrained = render(&mut long, &mut app, screen);
    assert!(constrained.height() > compact.height());
    assert!(constrained.top() >= 16.0 && constrained.bottom() <= screen.y - 16.0, "{constrained:?}");
    let (viewport, content): (Rect, Vec2) = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-runner-restart-body"))).unwrap();
    assert!(content.y > viewport.height(), "Only the long body should scroll");
    let compact_again = render(&mut dialog, &mut app, Vec2::new(1100.0, 1200.0));
    assert!((compact_again.height() - compact.height()).abs() < 1.0);
}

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
    assert_eq!(graph.columns[0].1[0].color, GREEN, "Connectivity stays green; work and compatibility have separate indicators");
    assert!(graph.columns[1].1[0].detail.contains("Projekt 界"));
    assert!(graph.columns[1].1[0].detail.contains("Test-Runner"));
}

#[test]
fn topology_does_not_count_answer_delivery_or_a_previous_turn() {
    let mut app = live_fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    for question in &mut s.questions { question.state = factory_core::QuestionState::AnswerQueued; }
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
        root_command_id: root, previous_command_id: root,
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
        connected_desktops:None,
        runners: s.runners.clone(), projects: None, work: None,
        activity: Some([(s.runners[0].id, factory_protocol::RunnerActivity {
            running: 2, waiting: 0, queued: 0,
        })].into()),
    });
    assert_eq!(infrastructure(&app, now_ms()).columns[1].1[0].activity, crate::tr!("{} aktiv", 2));
    assert_eq!(workers(&app, None, false, now_ms()).columns[0].1[0].activity, crate::tr!("{} aktiv", 2));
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
    assert!(two.columns[1].1[0]
        .activity
        .contains("1 eingereiht"));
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
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = ConnectionState::Unreachable;
    assert_eq!(workers(&app, None, false, later).columns[0].1[0].color, MUTED);
    let infra = infrastructure(&app, later);
    assert_eq!(infra.columns[0].1[0].id, "this-desktop");
    assert_eq!(infra.edges[0].0, "this-desktop");

    app.online = false;
    let graph = workers(&app, None, false, observed);
    assert_eq!(graph.columns[0].1[0].status, "Offline");
    assert_eq!(graph.columns[0].1[0].color, MUTED);
    assert_eq!(graph.columns[1].1[0].color, MUTED);

    app.online = true;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = ConnectionState::Unreachable;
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
    assert_eq!(worker.columns[0].1[0].service.as_deref(), Some("OpenCode: 3 Server bestätigt"));
    let ctx = app.backend.context().clone();
    for _ in 0..4 {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1800.0, 900.0))),
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        );
    }
    for name in ["instance-one", "instance-two", "other-project"] {
        assert!(ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
            "test-overview-node", "all", instance_key(runner, name),
        )))).is_none(), "No separate service tile: {name}");
    }
    assert!(ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
        "test-overview-node", "all", runner_key(runner),
    )))).is_some());
    // A server shared across projects is counted only once.
    app.instances[0].commands.push(command.id);
    let worker = workers(&app, None, false, now_ms());
    assert_eq!(worker.columns[0].1[0].service.as_deref(), Some("OpenCode: 3 Server bestätigt"));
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
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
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
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    events: if frame == 0 {
                        vec![egui::Event::PointerMoved(node.center())]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            ));
        }
        fn has_detail(shape: &egui::epaint::Shape) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => t
                    .galley
                    .job
                    .text
                    .contains(crate::tr!("Probleme: keine")),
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
