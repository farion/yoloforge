#[test]
fn navigation_and_remote_copy_use_the_same_status_color_and_wait_icon() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let state = state(&app, project).unwrap().clone();
    let target = wire::LocalTarget {
        desktop: RequestId::new(), name: "Remote desktop".into(), path: "/remote".into(),
        commit: Some("b".repeat(40)), phase: wire::TargetPhase::Waiting,
        seen_ms: crate::overview::now_ms(), operating_system: Some("Windows".into()),
        auto_submit_at_ms: None,
    };
    app.sync_details = Details {
        project: Some(project), generation: app.backend.generation,
        boot: Some(app.snapshot.as_ref().unwrap().boot_id), head: state.head.clone(),
        targets: Some(wire::TargetPage { entries: vec![target], next: None, comparison: None }),
        ..Default::default()
    };
    for (phase, expected, color) in [
        (wire::TargetPhase::Waiting, Status::IntegrationWaiting, BLUE),
        (wire::TargetPhase::Syncing, Status::Syncing, BLUE),
        (wire::TargetPhase::LocalChanges, Status::LocalChanges, AMBER),
        (wire::TargetPhase::Unavailable, Status::Retrying, RED),
        (wire::TargetPhase::Current, Status::LocalBehind, BLUE),
        (wire::TargetPhase::Current, Status::Current, GREEN),
    ] {
        let target = &mut app.sync_details.targets.as_mut().unwrap().entries[0];
        target.phase = phase;
        if expected == Status::Current { target.commit = state.head.clone(); }
        assert_eq!(summary(&app), expected);
        assert!(matches!(rail_indicator(&app), design::RowIndicator::Status(icon, tint, _)
            if icon == expected.icon() && tint == color));
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                navigation(ui, &app, false);
                show_local_targets(ui, &mut app, project, &state);
            });
        });
        let (_, tile_color) = ctx.data(|d| d.get_temp::<(egui::Rect, Color32)>(
            egui::Id::new(("test-sync-tile", "Remote desktop (Windows)")))).unwrap();
        assert_eq!(tile_color, color);
        if phase == wire::TargetPhase::Waiting {
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.job.text == egui_phosphor::regular::CLOCK && text.fallback_color == BLUE)));
            assert_ne!(expected, Status::Syncing, "Waiting must not animate as active sync");
        }
    }
    let target = &mut app.sync_details.targets.as_mut().unwrap().entries[0];
    target.phase = wire::TargetPhase::Waiting;
    target.seen_ms = crate::overview::now_ms() - wire::LOCAL_TARGET_FRESHNESS_MS - 1;
    assert_eq!(summary(&app), Status::Current, "Inactive copies must not report active waiting");
    app.sync_details.project = Some(ProjectId::new());
    app.sync_details.targets.as_mut().unwrap().entries[0].phase = wire::TargetPhase::LocalChanges;
    assert_eq!(summary(&app), Status::Current, "Other projects must not affect navigation");
}

#[test]
fn aggregate_checkout_wait_is_blue_without_claiming_active_work() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap()
        .local_targets.waiting = 1;
    assert_eq!(summary(&app), Status::LocalBehind);
    assert!(matches!(rail_indicator(&app), design::RowIndicator::Status(icon, color, _)
        if icon == egui_phosphor::regular::CLOCK && color == BLUE));
}
