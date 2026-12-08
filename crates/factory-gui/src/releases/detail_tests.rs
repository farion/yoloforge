use super::*;

#[test]
fn running_release_shows_a_standard_pill_before_the_runner() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let runner = &app.snapshot.as_ref().unwrap().runners[0];
    let runner_name = runner.name.clone();
    let id = RequestId::new();
    let release = Release {
        tag: None,
        id,
        project,
        runner: runner.id,
        status: Status::Running,
        cancel_requested: false,
        started_unix_ms: 0,
        script: "test-script".into(),
        checkout_commit: None,
        checkout_dirty: None,
        attributes: [("RESUME_TAG".into(), json!("v1.2.3"))].into(),
    };
    app.releases.overviews.insert(
        project,
        Overview {
            validations:vec![],
            handoffs:vec![],
            runners: vec![],
            history: vec![release.clone()],
            busy: true,
        },
    );
    app.settings.page = Page::Releases;
    app.releases.details.insert(
        (project, id),
        Detail {
            release,
            log: "fixture output".into(),
        },
    );

    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let draw = |app: &mut App, events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| show(ui, app));
        show_dialog(ctx, app);
    });
    let text_position = |output: &egui::FullOutput, label: &str| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => Some(text.pos),
            _ => None,
        })
    };
    let list = draw(&mut app, vec![]);
    let title = text_position(&list, "v1.2.3").unwrap();
    let date = text_position(&list, &timestamp(0)).unwrap();
    assert!(title.y < date.y && title.x == date.x);
    assert!(text_position(&list, "fixture output").is_none());
    draw(&mut app, crate::tests::click_events(title + egui::vec2(4., 4.)));
    assert_eq!(app.releases.output, Some((project, id)));
    let output = draw(&mut app, vec![]);
    assert!(text_position(&output, "fixture output").is_some());
    let text_shapes = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) => Some(text),
        _ => None,
    });
    let runner = text_shapes
        .clone()
        .find(|text| text.galley.job.text == runner_name)
        .expect("Runner label");
    let runner = runner.galley.mesh_bounds.translate(runner.pos.to_vec2());
    let pill = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill == BLUE.gamma_multiply(0.15) => Some(rect.rect),
            _ => None,
        })
        .expect("The running status must have a standard blue pill background");
    let status = text_shapes
        .filter(|text| text.galley.job.text == crate::tr!("In Ausführung"))
        .find(|text| pill.contains(text.galley.mesh_bounds.center() + text.pos.to_vec2()))
        .expect("The pill must contain the running status");
    let status = status.galley.rect;
    assert!(
        pill.y_range().contains(runner.center().y) && pill.right() <= runner.left(),
        "pill {pill:?}, runner {runner:?}"
    );
    assert!(
        (pill.width() - status.width() - 34.0).abs() <= 1.0
            && (pill.height() - status.height() - 8.0).abs() <= 1.0,
        "pill {pill:?}, label {status:?}"
    );
    draw(&mut app, vec![egui::Event::Key {
        key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert!(app.releases.output.is_none());
    let list = draw(&mut app, vec![]);
    assert!(text_position(&list, "v1.2.3").is_some());
    assert!(text_position(&list, "fixture output").is_none());
}
