#[test]
fn copy_and_runner_commit_messages_use_their_status_color() {
    let (mut app, project) = project_fixture();
    let snapshot = status_snapshot(&mut app);
    snapshot
        .server_capabilities
        .push(wire::TARGETS_CAPABILITY.into());
    let runner = snapshot.runners[0].id;
    let head = snapshot.project_sync[&project].head.clone();
    let view = wire::StatusView {
        delays: vec![],
        copies: Some(wire::TargetPage {
            entries: vec![wire::LocalTarget {
                desktop: RequestId::new(),
                name: "Desktop".into(),
                path: "/copy".into(),
                commit: head.clone(),
                phase: wire::TargetPhase::Current,
                seen_ms: 1,
                auto_submit_at_ms: None,
                operating_system: Some("Linux".into()),
                connected: Some(true),
                error: None,
            }],
            next: None,
            comparison: None,
        }),
        boot_id: snapshot.boot_id,
        state: snapshot.project_sync.get(&project).cloned(),
        runners: snapshot.runners.clone(),
        requires_input: false,
        comparison: None,
        runner_checkouts: vec![wire::RunnerCheckout {
            project,
            runner,
            seen_ms: 1,
            request: None,
            error: None,
            repair_command: None,
            report: wire::TargetReport {
                name: "Runner checkout".into(),
                path: "/runner".into(),
                commit: head,
                phase: wire::TargetPhase::Current,
                auto_submit_at_ms: None,
            },
        }],
    };
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, Some(view));
    let output = frame(&mut app, egui::vec2(1440.0, 1200.0), vec![]);
    let message = crate::tr!("Commit {} lokal und bei der Factory", "a".repeat(40));
    let colors: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == message => {
                Some(text.galley.job.sections[0].format.color)
            }
            _ => None,
        })
        .collect();
    assert_eq!(colors, vec![GREEN, GREEN]);
}

#[test]
fn live_cli_is_a_persisted_highlighted_toggle_at_the_right_header_edge() {
    for size in [egui::vec2(820.0, 720.0), egui::vec2(1440.0, 1000.0)] {
        let (mut app, _) = project_fixture();
        let output = frame(&mut app, size, vec![]);
        let ctx = app.backend.context().clone();
        let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(id)).unwrap());
        let toggle = rect("test-sync-cli-toggle");
        let header = rect("test-page-header");
        let integrator = rect("test-header-integrator");
        assert!(header.contains_rect(toggle));
        assert!(toggle.left() >= integrator.right());
        assert!(header.right() - toggle.right() < 32.0);
        assert!(!shows(&output, crate::tr!("Live-CLI")));
        frame(&mut app, size, crate::tests::click_events(toggle.center()));
        assert!(app.settings.sync_live_cli);
        assert!(app.settings_dirty);
        let active = frame(&mut app, size, vec![egui::Event::PointerGone]);
        assert!(shows(
            &active,
            crate::tr!("Warte auf Ausgabe der Sync-Prozesse.")
        ));
        assert!(active.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.rect == toggle
                && rect.fill == ctx.style().visuals.selection.bg_fill)));
        let saved = serde_json::to_string(&app.settings).unwrap();
        let restored: crate::persistence::Settings = serde_json::from_str(&saved).unwrap();
        assert!(restored.sync_live_cli);
        frame(&mut app, size, crate::tests::click_events(toggle.center()));
        assert!(!app.settings.sync_live_cli);
    }
}
