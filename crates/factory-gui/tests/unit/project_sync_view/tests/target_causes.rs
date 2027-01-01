#[test]
fn target_errors_are_visible_during_wait_and_offline_keeps_only_last_report() {
    let (mut app, project) = project_fixture();
    app.fixture_snapshot_mut()
        .server_capabilities
        .push(wire::TARGETS_CAPABILITY.into());
    let error = "git fetch: connection reset by peer";
    let desktop = RequestId::new();
    let now = crate::overview::now_ms();
    app.sync_details = Details {
        project: Some(project),
        generation: app.backend.generation,
        boot: Some(app.snapshot.as_ref().unwrap().boot_id),
        targets: Some(wire::TargetPage {
            entries: vec![wire::LocalTarget {
                desktop,
                name: "Desktop".into(),
                path: "/checkout".into(),
                commit: Some("b".repeat(40)),
                phase: wire::TargetPhase::Waiting,
                seen_ms: now,
                auto_submit_at_ms: None,
                operating_system: Some("Linux".into()),
                connected: Some(true),
                error: Some(error.into()),
            }],
            next: None,
            comparison: None,
        }),
        ..Default::default()
    };
    let size = egui::vec2(1440.0, 1200.0);
    let output = frame(&mut app, size, vec![]);
    assert!(shows(&output, error));
    let target = &mut app.sync_details.targets.as_mut().unwrap().entries[0];
    target.connected = Some(false);
    target.phase = wire::TargetPhase::Syncing;
    let output = frame(&mut app, size, vec![]);
    assert!(shows(&output, crate::tr!("Offline")));
    assert!(shows(
        &output,
        &crate::tr!("Zuletzt gemeldeter Fehler: {}", error)
    ));
    assert!(shows(
        &output,
        &crate::tr!("Letzte Git-Meldung: {}", crate::model::timestamp(now))
    ));
}
