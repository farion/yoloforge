#[test]
fn sync_menu_stays_green_in_intents_and_sync_with_offline_runner_history() {
    assert_eq!(Status::Offline.runner_label(), crate::tr!("Offline"));
    assert_eq!(Status::Offline.color(), MUTED);
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let offline = RunnerId::new();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(wire::STATUS_CAPABILITY.into());
    let mut state = snapshot.project_sync.remove(&project).unwrap();
    state
        .blocked
        .insert(offline.to_string(), "Earlier Git attempt".into());
    state
        .observed
        .insert(format!("{offline}/cache"), "b".repeat(40));
    state.repairs.insert(offline.to_string(), RequestId::new());
    let mut view = wire::StatusView {
        copies: None,
        boot_id: snapshot.boot_id,
        state: Some(state),
        runners: snapshot.runners.clone(),
        runner_checkouts: vec![],
        requires_input: false,
        comparison: None,
    };
    for runner in &mut snapshot.runners {
        runner.project_sync_status.clear();
    }
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert!(rows(&app, project)
        .iter()
        .any(|r| r.id == offline && r.pending && r.status == Status::Offline));
    assert_eq!(
        rows(&app, project)
            .iter()
            .find(|r| r.id == offline)
            .unwrap()
            .applied,
        Some("b".repeat(40))
    );

    for (page, filter) in [
        (Page::Tasks, 0),
        (Page::Tasks, 2),
        (Page::Synchronization, 0),
    ] {
        app.set_page(page);
        app.task_filter = filter;
        let output = frame(&mut app, egui::vec2(1440.0, 1000.0), vec![]);
        if page == Page::Synchronization {
            assert!(shows(&output, crate::tr!("Offline")));
            assert!(!shows(&output, "Earlier Git attempt"));
            assert!(output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.job.text == egui_phosphor::regular::CLOUD_SLASH
                    && t.fallback_color == MUTED)));
        }
        let menu = app
            .backend
            .context()
            .data(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new((
                    "test-project-navigation",
                    Page::Synchronization,
                )))
            })
            .unwrap();
        assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.job.text == egui_phosphor::regular::CHECK_CIRCLE && t.fallback_color == GREEN
                && menu.contains(t.pos))), "{page:?}, filter {filter}");
    }

    view.runners[0]
        .project_sync_status
        .get_mut(&project)
        .unwrap()
        .confirmed = false;
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(
        summary(&app),
        Status::Unknown,
        "Online runners need a current receipt"
    );
    view.requires_input = true;
    view.state.as_mut().unwrap().integration.working = true;
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(
        summary(&app),
        Status::Unknown,
        "Merger input must not override checkout status"
    );
    view.requires_input = false;
    view.state.as_mut().unwrap().integration.working = false;
    view.runners.clear();
    view.state.as_mut().unwrap().head = None;
    receive_status(&mut app, project, 0, Some(view));
    assert_eq!(
        summary(&app),
        Status::Unknown,
        "A missing Factory head is not green"
    );
}

#[test]
fn menu_uses_check_clock_warning_and_upload_for_the_actual_project_status() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let ctx = app.backend.context().clone();
    let draw = |app: &App, time| {
        let output = ctx.run(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(
                        navigation(ui, app, false).rect.height(),
                        design::LIST_ROW_HEIGHT
                    );
                });
            },
        );
        assert!(!output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.job.text == summary(app).label())));
        output
    };
    let contains = |output: &egui::FullOutput, icon: &str, color| {
        output.shapes.iter().any(|s|
        matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == icon && t.fallback_color == color))
    };
    assert!(contains(
        &draw(&app, 0.0),
        egui_phosphor::regular::CHECK_CIRCLE,
        GREEN
    ));
    let warning = egui_phosphor::regular::WARNING_CIRCLE;
    register_test_copy(&mut app, project);
    app.local_copy_status.insert(
        project,
        wire::TargetReport {
            auto_submit_at_ms: None,
            name: "Desktop".into(),
            path: "/checkout".into(),
            commit: Some("b".repeat(40)),
            phase: wire::TargetPhase::LocalChanges,
        },
    );
    assert!(contains(
        &draw(&app, 0.0),
        egui_phosphor::regular::BOX_ARROW_UP,
        AMBER
    ));
    app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::Unavailable;
    assert!(contains(&draw(&app, 0.0), warning, RED));
    app.local_copy_status.remove(&project);
    app.settings.local_copies.clear();

    let targets = &mut Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .local_targets;
    *targets = wire::LocalTargetActivity {
        waiting: 1,
        ..Default::default()
    };
    assert!(contains(
        &draw(&app, 0.0),
        egui_phosphor::regular::CHECK_CIRCLE,
        GREEN
    ));
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .local_targets = Default::default();
    assert!(contains(
        &draw(&app, 0.0),
        egui_phosphor::regular::CHECK_CIRCLE,
        GREEN
    ));

    let targets = &mut Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .local_targets;
    *targets = wire::LocalTargetActivity {
        waiting: 1,
        local_changes: true,
        ..Default::default()
    };
    assert!(contains(
        &draw(&app, 0.0),
        egui_phosphor::regular::CHECK_CIRCLE,
        GREEN
    ));
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .local_targets
        .blocked = true;
    assert!(contains(
        &draw(&app, 0.0),
        egui_phosphor::regular::CHECK_CIRCLE,
        GREEN
    ));
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .local_targets = Default::default();

    let evidence = Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0]
        .project_sync_status
        .get_mut(&project)
        .unwrap();
    evidence.confirmed = false;
    evidence.syncing = true;
    let first = draw(&app, 0.0);
    assert!(contains(&first, egui_phosphor::regular::GEAR_SIX, BLUE));
    assert!(!contains(
        &first,
        egui_phosphor::regular::CLOCK,
        crate::app::PURPLE
    ));
    let angle = |output: &egui::FullOutput| {
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == egui_phosphor::regular::GEAR_SIX => {
                Some(t.angle)
            }
            _ => None,
        })
    };
    app.factory_flow.motion = true;
    let earlier = angle(&draw(&app, 0.2)).unwrap();
    assert!(angle(&draw(&app, 0.4)).unwrap() > earlier);
    app.factory_flow.motion = false;
    assert_eq!(angle(&draw(&app, 0.5)), Some(0.0));
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .blocked
        .insert(runner.to_string(), "conflict".into());
    assert_eq!(
        summary(&app),
        Status::Syncing,
        "Live automatic work takes priority over an old retry diagnostic"
    );
    assert!(!contains(
        &draw(&app, 0.6),
        egui_phosphor::regular::WARNING,
        RED
    ));
}

#[test]
fn sync_conflict_remains_an_error_while_unrelated_integration_work_runs() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(wire::STATUS_CAPABILITY.into());
    let mut state = snapshot.project_sync.remove(&project).unwrap();
    state.conflict.push("b".repeat(40));
    state.integration.blocked = true;
    let mut view = wire::StatusView {
        copies: None,
        boot_id: snapshot.boot_id,
        state: Some(state),
        runners: snapshot.runners.clone(),
        runner_checkouts: vec![],
        requires_input: false,
        comparison: None,
    };
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(summary(&app), Status::Retrying);
    for (phase, repair) in [("running", None), ("failed", Some("accepted"))] {
        view.state.as_mut().unwrap().integration.check = Some(wire::IntegrationCheck {
            integration: 1143,
            state: phase.into(),
            exit_code: None,
            repair_command: None,
            repair_role: None,
            repair_state: repair.map(str::to_owned),
        });
        receive_status(&mut app, project, 0, Some(view.clone()));
        assert_eq!(summary(&app), Status::Retrying);
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                navigation(ui, &app, false);
            });
        });
        assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.job.text == egui_phosphor::regular::WARNING_CIRCLE && t.fallback_color == RED)));
    }
    view.requires_input = true;
    receive_status(&mut app, project, 0, Some(view));
    assert_eq!(summary(&app), Status::Retrying);
}

#[test]
fn user_blockers_take_priority_but_automatic_retries_do_not_hide_sync() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    register_test_copy(&mut app, project);
    app.local_copy_status.insert(
        project,
        wire::TargetReport {
            auto_submit_at_ms: None,
            name: "Desktop".into(),
            path: "/checkout".into(),
            commit: Some("b".repeat(40)),
            phase: wire::TargetPhase::LocalChanges,
        },
    );
    assert_eq!(summary(&app), Status::LocalChanges);
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .integration
        .waiting = 1;
    assert_eq!(summary(&app), Status::LocalChanges);
    let state = Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap();
    state.integration.working = true;
    assert_eq!(summary(&app), Status::LocalChanges);
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .integration
        .blocked = true;
    assert_eq!(summary(&app), Status::LocalChanges);
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .local_targets
        .blocked = true;
    assert_eq!(
        summary(&app),
        Status::LocalChanges,
        "Aggregates must not override the visible copy"
    );
    assert_eq!(Status::Retrying.color(), RED);
    assert_eq!(Status::Syncing.color(), BLUE);
    assert_eq!(
        Status::LocalChanges.icon(),
        egui_phosphor::regular::BOX_ARROW_UP
    );
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .project_sync
        .get_mut(&project)
        .unwrap()
        .local_targets
        .blocked = false;
    snapshot.project_sync.get_mut(&project).unwrap().integration = Default::default();
    snapshot.runners[0]
        .project_sync_status
        .get_mut(&project)
        .unwrap()
        .confirmed = false;
    assert_eq!(
        summary(&app),
        Status::LocalChanges,
        "A pending upload is more informative than a missing runner receipt"
    );
    app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::Current;
    assert_eq!(summary(&app), Status::Unknown);
}

#[test]
fn waiting_integration_is_not_sync_work_but_runner_errors_are_red() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.extend([
        wire::INTEGRATION_CAPABILITY.into(),
        wire::FACTORY_MERGER_CAPABILITY.into(),
        wire::MAIN_DELIVERY_CAPABILITY.into(),
    ]);
    snapshot.project_sync.get_mut(&project).unwrap().integration = wire::IntegrationActivity {
        waiting: 1,
        working: false,
        blocked: true,
        ..Default::default()
    };
    let output = frame(&mut app, egui::vec2(1100.0, 760.0), vec![]);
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
    assert!(!shows(&output, crate::tr!("Wartet auf Integration")));
    assert_eq!(Status::Retrying.color(), RED);
    assert_eq!(Status::Queued.color(), BLUE);
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = snapshot.runners[0].id;
    snapshot
        .project_sync
        .get_mut(&project)
        .unwrap()
        .blocked
        .insert(runner.to_string(), "Earlier Git attempt".into());
    assert_eq!(rows(&app, project)[0].status, Status::Retrying);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection =
        ConnectionState::Unreachable;
    assert_eq!(rows(&app, project)[0].status, Status::Offline);
}

#[test]
fn queued_repair_does_not_claim_running_sync_work() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = snapshot.runners[0].id;
    snapshot
        .project_sync
        .get_mut(&project)
        .unwrap()
        .repairs
        .insert(runner.to_string(), RequestId::new());
    assert_eq!(summary(&app), Status::Queued);
    assert!(!progress(&app, project, &rows(&app, project))
        .unwrap()
        .working());
    assert!(!Progress::Reconciling.working());
    assert_eq!(
        Progress::Runners {
            running: 0,
            waiting: 1
        }
        .reason(),
        crate::tr!("Warte auf Runner-Start für Sync-Reparatur.")
    );
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0]
        .project_sync_status
        .get_mut(&project)
        .unwrap()
        .syncing = true;
    assert_eq!(summary(&app), Status::Syncing);
    assert!(progress(&app, project, &rows(&app, project))
        .unwrap()
        .working());
}
