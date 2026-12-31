#[test]
fn versions_and_compatibility_are_visible_without_confusing_them_with_connectivity() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_version = "0.1.5".into();
    snapshot.server_capabilities = vec![TARGET_GIT_CAPABILITY.into()];
    snapshot.runners[0].version = "0.1.5".into();
    snapshot.runners[0].capabilities = vec!["target-git-v1".into()];
    snapshot.runners[0].opencode = OpenCodeStatus::Ready {
        version: "2.4.1".into(),
    };
    snapshot.commands[0].kind = CommandKind::TargetGit;
    snapshot.commands[0].state = CommandState::Pending;
    snapshot.commands[0].agent_spec = None;
    snapshot.commands[0].agent_progress = None;
    snapshot.tickets[0].key = "YOLO-8".into();
    let runner = runner_key(snapshot.runners[0].id);
    let worker = workers(&app, None, false, now_ms());
    let node = &worker.columns[0].1[0];
    assert_eq!(node.status, "Online");
    assert_eq!(node.color, GREEN);
    assert!(node.version.contains("0.1.5") && node.version.contains("2.4.1"));
    let compatibility = node.compatibility.as_ref().unwrap();
    assert_eq!(compatibility.state, CompatibilityState::Blocked);
    assert!(
        compatibility.detail.contains("YOLO-8")
            && compatibility.detail.contains(TARGET_GIT_CAPABILITY)
    );
    let ctx = app.backend.context().clone();
    for size in [Vec2::new(820.0, 560.0), Vec2::new(1360.0, 900.0)] {
        for _ in 0..3 {
            crate::tests::shell_frame(&mut app, size, vec![]);
        }
        for id in ["client:client-test", "server", runner.as_str()] {
            let card: Rect = ctx
                .data_mut(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", id))))
                .unwrap();
            let version: Rect = ctx
                .data_mut(|d| d.get_temp(egui::Id::new(("test-infrastructure-version", id))))
                .unwrap();
            let status: Rect = ctx
                .data_mut(|d| {
                    d.get_temp(egui::Id::new((
                        "test-infrastructure-row",
                        id,
                        "availability",
                    )))
                })
                .unwrap();
            assert!(card.contains_rect(version) && card.contains_rect(status));
            assert!(
                status.bottom() < version.top(),
                "Availability must precede the combined versions"
            );
            assert!(ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("test-infrastructure-compatibility",id)))).is_none(),
                "Compatibility is retained on the edge and in its tooltip, not inserted into the card rows");
        }
        assert!(ctx
            .data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
                "test-infrastructure-compatibility-edge",
                "server",
                &runner
            ))))
            .is_some());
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
    let infra = infrastructure(&app, now_ms());
    assert!(infra.columns[1].1[0].version.contains("0.1.5"));
    assert_eq!(
        infra.columns[1].1[0].compatibility.as_ref().unwrap().state,
        CompatibilityState::Unknown
    );
    let worker = workers(&app, None, false, now_ms());
    assert!(worker.columns[0].1[0].version.contains("0.1.4"));
    assert_eq!(
        worker.columns[0].1[0].compatibility.as_ref().unwrap().state,
        CompatibilityState::Unknown
    );
}

#[test]
fn opencode_status_distinguishes_missing_configuration_from_unavailable_service() {
    let mut app = live_fixture();
    app.instances.clear();
    for (status, expected) in [
        (
            OpenCodeStatus::NotConfigured,
            "OpenCode: nicht eingerichtet",
        ),
        (OpenCodeStatus::Unavailable, "OpenCode: nicht erreichbar"),
        (
            OpenCodeStatus::Unsupported {
                version: "old".into(),
            },
            "OpenCode: Version nicht unterstützt",
        ),
        (
            OpenCodeStatus::Ready {
                version: "test".into(),
            },
            "OpenCode: bereit",
        ),
    ] {
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].opencode = status;
        assert_eq!(
            workers(&app, None, false, now_ms()).columns[0].1[0]
                .service
                .as_deref(),
            Some(expected)
        );
    }
    app.online = false;
    assert_eq!(
        workers(&app, None, false, now_ms()).columns[0].1[0]
            .service
            .as_deref(),
        Some("OpenCode: Stand veraltet")
    );
}

#[test]
fn owned_runner_has_circular_corner_remove_action_that_only_opens_confirmation() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    let ctx = app.backend.context().clone();
    let render =
        |app: &mut App, events| crate::tests::shell_frame(app, Vec2::new(1360.0, 900.0), events);
    let _ = render(&mut app, vec![]);
    let _ = render(&mut app, vec![]);
    let remove_id = egui::Id::new(("test-local-runner-remove", id));
    assert!(
        ctx.data_mut(|d| d.get_temp::<Rect>(remove_id)).is_none(),
        "Foreign runners have no remove action"
    );
    app.local_runners
        .push(crate::local_runners::fixture(id, &app.server));
    let cached = app.snapshot.clone().unwrap();
    let _ = render(&mut app, vec![]);
    let card: Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", runner_key(id)))))
        .unwrap();
    let remove: Rect = ctx.data_mut(|d| d.get_temp(remove_id)).unwrap();
    assert_eq!(remove.center(), card.right_top());
    assert_eq!(remove.width(), remove.height());
    assert!(remove.right() > card.right() && remove.top() < card.top());
    let pos = remove.center();
    let _ = render(
        &mut app,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert!(
        matches!(app.dialog, Some(crate::dialogs::Dialog::RemoveLocalRunner { id: selected, .. }) if selected == id)
    );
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
    let render =
        |app: &mut App, events| crate::tests::shell_frame(app, Vec2::new(1360.0, 900.0), events);
    let _ = render(&mut app, vec![]);
    let key = egui::Id::new(("test-local-runner-restart", id));
    assert!(ctx.data_mut(|d| d.get_temp::<Rect>(key)).is_none());
    app.local_runners
        .push(crate::local_runners::fixture(id, &app.server));
    let _ = render(&mut app, vec![]);
    let restart: Rect = ctx.data_mut(|d| d.get_temp(key)).unwrap();
    let remove: Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("test-local-runner-remove", id))))
        .unwrap();
    assert!(
        !restart.intersects(remove),
        "Restart and removal must have separate hit targets"
    );
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .clear();
    let _ = render(&mut app, crate::tests::click_events(restart.center()));
    assert!(
        matches!(app.dialog, Some(crate::dialogs::Dialog::RestartLocalRunner { id: selected, .. }) if selected == id)
    );
    assert!(!app.local_runners_busy);
    assert!(app.settings.pending.is_empty());
    app.dialog = None;
    let card: Rect = ctx
        .data(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", runner_key(id)))))
        .unwrap();
    let _ = render(&mut app, crate::tests::click_events(card.center()));
    assert!(
        matches!(app.dialog, Some(crate::dialogs::Dialog::RunnerDetails(_))),
        "The card itself still opens Runner details"
    );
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
        let frame = ctx.run(
            egui::RawInput {
                time: Some(time),
                ..crate::tests::frame_input(Vec2::new(1360.0, 900.0), vec![])
            },
            |ctx| app.draw_shell(ctx),
        );
        let card: Rect = ctx
            .data(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", runner_key(id)))))
            .unwrap();
        let mut labels = Vec::new();
        let mut spinner = None;
        for shape in frame.shapes {
            match &shape.shape {
                egui::Shape::Text(text) => labels.push(text.galley.job.text.clone()),
                egui::Shape::Path(path)
                    if card.contains_rect(shape.shape.visual_bounding_rect()) =>
                {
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
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection =
        ConnectionState::Unreachable;
    app.restore_local_runners_at = Some(std::time::Instant::now());
    assert_eq!(runner_loading(&app, now_ms()).len(), 2);
    app.restore_local_runners_at = None;
    app.local_runners_busy = true;
    app.restoring_local_runners = true;
    assert!(!start_action_loading(&app));
    let (card, labels, spinner) = draw(&mut app);
    assert_same_card(card);
    assert!(labels
        .iter()
        .any(|label| label == "Runner wird gestartet …"));
    assert!(!labels.iter().any(|label| label == "Neustart läuft …"));
    assert!(labels.iter().any(|label| label == &other.name));
    assert_ne!(
        draw(&mut app).2.unwrap(),
        spinner.unwrap(),
        "Startup spinner should animate in the card"
    );
    app.snapshot = snapshot;
    assert!(
        runner_loading(&app, now_ms())
            .iter()
            .all(|(key, _)| key != &runner_key(id)),
        "A healthy runner must stop showing startup progress"
    );
    app.backend
        .emit_for_test(crate::backend::Event::LocalRunners(
            crate::local_runners::Report {
                runners: None,
                outcome: crate::local_runners::Outcome::Failed {
                    diagnostic: "start failed".into(),
                    message: None,
                },
            },
        ));
    app.receive();
    assert!(!app.restoring_local_runners);
    assert!(runner_loading(&app, now_ms()).is_empty());
    assert!(draw(&mut app).2.is_none());

    let expected = InstanceId::new();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].instance_id = Some(InstanceId::new());
    for result in [Ok(None), Err("restart timed out".into())] {
        app.local_runners_busy = true;
        app.restarting_runner = Some(id);
        assert!(!start_action_loading(&app));
        let (card, labels, spinner) = draw(&mut app);
        assert_same_card(card);
        assert!(labels.iter().any(|label| label == "Neustart läuft …"));
        assert!(labels.iter().any(|label| label == &other.name));
        assert!(labels.iter().any(|label| label == "Test-Runner"));
        assert_ne!(
            draw(&mut app).2.unwrap(),
            spinner.unwrap(),
            "The spinner should animate"
        );

        // An unsuccessful attempt can still have a durable restart intent.
        target.restarting = result.is_err().then(RequestId::new);
        target.startup = result
            .is_ok()
            .then(|| crate::local_runners::Startup::Waiting {
                instance: Some(expected),
                since: std::time::Instant::now(),
                previous_seen: None,
                error: None,
            });
        app.backend
            .emit_for_test(crate::backend::Event::LocalRunners(
                crate::local_runners::Report {
                    runners: Some(vec![target.clone(), other.clone()]),
                    outcome: match result {
                        Ok(message) => crate::local_runners::Outcome::Finished(message),
                        Err(diagnostic) => crate::local_runners::Outcome::Failed {
                            diagnostic,
                            message: None,
                        },
                    },
                },
            ));
        app.receive();
        let (card, labels, spinner) = draw(&mut app);
        assert!(labels.iter().any(|label| label == "Test-Runner"));
        assert!(!labels.iter().any(|label| label == "Neustart läuft …"));
        if target.restarting.is_some() {
            assert!(spinner.is_none());
            assert!(
                labels.iter().any(|s| s.contains("restart timed out")),
                "{labels:?}"
            );
            assert!(labels.iter().any(|s| s == "Start fehlgeschlagen"));
        } else {
            assert_same_card(card);
            assert!(
                spinner.is_some(),
                "An old Online row must not confirm the new process"
            );
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.runners[0].connection = ConnectionState::Unreachable;
            snapshot.runners[0].starting = true;
            crate::local_runners::reconcile(&mut app.local_runners, &app.server, &snapshot.runners);
            assert_ne!(draw(&mut app).2.unwrap(), spinner.unwrap());
            let Some(crate::local_runners::Startup::Waiting { since, .. }) = target.startup else {
                panic!()
            };
            app.backend
                .emit_for_test(crate::backend::Event::RunnerStartupError(
                    id,
                    since,
                    "Factory-Anmeldung: HTTP 403".into(),
                ));
            app.receive();
            let (_, labels, spinner) = draw(&mut app);
            assert!(spinner.is_none());
            assert!(
                labels.iter().any(|label| label.contains("HTTP 403")),
                "{labels:?}"
            );
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.runners[0].instance_id = Some(expected);
            snapshot.runners[0].starting = false;
            snapshot.runners[0].connection = ConnectionState::Online;
            crate::local_runners::reconcile(&mut app.local_runners, &app.server, &snapshot.runners);
            let (_, labels, spinner) = draw(&mut app);
            assert!(spinner.is_none());
            assert!(!labels.iter().any(|label| label.contains("HTTP 403")));
            app.backend
                .emit_for_test(crate::backend::Event::RunnerStartupError(
                    id,
                    since,
                    "Fehler des alten Startversuchs".into(),
                ));
            app.receive();
            assert!(!draw(&mut app)
                .1
                .iter()
                .any(|label| label.contains("alten Startversuchs")));
            Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection =
                ConnectionState::Unreachable;
            assert!(
                draw(&mut app).2.is_none(),
                "Ordinary offline is not a new startup"
            );
        }
    }
}

#[test]
fn restart_confirmation_is_independent_of_work_server_connection_role_and_capabilities() {
    let mut app = live_fixture();
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    app.access = Some(factory_protocol::AccessView {
        role: DeviceRole::Admin,
        device_id: None,
        runner_id: None,
    });
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands[0].state = CommandState::Pending;
    snapshot.commands[0].agent_progress = None;
    snapshot.streams[0].status = StreamState::Queued;
    let mut dialog = crate::dialogs::Dialog::RestartLocalRunner {
        id,
        name: "Local".into(),
    };
    let ctx = app.backend.context().clone();
    for (online, admin, runner_connection, running, enabled) in [
        (true, true, ConnectionState::Online, false, true),
        (true, true, ConnectionState::Online, true, true),
        (true, true, ConnectionState::Unreachable, true, true),
        (false, true, ConnectionState::Unreachable, true, true),
        (true, false, ConnectionState::Unreachable, true, true),
    ] {
        app.online = online;
        app.access.as_mut().unwrap().role = if admin {
            DeviceRole::Admin
        } else {
            DeviceRole::Operator
        };
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.runners[0].connection = runner_connection;
        snapshot.commands[0].state = if running {
            CommandState::Accepted
        } else {
            CommandState::Pending
        };
        for _ in 0..3 {
            let _ = ctx.run(
                crate::tests::frame_input(Vec2::new(820.0, 560.0), vec![]),
                |ctx| {
                    assert!(!dialog.show(ctx, &mut app));
                },
            );
        }
        assert_eq!(
            ctx.data_mut(
                |d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))
            ),
            Some(enabled)
        );
    }
    app.access.as_mut().unwrap().role = DeviceRole::Admin;
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .runners
        .clear();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        assert!(!dialog.show(ctx, &mut app));
    });
    assert_eq!(
        ctx.data(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))),
        Some(true)
    );
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .clear();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        assert!(!dialog.show(ctx, &mut app));
    });
    assert_eq!(
        ctx.data(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))),
        Some(true)
    );
    for state in [
        StreamState::WaitingInput,
        StreamState::Paused,
        StreamState::Pausing,
        StreamState::Blocked,
    ] {
        Arc::make_mut(app.snapshot.as_mut().unwrap()).streams[0].status = state;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            assert!(!dialog.show(ctx, &mut app));
        });
        assert_eq!(
            ctx.data(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))),
            Some(true)
        );
    }
    assert!(app.settings.pending.is_empty());
    assert!(!app.local_runners_busy);
}

#[test]
fn restart_confirmation_stays_compact_and_keeps_footer_visible_with_long_content() {
    let mut app = live_fixture();
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    app.access = Some(factory_protocol::AccessView {
        role: DeviceRole::Admin,
        device_id: None,
        runner_id: None,
    });
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands[0].state = CommandState::Pending;
    snapshot.streams[0].status = StreamState::Queued;
    let ctx = app.backend.context().clone();
    let modal = egui::Id::new(("factory-runner-restart", id));
    let render = |dialog: &mut crate::dialogs::Dialog, app: &mut App, size| {
        for _ in 0..4 {
            let _ = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                assert!(!dialog.show(ctx, app));
            });
        }
        let rect = ctx.memory(|m| m.area_rect(modal)).unwrap();
        let button: Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new("test-runner-restart-confirm")))
            .unwrap();
        assert!(rect.contains_rect(button));
        assert!(
            rect.bottom() - button.bottom() < 40.0,
            "Footer should sit above the dialog padding: {rect:?} {button:?}"
        );
        rect
    };
    let mut dialog = crate::dialogs::Dialog::RestartLocalRunner {
        id,
        name: "Lokaler Runner 5".into(),
    };
    let compact = render(&mut dialog, &mut app, Vec2::new(1100.0, 1200.0));
    assert!(
        compact.width() <= 540.0 && compact.height() < 320.0,
        "{compact:?}"
    );
    let mut long = crate::dialogs::Dialog::RestartLocalRunner {
        id,
        name: "Langer Runner-Name ".repeat(100),
    };
    let screen = Vec2::new(520.0, 400.0);
    let constrained = render(&mut long, &mut app, screen);
    assert!(constrained.height() > compact.height());
    assert!(
        constrained.top() >= 16.0 && constrained.bottom() <= screen.y - 16.0,
        "{constrained:?}"
    );
    let (viewport, content): (Rect, Vec2) = ctx
        .data_mut(|d| d.get_temp(egui::Id::new("test-runner-restart-body")))
        .unwrap();
    assert!(
        content.y > viewport.height(),
        "Only the long body should scroll"
    );
    let compact_again = render(&mut dialog, &mut app, Vec2::new(1100.0, 1200.0));
    assert!((compact_again.height() - compact.height()).abs() < 1.0);
}
