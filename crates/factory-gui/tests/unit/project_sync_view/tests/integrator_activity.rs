#[test]
fn sync_header_integrator_uses_factory_agent_activity_not_sync_work() {
    use factory_protocol::project_agents::{AgentSession, ProjectAgents};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .integration
        .working = true;
    app.factory_flow.motion = false;
    for state in [
        "accepted",
        "finalizing",
        "waiting_input",
        "pending",
        "failed",
        "completed",
    ] {
        crate::project_agents::set_test_data(
            &mut app,
            ProjectAgents {
                sessions: vec![AgentSession {
                    role: "merger".into(),
                    root: CommandId::new(),
                    latest: CommandId::new(),
                    state: state.into(),
                    created_unix_ms: 0,
                }],
                ..Default::default()
            },
        );
        let output = frame(&mut app, egui::vec2(820.0, 560.0), vec![]);
        let ctx = app.backend.context();
        let button = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-integrator")))
            .unwrap();
        let colors: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if button.contains(text.pos)
                        && text.galley.text() == egui_phosphor::regular::PLUGS_CONNECTED =>
                {
                    Some(text.galley.job.sections[0].format.color)
                }
                _ => None,
            })
            .collect();
        assert_eq!(colors.len(), 1);
        assert_eq!(
            colors[0] == BLUE,
            matches!(state, "accepted" | "finalizing"),
            "{state}"
        );
        assert!(!crate::project_agents::navigation_role_working(
            &app,
            ProjectId::new(),
            "merger"
        ));
        app.online = false;
        assert!(!crate::project_agents::navigation_role_working(
            &app, project, "merger"
        ));
        app.online = true;
    }
}

#[test]
fn general_integrator_and_stale_history_never_animate_confirmed_sync() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .project_sync
        .get_mut(&project)
        .unwrap()
        .local_targets = wire::LocalTargetActivity::default();
    let activity = &mut snapshot.project_sync.get_mut(&project).unwrap().integrator;
    *activity = wire::IntegrationActivity {
        waiting: 1,
        working: true,
        blocked: false,
        ..Default::default()
    };
    app.sync_details = Details {
        project: Some(project),
        generation: app.backend.generation,
        boot: Some(app.snapshot.as_ref().unwrap().boot_id),
        head: Some("a".repeat(40)),
        page: Some(wire::IntegrationPage {
            entries: vec![wire::Integration {
                sequence: 1,
                source: "intent".into(),
                command: None,
                oid: "a".repeat(40),
                status: wire::IntegrationStatus::Proposed,
                base: None,
                resolution: None,
                result: None,
                merger_retry_available: false,
                working: true,
                blocker: None,
                delivery_reason: None,
                target_confirmed: false,
            }],
            next_before: None,
            factory_git_path: None,
            factory_filesystem: Default::default(),
            runner_storage: Default::default(),
        }),
        ..Default::default()
    };
    assert_eq!(
        integrator_status(&app, project),
        Some((crate::tr!("Integrator arbeitet"), BLUE))
    );
    let size = egui::vec2(1000.0, 800.0);
    for working in [true, false] {
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .project_sync
            .get_mut(&project)
            .unwrap()
            .integrator
            .working = working;
        assert_eq!(summary(&app), Status::Current);
        let output = frame(&mut app, size, vec![]);
        let (tile, color) = app
            .backend
            .context()
            .data(|d| {
                d.get_temp::<(egui::Rect, Color32)>(egui::Id::new((
                    "test-sync-tile",
                    crate::tr!("Projektstand"),
                )))
            })
            .unwrap();
        assert_eq!(color, GREEN);
        assert!(!shows(&output, crate::tr!("Git-Projektabgleich läuft")));
        assert!(!output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(text)
            if tile.contains(text.pos) && text.galley.job.text==egui_phosphor::regular::GEAR_SIX)));
    }
    // Candidate adoption is Integrator work, not checkout synchronization.
    let state = Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap();
    state.integration.waiting = 1;
    assert_eq!(summary(&app), Status::Current);
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .integration
        .working = true;
    assert_eq!(summary(&app), Status::Current);
    frame(&mut app, size, vec![]);
    let (_, color) = app
        .backend
        .context()
        .data(|d| {
            d.get_temp::<(egui::Rect, Color32)>(egui::Id::new((
                "test-sync-tile",
                crate::tr!("Projektstand"),
            )))
        })
        .unwrap();
    assert_eq!(color, GREEN);
}

#[test]
fn merger_activity_does_not_drive_navigation_but_local_blockers_do() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let state = Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap();
    state.integration = wire::IntegrationActivity {
        waiting: 1,
        working: true,
        blocked: false,
        ..Default::default()
    };
    assert_eq!(summary(&app), Status::Current);
    let state = Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap();
    state.integration.working = false;
    assert_eq!(summary(&app), Status::Current);
    let state = Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap();
    state.integration = Default::default();
    state.local_targets = wire::LocalTargetActivity {
        waiting: 1,
        blocked: true,
        ..Default::default()
    };
    assert_eq!(summary(&app), Status::Current);
    assert!(
        app.sync_details.page.is_none(),
        "Navigation does not fetch integration history"
    );
}

#[test]
fn merger_input_and_pause_do_not_hide_actual_transfers_or_sync_errors() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(wire::STATUS_CAPABILITY.into());
    snapshot
        .projects
        .iter_mut()
        .find(|p| p.id == project)
        .unwrap()
        .paused = true;
    let mut state = snapshot.project_sync.remove(&project).unwrap();
    state.integration = wire::IntegrationActivity {
        waiting: 1,
        working: true,
        blocked: true,
        ..Default::default()
    };
    let mut view = wire::StatusView {
        copies: None,
        boot_id: snapshot.boot_id,
        state: Some(state),
        runners: snapshot.runners.clone(),
        runner_checkouts: vec![],
        requires_input: true,
        comparison: None,
    };
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(summary(&app), Status::Current);
    view.runners[0]
        .project_sync_status
        .get_mut(&project)
        .unwrap()
        .syncing = true;
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(summary(&app), Status::Syncing);
    view.runners[0]
        .project_sync_status
        .get_mut(&project)
        .unwrap()
        .syncing = false;
    view.state
        .as_mut()
        .unwrap()
        .blocked
        .insert(view.runners[0].id.to_string(), "Git fetch failed".into());
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(summary(&app), Status::Retrying);
    view.state.as_mut().unwrap().blocked.clear();
    view.state.as_mut().unwrap().local_targets.working = true;
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(summary(&app), Status::Current);
    view.state.as_mut().unwrap().local_targets.working = false;
    view.state.as_mut().unwrap().local_targets.blocked = true;
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(summary(&app), Status::Current);
    view.state.as_mut().unwrap().local_targets.blocked = false;
    view.state.as_mut().unwrap().head = Some("b".repeat(40));
    receive_status(&mut app, project, 0, Some(view));
    assert_eq!(
        summary(&app),
        Status::Unknown,
        "New Factory heads still require new runner receipts"
    );
}

#[test]
fn local_copy_is_one_target_with_one_submit_action_in_small_and_large_windows() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.extend([
            wire::INTEGRATION_CAPABILITY.into(),
            wire::TARGETS_CAPABILITY.into(),
            wire::FACTORY_MERGER_CAPABILITY.into(),
            wire::MAIN_DELIVERY_CAPABILITY.into(),
        ]);
        let desktop = app.backend.desktop_id.unwrap_or_else(RequestId::new);
        app.backend.desktop_id = Some(desktop);
        app.settings
            .local_copies
            .push(crate::persistence::LocalCopy {
                import_existing: false,
                server: app.server.clone(),
                project,
                path: "/local/project".into(),
            });
        app.local_copy_status.insert(
            project,
            wire::TargetReport {
                auto_submit_at_ms: None,
                name: "Desktop".into(),
                path: "/local/project".into(),
                commit: Some("b".repeat(40)),
                phase: wire::TargetPhase::LocalChanges,
            },
        );
        app.sync_details = Details {
            project: Some(project),
            generation: app.backend.generation,
            boot: Some(app.snapshot.as_ref().unwrap().boot_id),
            head: Some("a".repeat(40)),
            ..Default::default()
        };
        let mut output = frame(&mut app, size, vec![]);
        for _ in 0..2 {
            output = frame(&mut app, size, vec![]);
        }
        assert_eq!(
            occurrences(&output, crate::tr!("Lokale Änderungen einreichen")),
            1
        );
        assert!(shows(&output, egui_phosphor::regular::BOX_ARROW_UP));
        assert_eq!(occurrences(&output, crate::tr!("Commit einreichen")), 0);
        assert!(!shows(
            &output,
            crate::tr!("Abnahme bezieht sich auf den Factory-Stand, nicht auf die lokale Kopie.")
        ));
        let (button, enabled) = app
            .backend
            .context()
            .data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-submit-local-copy")))
            .unwrap();
        assert!(enabled);
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(button));
        let due = crate::overview::now_ms() + 272_000;
        app.local_copy_status
            .get_mut(&project)
            .unwrap()
            .auto_submit_at_ms = Some(due);
        let output = frame(&mut app, size, vec![]);
        assert!(shows(&output, crate::tr!("Jetzt direkt übernehmen")));
        assert!(
            shows(&output, egui_phosphor::regular::BOX_ARROW_UP),
            "Automatic takeover countdown must not hide uploadable local changes"
        );
        assert!(shows(&output, &local_countdown(due, due - 272_000)));
        assert_eq!(
            personal_status(&app, project).0,
            crate::connection_info::SyncBar::AutoSubmit
        );
        assert_eq!(summary(&app).color(), BLUE);
        app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::Syncing;
        let output = frame(&mut app, size, vec![]);
        assert!(
            !shows(&output, crate::tr!("Lokale Änderungen einreichen")),
            "Do not show unavailable actions during automatic sync"
        );
        let (rect, enabled) = app
            .backend
            .context()
            .data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-submit-local-copy")))
            .unwrap();
        assert!(!enabled);
        assert_eq!(rect, egui::Rect::NOTHING);
        // Upload completion is not a new local edit. Repeated Factory
        // observations must keep the integration wait instead of offering
        // another submission, including between subsequent transfers.
        app.local_copy_status
            .get_mut(&project)
            .unwrap()
            .auto_submit_at_ms = None;
        for phase in [
            wire::TargetPhase::Waiting,
            wire::TargetPhase::Waiting,
            wire::TargetPhase::Syncing,
            wire::TargetPhase::Waiting,
        ] {
            app.local_copy_status.get_mut(&project).unwrap().phase = phase;
            let output = frame(&mut app, size, vec![]);
            if phase == wire::TargetPhase::Waiting {
                assert!(shows(&output, egui_phosphor::regular::CLOCK));
                assert!(!shows(&output, egui_phosphor::regular::BOX_ARROW_UP));
            }
            assert!(shows(
                &output,
                if phase == wire::TargetPhase::Waiting {
                    crate::tr!("Warte auf Bestätigung des Commits durch die Factory.")
                } else {
                    crate::tr!("Synchronisieren")
                }
            ));
            assert!(!shows(&output, crate::tr!("Lokale Änderungen einreichen")));
            assert!(!shows(&output, crate::tr!("Jetzt direkt übernehmen")));
            let (rect, enabled) = app
                .backend
                .context()
                .data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-submit-local-copy")))
                .unwrap();
            assert_eq!((rect, enabled), (egui::Rect::NOTHING, false));
            let title = format!("Desktop ({})", factory_protocol::client_operating_system());
            let (_, color) = app
                .backend
                .context()
                .data(|d| {
                    d.get_temp::<(egui::Rect, Color32)>(egui::Id::new((
                        "test-sync-tile",
                        title.as_str(),
                    )))
                })
                .unwrap();
            assert_eq!(color, BLUE);
            assert_eq!(summary(&app).color(), color);
            if phase == wire::TargetPhase::Waiting {
                assert!(
                    matches!(rail_indicator(&app), design::RowIndicator::Status(icon, tint, _)
                    if icon == egui_phosphor::regular::CLOCK && tint == color)
                );
            }
        }
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .project_sync
            .get_mut(&project)
            .unwrap()
            .head = Some("b".repeat(40));
        app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::Current;
        let output = frame(&mut app, size, vec![]);
        assert!(!shows(&output, crate::tr!("Warte auf Integration")));
        assert!(!shows(&output, crate::tr!("Lokale Änderungen einreichen")));
        // Only a genuinely new edit makes the submission action available.
        app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::LocalChanges;
        let output = frame(&mut app, size, vec![]);
        assert!(shows(&output, crate::tr!("Lokale Änderungen einreichen")));
    }
}

#[test]
fn reintegration_is_the_same_intent_state_in_list_and_overview_even_if_source_runner_is_offline() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    // The reviewed source is historical, not a live execution waiting for
    // its offline Runner. Integration is queued independently of it.
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    let mut ticket = snapshot.tickets[0].clone();
    ticket.routing_note = INTEGRATION_WAITING_NOTE.into();
    ticket.status = TicketState::IntegrationQueued;
    for runner in &mut snapshot.runners {
        runner.connection = ConnectionState::Unreachable;
    }
    assert_eq!(
        crate::model::task_display_status(snapshot, &ticket),
        crate::tr!("Wartet auf Integration")
    );
    assert_eq!(
        crate::overview::intent_status_label(snapshot, &ticket),
        crate::tr!("Wartet auf Integration")
    );
}
