#[test]
fn runner_header_work_survives_synchronization_without_using_scoped_commands() {
    let mut app = crate::tests::fixture();
    let mut overview = (**app.snapshot.as_ref().unwrap()).clone();
    overview.questions.clear();
    overview.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let mut sync = overview.clone();
    sync.commands.clear();
    sync.tickets.clear();
    let runner = overview.runners[0].id;
    let mut presence = DesktopPresence {
        connected_desktops: None,
        runner_work: Some(
            [(
                runner,
                vec![RunnerWork {
                    kind: "run_agent".into(),
                    role: Some("reviewer".into()),
                    project: "Other project".into(),
                    intent_key: Some("OTHER-42".into()),
                    title: Some("Read me".into()),
                }],
            )]
            .into(),
        ),
        runners: overview.runners.clone(),
        server_resources: None,
        instances: vec![],
        clients: vec![],
        project_sync: None,
        runner_activity: Some(
            [(
                runner,
                RunnerActivity {
                    running: 1,
                    waiting: 0,
                    queued: 0,
                },
            )]
            .into(),
        ),
    };
    app.backend.emit_for_test(Event::Presence(presence.clone()));
    for (page, snapshot) in [
        (crate::model::Page::Overview, overview.clone()),
        (crate::model::Page::Synchronization, sync),
        (crate::model::Page::Overview, overview),
    ] {
        app.set_page(page);
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
        app.receive();
        let details = runners(&app, app.settings.project).next().unwrap();
        assert_eq!(details.icon_color(), GREEN);
        assert_eq!(details.activity.running, 1);
        assert_eq!(
            runner_work_lines(&app, runner),
            ["Reviewer · Other project · OTHER-42 · Read me"]
        );
    }

    // An authoritative empty map clears activity even if the Overview is stale.
    presence.runner_activity.as_mut().unwrap().clear();
    presence.runner_work.as_mut().unwrap().clear();
    app.backend.emit_for_test(Event::Presence(presence));
    app.receive();
    assert_eq!(
        runners(&app, app.settings.project)
            .next()
            .unwrap()
            .activity
            .running,
        0
    );
    assert_eq!(
        runner_work_lines(&app, runner),
        [crate::tr!("Keine laufenden Tätigkeiten.")]
    );
}

#[test]
fn runner_work_uses_presence_without_reconstructing_commands() {
    let mut app = crate::tests::fixture();
    let mut infrastructure = (**app.snapshot.as_ref().unwrap()).clone();
    let runner = infrastructure.runners[0].id;
    infrastructure.questions.clear();
    let command = &mut infrastructure.commands[0];
    command.runner_id = runner;
    command.kind = factory_core::CommandKind::RunAgent;
    command.state = CommandState::Accepted;
    command.intent_key = Some("OTHER-42".into());
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let mut other = command.clone();
    other.runner_id = RunnerId::new();
    let mut waiting = command.clone();
    waiting.agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
    infrastructure.commands = vec![other, waiting, command.clone()];
    app.header_presence = Some(HeaderPresence {
        connected_desktops: None,
        runners: infrastructure.runners.clone(),
        projects: None,
        work: None,
        activity: Some(
            [(
                runner,
                RunnerActivity {
                    running: 1,
                    ..Default::default()
                },
            )]
            .into(),
        ),
    });
    app.snapshot = None; // A Synchronization view need not have command context.
    assert_eq!(
        runner_work_lines(&app, runner),
        [crate::tr!("Keine laufenden Tätigkeiten.")]
    );
    app.header_presence.as_mut().unwrap().work = Some(BTreeMap::new());
    assert_eq!(
        runner_work_lines(&app, runner),
        [crate::tr!("Keine laufenden Tätigkeiten.")]
    );
}

#[test]
fn runner_header_icon_shows_only_availability_without_work_animation() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let icon_at = |app: &App, time| {
        let mut bounds = egui::Rect::NOTHING;
        let frame = ctx.run(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    bounds = header_runners(ui, app, app.settings.project)[0]
                        .1
                        .show(ui)
                        .rect;
                });
            },
        );
        let color = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == design::RUNNER_ICON => {
                    Some(text.galley.job.sections[0].format.color)
                }
                _ => None,
            })
            .expect("runner icon is painted");
        (bounds, color)
    };

    let (bounds, waiting_color) = icon_at(&app, 0.0);
    assert_eq!(icon_at(&app, 0.7), (bounds, waiting_color));

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    assert_eq!(icon_at(&app, 1.4), (bounds, GREEN));
    assert_eq!(icon_at(&app, 2.1), (bounds, GREEN));

    app.online = false;
    assert_eq!(icon_at(&app, 3.5).1, MUTED);
    app.online = true;
    let animation_time = ctx.style().animation_time;
    ctx.style_mut(|style| style.animation_time = 0.0);
    assert_eq!(icon_at(&app, 4.9), (bounds, GREEN));

    ctx.style_mut(|style| style.animation_time = animation_time);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
    assert_eq!(icon_at(&app, 6.3), (bounds, GREEN));
}

#[test]
fn runner_header_keeps_release_activity_separate_from_availability() {
    let mut app = crate::tests::fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands.clear();
    let mut runners = snapshot.runners.clone();
    let assigned = runners[0].id;
    let idle = RunnerId::new();
    runners.push(RunnerView {
        id: idle,
        ..runners[0].clone()
    });
    runners[0].release_running = true;
    runners[0].opencode = OpenCodeStatus::Unavailable;
    let release = DesktopPresence {
        connected_desktops: None,
        runner_work: None,
        server_resources: None,
        instances: vec![],
        clients: vec![],
        runners,
        project_sync: None,
        runner_activity: None,
    };
    app.backend.emit_for_test(Event::Presence(release.clone()));
    app.receive();

    let ctx = app.backend.context().clone();
    let check = |app: &App, active| {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let header = header_runners(ui, app, Some(ProjectId::new()));
                let assigned = &header.iter().find(|(id, _)| *id == assigned).unwrap().1;
                let idle = &header.iter().find(|(id, _)| *id == idle).unwrap().1;
                assert!(!assigned.pulse_icon);
                assert!(!idle.pulse_icon);
                assert_eq!(assigned.icon_color, if app.online { GREEN } else { MUTED });
                if active {
                    assert!(assigned
                        .tooltip
                        .plain_text()
                        .contains(crate::tr!("Release läuft")));
                }
            });
        });
    };
    check(&app, true);
    assert!(runner_work_lines(&app, assigned)
        .iter()
        .any(|line| line == crate::tr!("Release läuft")));
    assert!(!runner_work_lines(&app, idle)
        .iter()
        .any(|line| line == crate::tr!("Release läuft")));
    app.online = false;
    check(&app, false);
    assert_eq!(
        runner_work_lines(&app, assigned),
        [crate::tr!("Keine Verbindung zur Factory.")]
    );
    app.online = true;

    let mut finished = release;
    finished.runners[0].release_running = false;
    app.backend.emit_for_test(Event::Presence(finished));
    app.receive();
    check(&app, false);
}

#[test]
fn unreachable_runner_header_is_gray_even_with_cached_work_and_errors() {
    let mut app = crate::tests::fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = &mut snapshot.runners[0];
    runner.connection = ConnectionState::Unreachable;
    runner.release_running = true;
    runner.opencode = OpenCodeStatus::Unsupported {
        version: "0.0".into(),
    };
    runner.issues = vec![factory_protocol::RunnerIssue {
        retrying: Some(false),
        operation: "Command 123".into(),
        message: "Workspace storage full".into(),
    }];
    let details = runners(&app, app.settings.project).next().unwrap();
    assert_eq!(details.icon_color(), MUTED);
    assert_eq!(details.tooltip().status_color, MUTED);
    assert_eq!(details.connection_label(), crate::tr!("Offline"));
    assert!(!details.online());
}

#[test]
fn runner_header_never_flashes_red_during_automatic_recovery() {
    let mut app = crate::tests::fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands.clear();
    snapshot.runners[0].opencode = OpenCodeStatus::Ready {
        version: "1.0".into(),
    };
    let read = |app: &App| runners(app, None).next().unwrap().icon_color();
    for retrying in [None, Some(true)] {
        for operation in ["Command receive", "Command wait 123", "Command 123"] {
            for _ in 0..10 {
                Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues =
                    vec![factory_protocol::RunnerIssue {
                        operation: operation.into(),
                        message: "Factory nicht erreichbar".into(),
                        retrying,
                    }];
                assert_eq!(read(&app), GREEN);
                Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0]
                    .issues
                    .clear();
                assert_ne!(read(&app), RED);
            }
        }
    }
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].opencode = OpenCodeStatus::Unavailable;
    assert_eq!(read(&app), GREEN);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].opencode =
        OpenCodeStatus::Unsupported {
            version: "0.0".into(),
        };
    assert_eq!(read(&app), GREEN);
}

#[test]
fn runner_header_health_is_global_while_sync_bars_remain_project_scoped() {
    let mut app = crate::tests::fixture();
    let current = app.settings.project.unwrap();
    let pending = ProjectId::new();
    let blocked = ProjectId::new();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands.clear();
    let mut presence = DesktopPresence {
        connected_desktops: None,
        runner_work: Some(BTreeMap::new()),
        server_resources: None,
        instances: vec![],
        clients: vec![],
        runners: snapshot.runners.clone(),
        runner_activity: Some(BTreeMap::new()),
        project_sync: Some(
            [(
                blocked,
                project_sync::HeaderProject {
                    conflicted: true,
                    ..Default::default()
                },
            )]
            .into(),
        ),
    };
    let runner = &mut presence.runners[0];
    runner.connection = ConnectionState::Online;
    runner.opencode = OpenCodeStatus::Ready {
        version: "1.0".into(),
    };
    runner.issues.clear();
    runner.resources = None;
    runner.release_running = false;
    runner.project_sync = None;
    runner.project_sync_status = [
        (
            current,
            project_sync::ProjectStatus {
                confirmed: true,
                ..Default::default()
            },
        ),
        (pending, project_sync::ProjectStatus::default()),
        (blocked, project_sync::ProjectStatus::default()),
    ]
    .into();
    let runner_id = runner.id;
    let ctx = app.backend.context().clone();
    for (connection, runtime, issue, expected) in [
        (
            ConnectionState::Online,
            OpenCodeStatus::Ready {
                version: "1.0".into(),
            },
            None,
            GREEN,
        ),
        (
            ConnectionState::Online,
            OpenCodeStatus::Unavailable,
            None,
            GREEN,
        ),
        (
            ConnectionState::Online,
            OpenCodeStatus::NotConfigured,
            None,
            GREEN,
        ),
        (
            ConnectionState::Online,
            OpenCodeStatus::Unsupported {
                version: "0.0".into(),
            },
            None,
            GREEN,
        ),
        (
            ConnectionState::Online,
            OpenCodeStatus::Ready {
                version: "1.0".into(),
            },
            Some(false),
            GREEN,
        ),
        (
            ConnectionState::Online,
            OpenCodeStatus::Ready {
                version: "1.0".into(),
            },
            Some(true),
            GREEN,
        ),
        (
            ConnectionState::Suspect,
            OpenCodeStatus::Ready {
                version: "1.0".into(),
            },
            None,
            MUTED,
        ),
        (
            ConnectionState::Unreachable,
            OpenCodeStatus::Ready {
                version: "1.0".into(),
            },
            None,
            MUTED,
        ),
    ] {
        presence.runners[0].connection = connection;
        presence.runners[0].opencode = runtime;
        presence.runners[0].issues = issue
            .into_iter()
            .map(|retrying| factory_protocol::RunnerIssue {
                retrying: Some(retrying),
                operation: "Command".into(),
                message: "Storage unavailable".into(),
            })
            .collect();
        app.backend.emit_for_test(Event::Presence(presence.clone()));
        app.receive();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for (project, sync) in [
                    (None, None),
                    (Some(current), Some(SyncBar::Current)),
                    (Some(pending), Some(SyncBar::Technical)),
                    (Some(blocked), Some(SyncBar::Technical)),
                ] {
                    let (_, item) = header_runners(ui, &app, project)
                        .into_iter()
                        .find(|(id, _)| *id == runner_id)
                        .unwrap();
                    assert_eq!(item.icon_color, expected, "project {project:?}");
                    assert!(!item.pulse_icon);
                    assert_eq!(
                        item.sync,
                        if connection == ConnectionState::Online {
                            sync
                        } else {
                            project.map(|_| SyncBar::Unknown)
                        }
                    );
                }
            });
        });
    }
}

#[test]
fn runner_header_omits_technical_diagnostics_without_removing_them_from_runner_details() {
    let mut app = crate::tests::fixture();
    let mut presence = DesktopPresence {
        connected_desktops: None,
        runner_work: None,
        server_resources: None,
        instances: vec![],
        clients: vec![],
        runners: app.snapshot.as_ref().unwrap().runners.clone(),
        project_sync: None,
        runner_activity: None,
    };
    presence.runners[0].issues = vec![factory_protocol::RunnerIssue {
        retrying: Some(true),
        operation: "Result delivery 123".into(),
        message: "Factory nicht erreichbar".into(),
    }];
    presence.runners[0].resources = Some(factory_core::resources::ResourceUsage {
        workspace_error: Some(
            "Intent-Bereinigung: C:\\workspaces\\sources\\build\\cargo.log".into(),
        ),
        logical_cpus: None,
        captured_unix_ms: 1000,
        host_cpu_percent: Some(30.0),
        host_memory_used_bytes: 6 * 1024 * 1024 * 1024,
        host_memory_total_bytes: 16 * 1024 * 1024 * 1024,
        process_cpu_percent: Some(12.0),
        process_memory_bytes: 358 * 1024 * 1024,
        own_process_memory_bytes: Some(98 * 1024 * 1024),
    });
    app.backend.emit_for_test(Event::Presence(presence.clone()));
    app.receive();
    let read = |app: &App| {
        let details = runners(app, app.settings.project).next().unwrap();
        (details.icon_color(), details.tooltip().plain_text())
    };
    assert_eq!(read(&app).0, GREEN);
    assert!(!read(&app)
        .1
        .contains(crate::tr!("Ergebnisübertragung ausstehend")));
    presence.runners[0]
        .issues
        .push(factory_protocol::RunnerIssue {
            retrying: Some(false),
            operation: "Command 456".into(),
            message: "Workspace storage full".into(),
        });
    app.backend.emit_for_test(Event::Presence(presence.clone()));
    app.receive();
    assert_eq!(read(&app).0, GREEN);
    let (_, tooltip) = read(&app);
    for diagnostic in [
        "Workspace storage full",
        "Factory nicht erreichbar",
        "Intent-Bereinigung",
        "cargo.log",
    ] {
        assert!(!tooltip.contains(diagnostic), "{tooltip}");
    }
    let runner = &app.header_presence.as_ref().unwrap().runners[0];
    let diagnostics = crate::infrastructure::runner_diagnostic_lines(runner)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(diagnostics.contains("Workspace storage full"));
    assert!(diagnostics.contains("cargo.log"));
    presence.runners[0].issues.clear();
    app.backend.emit_for_test(Event::Presence(presence));
    app.receive();
    assert_ne!(read(&app).0, AMBER);
    assert!(!read(&app)
        .1
        .contains(crate::tr!("Ergebnisübertragung ausstehend")));
}

#[test]
fn runner_header_marks_a_checkpoint_and_sync_in_another_project() {
    let mut app = crate::tests::fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets.clear();
    snapshot.questions.clear();
    let command = &mut snapshot.commands[0];
    command.kind = factory_core::CommandKind::Checkpoint;
    command.agent_progress = None;
    let id = snapshot.runners[0].id;
    snapshot.runners[0].opencode = OpenCodeStatus::Unavailable;

    let read = |app: &App| {
        let details = runners(app, app.settings.project).next().unwrap();
        (details.icon_color(), details.tooltip().plain_text())
    };
    assert_eq!(read(&app).0, GREEN);

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands[0].state = CommandState::Succeeded;
    assert_eq!(read(&app).0, GREEN);

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.runners[0].project_sync_status.insert(
        ProjectId::new(),
        project_sync::ProjectStatus {
            syncing: true,
            ..Default::default()
        },
    );
    let (color, tooltip) = read(&app);
    assert_eq!(color, GREEN);
    assert!(tooltip.contains(crate::tr!("Sync läuft")));
    assert!(runner_work_lines(&app, id)
        .iter()
        .any(|line| line == crate::tr!("Sync läuft")));
    app.online = false;
    assert_eq!(read(&app).0, MUTED);
}

#[test]
fn header_sync_survives_view_snapshots_without_mixing_projects() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let other = ProjectId::new();
    let head = "a".repeat(40);
    let mut overview = (**app.snapshot.as_ref().unwrap()).clone();
    overview
        .server_capabilities
        .push(factory_protocol::desktop_reads::CAPABILITY.into());
    overview.project_sync.insert(
        project,
        project_sync::State {
            head: Some(head.clone()),
            ..Default::default()
        },
    );
    let mut intent = overview.clone();
    intent.project_sync.clear();
    intent.runners[0].project_sync = None;
    let mut runners = overview.runners.clone();
    // The global aggregate must not change the selected project's indicators.
    runners[0].project_sync = Some(project_sync::RunnerStatus {
        projects: 2,
        behind: 1,
        syncing: true,
        blocked: 0,
    });
    runners[0].project_sync_status.insert(
        project,
        project_sync::ProjectStatus {
            applied: Some(head.clone()),
            confirmed: true,
            ..Default::default()
        },
    );
    runners[0].project_sync_status.insert(
        other,
        project_sync::ProjectStatus {
            syncing: true,
            ..Default::default()
        },
    );
    let mut presence = DesktopPresence {
        connected_desktops: None,
        runner_work: None,
        server_resources: None,
        instances: vec![],
        clients: vec![],
        runners,
        runner_activity: None,
        project_sync: Some(
            [
                (
                    project,
                    project_sync::HeaderProject {
                        head: Some(head.clone()),
                        integration: project_sync::IntegrationActivity {
                            waiting: 1,
                            working: true,
                            blocked: true,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                ),
                (
                    other,
                    project_sync::HeaderProject {
                        head: Some(head.clone()),
                        conflicted: true,
                        ..Default::default()
                    },
                ),
            ]
            .into(),
        ),
    };
    for id in [project, other] {
        app.settings.local_copies.push(LocalCopy {
            import_existing: false,
            server: app.server.clone(),
            project: id,
            path: id.to_string(),
        });
        app.local_copy_status.insert(
            id,
            project_sync::TargetReport {
                auto_submit_at_ms: None,
                name: "Local".into(),
                path: id.to_string(),
                commit: Some(head.clone()),
                phase: project_sync::TargetPhase::Current,
            },
        );
    }
    app.backend.emit_for_test(Event::Presence(presence.clone()));
    for (in_intent, snapshot) in [(false, overview.clone()), (true, intent), (false, overview)] {
        if in_intent {
            app.view_intent_question(&snapshot, &snapshot.tickets[0], &snapshot.commands[0]);
            assert!(app.active_tab > 0);
        } else {
            app.active_tab = 0;
        }
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
        app.receive();
        let active = header_project(&app).map(|p| p.id);
        assert_eq!(active, Some(project));
        assert_eq!(factory_sync(&app, active), SyncBar::Current);
        assert_eq!(
            crate::project_sync_view::personal_status(&app, project).0,
            SyncBar::Current
        );
        assert_eq!(
            super::runners(&app, active).next().unwrap().sync,
            Some(RunnerSync::Current)
        );
    }

    assert_eq!(factory_sync(&app, Some(other)), SyncBar::Technical);
    assert_eq!(
        crate::project_sync_view::personal_status(&app, other).0,
        SyncBar::Action
    );
    assert_eq!(
        super::runners(&app, Some(other)).next().unwrap().sync,
        Some(RunnerSync::Blocked)
    );
    presence
        .project_sync
        .as_mut()
        .unwrap()
        .get_mut(&other)
        .unwrap()
        .conflicted = false;
    app.backend.emit_for_test(Event::Presence(presence));
    app.receive();
    assert_eq!(factory_sync(&app, Some(other)), SyncBar::Syncing);
    assert_eq!(factory_sync(&app, Some(project)), SyncBar::Current);
    assert_eq!(factory_sync(&app, None), SyncBar::Unknown);
    assert_eq!(super::runners(&app, None).next().unwrap().sync, None);
    app.online = false;
    assert_eq!(factory_sync(&app, Some(project)), SyncBar::Unknown);
    assert_eq!(
        crate::project_sync_view::personal_status(&app, project).0,
        SyncBar::Unknown
    );
}
