#[test]
fn agent_loading_is_initial_only_and_background_refresh_keeps_the_cards() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 720.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(app, ui));
            },
        )
    };
    let request = app.next_request;
    let output = draw(&mut app);
    assert_eq!(app.next_request, request + 1);
    assert_eq!(
        output
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape,
        egui::Shape::Rect(r) if r.rect.height() == 96.0))
            .count(),
        8
    );
    draw(&mut app);
    assert_eq!(
        app.next_request,
        request + 1,
        "initial read is not duplicated"
    );
    let data = serde_json::to_value(ProjectAgents::default()).unwrap();
    assert!(response(&mut app, request, &Ok(data)));
    for frame in 0..6 {
        if frame == 3 {
            app.agents.refresh = Some(Instant::now());
        }
        let output = draw(&mut app);
        assert!(output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text() == "Orchestrator")));
    }
    assert_eq!(
        app.next_request,
        request + 2,
        "one background read, not one per frame"
    );
    response(
        &mut app,
        request + 1,
        &Err(Failure {
            message: "HTTP 503".into(),
            uncertain: false,
        }),
    );
    let output = draw(&mut app);
    assert!(output.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text() == "Orchestrator")));
}
