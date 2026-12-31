#[test]
fn stateless_sync_order_is_independent_of_owner_and_stale_receipts_do_not_count() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    register_test_copy(&mut app, project);
    let own = app.backend.desktop_id.unwrap();
    let state = state(&app, project).unwrap().clone();
    let copy = |desktop, name: &str, commit| wire::LocalTarget {
        error: None,
        connected: Some(true),
        desktop,
        name: name.into(),
        path: "/checkout".into(),
        commit,
        phase: wire::TargetPhase::Current,
        seen_ms: 1234,
        operating_system: None,
        auto_submit_at_ms: None,
    };
    let mut ids = [RequestId::new(), RequestId::new()];
    ids.sort();
    app.sync_details = Details {
        project: Some(project),
        generation: app.backend.generation,
        boot: Some(app.snapshot.as_ref().unwrap().boot_id),
        head: state.head.clone(),
        targets: Some(wire::TargetPage {
            entries: vec![
                copy(own, "Desktop", state.head.clone()),
                copy(ids[1], "beatricewin", Some("old".into())),
                copy(ids[0], "BEATRICEWIN", state.head.clone()),
            ],
            next: None,
            comparison: None,
        }),
        ..Default::default()
    };
    app.local_copy_status.insert(
        project,
        wire::TargetReport {
            name: "Desktop".into(),
            path: "/checkout".into(),
            commit: state.head.clone(),
            phase: wire::TargetPhase::Current,
            auto_submit_at_ms: None,
        },
    );
    for desktop in [own, ids[0]] {
        app.backend.desktop_id = Some(desktop);
        assert_eq!(
            local_targets(&app, project)
                .iter()
                .map(|t| t.desktop)
                .collect::<Vec<_>>(),
            [ids[0], ids[1], own]
        );
        assert_eq!(
            confirmation_progress(&app, project, &state, &rows(&app, project)),
            Some(crate::tr!(
                "Factory-Stand bestätigt: {} von {} Zielen",
                3,
                4
            ))
        );
    }
}

#[test]
fn navigation_and_remote_copy_use_the_same_status_color_and_wait_icon() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let state = state(&app, project).unwrap().clone();
    let target = wire::LocalTarget {
        error: None,
        connected: None,
        desktop: RequestId::new(),
        name: "Remote desktop".into(),
        path: "/remote".into(),
        commit: Some("b".repeat(40)),
        phase: wire::TargetPhase::Waiting,
        seen_ms: crate::overview::now_ms(),
        operating_system: Some("Windows".into()),
        auto_submit_at_ms: None,
    };
    app.sync_details = Details {
        project: Some(project),
        generation: app.backend.generation,
        boot: Some(app.snapshot.as_ref().unwrap().boot_id),
        head: state.head.clone(),
        targets: Some(wire::TargetPage {
            entries: vec![target],
            next: None,
            comparison: None,
        }),
        ..Default::default()
    };
    for (phase, expected, color) in [
        (wire::TargetPhase::Waiting, Status::CheckoutWaiting, BLUE),
        (wire::TargetPhase::Syncing, Status::Syncing, BLUE),
        (wire::TargetPhase::LocalChanges, Status::LocalChanges, AMBER),
        (wire::TargetPhase::Unavailable, Status::Retrying, RED),
        (wire::TargetPhase::Current, Status::LocalBehind, BLUE),
        (wire::TargetPhase::Current, Status::Current, GREEN),
    ] {
        let target = &mut app.sync_details.targets.as_mut().unwrap().entries[0];
        target.phase = phase;
        if expected == Status::Current {
            target.commit = state.head.clone();
        }
        assert_eq!(summary(&app), expected);
        assert!(
            matches!(rail_indicator(&app), design::RowIndicator::Status(icon, tint, _)
            if icon == expected.icon() && tint == color)
        );
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                navigation(ui, &app, false);
                show_local_targets(ui, &mut app, project, &state);
            });
        });
        let (_, tile_color) = ctx
            .data(|d| {
                d.get_temp::<(egui::Rect, Color32)>(egui::Id::new((
                    "test-sync-tile",
                    "Remote desktop (Windows)",
                )))
            })
            .unwrap();
        assert_eq!(tile_color, color);
        if phase == wire::TargetPhase::Waiting {
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.job.text == egui_phosphor::regular::CLOCK && text.fallback_color == BLUE)));
            assert_ne!(
                expected,
                Status::Syncing,
                "Waiting must not animate as active sync"
            );
        }
    }
    let target = &mut app.sync_details.targets.as_mut().unwrap().entries[0];
    target.phase = wire::TargetPhase::Waiting;
    target.seen_ms = crate::overview::now_ms() - wire::LOCAL_TARGET_FRESHNESS_MS - 1;
    assert_eq!(
        summary(&app),
        Status::Current,
        "Inactive copies must not report active waiting"
    );
    app.sync_details.project = Some(ProjectId::new());
    app.sync_details.targets.as_mut().unwrap().entries[0].phase = wire::TargetPhase::LocalChanges;
    assert_eq!(
        summary(&app),
        Status::Current,
        "Other projects must not affect navigation"
    );
}

#[test]
fn stale_aggregate_wait_cannot_make_navigation_blue_without_a_blue_row() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .project_sync
        .get_mut(&project)
        .unwrap()
        .local_targets
        .waiting = 1;
    assert_eq!(summary(&app), Status::Current);
    assert!(
        matches!(rail_indicator(&app), design::RowIndicator::Status(icon, color, _)
        if icon == egui_phosphor::regular::CHECK_CIRCLE && color == GREEN)
    );
}

#[test]
fn transport_presence_keeps_unchanged_remote_copy_online_and_updates_both_projections() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(wire::STATUS_CAPABILITY.into());
    let desktop = RequestId::new();
    let mut view = wire::StatusView {
        boot_id: snapshot.boot_id,
        state: snapshot.project_sync.get(&project).cloned(),
        runners: snapshot.runners.clone(),
        runner_checkouts: vec![],
        requires_input: false,
        comparison: None,
        copies: Some(wire::TargetPage {
            entries: vec![wire::LocalTarget {
                error: None,
                connected: Some(true),
                desktop,
                name: "Remote".into(),
                path: "/remote".into(),
                commit: Some("b".repeat(40)),
                phase: wire::TargetPhase::Waiting,
                seen_ms: 1,
                operating_system: Some("Windows".into()),
                auto_submit_at_ms: None,
            }],
            next: None,
            comparison: None,
        }),
    };
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(summary(&app), Status::CheckoutWaiting);
    let state = state(&app, project).unwrap().clone();
    assert!(target_connected(&app, &local_targets(&app, project)[0]));
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            navigation(ui, &app, false);
            show_local_targets(ui, &mut app, project, &state);
        });
    });
    assert_eq!(
        ctx.data(|d| d.get_temp::<(egui::Rect, Color32)>(egui::Id::new((
            "test-sync-tile",
            "Remote (Windows)"
        ))))
        .unwrap()
        .1,
        BLUE
    );
    // The existing infrastructure observation supplies current transport state,
    // without another Git report, status read, or time-based expiry in the UI.
    app.header_presence = Some(crate::connection_info::HeaderPresence {
        connected_desktops: Some(vec![]),
        runners: vec![],
        projects: None,
        activity: None,
        work: None,
    });
    assert!(!target_connected(&app, &local_targets(&app, project)[0]));
    assert_eq!(summary(&app), Status::Current);
    app.header_presence.as_mut().unwrap().connected_desktops = Some(vec![desktop]);
    assert_eq!(summary(&app), Status::CheckoutWaiting);
    view.copies.as_mut().unwrap().entries[0].phase = wire::TargetPhase::Current;
    view.copies.as_mut().unwrap().entries[0].commit = state.head.clone();
    receive_status(&mut app, project, 0, Some(view));
    assert_eq!(summary(&app), Status::Current);
}
