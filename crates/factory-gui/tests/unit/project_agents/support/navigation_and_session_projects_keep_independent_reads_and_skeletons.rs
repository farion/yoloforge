#[test]
fn navigation_and_session_projects_keep_independent_reads_and_skeletons() {
    let mut app = crate::tests::fixture();
    let first = app.settings.project.unwrap();
    let second = ProjectId::new();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, project| {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| refresh(app, ui, project));
        });
    };
    let request = app.next_request;
    for _ in 0..6 {
        draw(&mut app, first);
        draw(&mut app, second);
    }
    assert_eq!(
        app.next_request,
        request + 2,
        "one read per project, not per frame"
    );
    let data = serde_json::to_value(ProjectAgents::default()).unwrap();
    assert!(
        response(&mut app, request, &Ok(data.clone())),
        "inactive response is retained"
    );
    assert!(response(&mut app, request + 1, &Ok(data)));
    for _ in 0..6 {
        for project in [first, second] {
            draw(&mut app, project);
            assert!(
                app.agents.data.is_some(),
                "returning to a loaded project needs no skeleton"
            );
            assert!(app.agents.pending.is_none());
            assert_eq!(app.agents.project, Some(project));
        }
    }
    assert_eq!(
        app.next_request,
        request + 2,
        "switching scopes must not restart polling"
    );
    draw(&mut app, first);
    app.agents.refresh = Some(Instant::now());
    draw(&mut app, first);
    draw(&mut app, second);
    assert!(response(
        &mut app,
        request + 2,
        &Err(Failure {
            message: "HTTP 503".into(),
            uncertain: false,
        })
    ));
    draw(&mut app, first);
    assert!(
        app.agents.data.is_some(),
        "background failure preserves the loaded cards"
    );
    assert_eq!(app.agents.error.as_deref(), Some("HTTP 503"));
    app.server.push_str("/other");
    draw(&mut app, first);
    assert!(
        app.agents.cached.is_empty(),
        "never reuse another server's project data"
    );
    assert!(app.agents.data.is_none());
    assert!(!response(
        &mut app,
        request + 1,
        &Ok(serde_json::Value::Null)
    ));
}
