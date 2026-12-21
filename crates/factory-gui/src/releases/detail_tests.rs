use super::*;

#[test]
fn completed_release_duration_is_visible_in_list_and_output() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    app.settings.page = Page::Releases;
    let id = RequestId::new();
    let release = Release {
        tag: Some("v1.2.3".into()), id, project,
        runner: app.snapshot.as_ref().unwrap().runners[0].id,
        status: Status::Succeeded, cancel_requested: false,
        started_unix_ms: 10_000, finished_unix_ms: Some(75_000),
        script: "test-script".into(), checkout_commit: None, checkout_dirty: None,
        attributes: Default::default(),
    };
    app.releases.overviews.insert(project, Overview {
        history: vec![release.clone()], ..Default::default()
    });
    app.releases.details.insert((project, id), Detail { release, log: "done".into() });
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let has_duration = |output: &egui::FullOutput| output.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Dauer: 1 min 5 s")
    });
    let list = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
    });
    assert!(has_duration(&list));
    app.releases.overviews.get_mut(&project).unwrap().history.clear();
    app.releases.output = Some((project, id));
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
        show_dialog(ctx, &mut app);
    });
    let detail = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
        show_dialog(ctx, &mut app);
    });
    assert!(has_duration(&detail), "output={:?}, labels={:?}", app.releases.output,
        detail.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(&text.galley.job.text), _ => None
        }).collect::<Vec<_>>());
}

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
        finished_unix_ms: None,
        script: "test-script".into(),
        checkout_commit: None,
        checkout_dirty: None,
        attributes: [("RESUME_TAG".into(), json!("v1.2.3"))].into(),
    };
    let previous = Release {
        id: RequestId::new(),
        tag: Some("v1.2.2".into()),
        status: Status::Succeeded,
        ..release.clone()
    };
    app.releases.overviews.insert(
        project,
        Overview {
            next_before:None,
            validations:vec![],
            handoffs:vec![],
            runners: vec![],
            history: vec![release.clone(), previous],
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
    assert!(title.y < date.y);
    let card_rect = |output: &egui::FullOutput, color: egui::Color32| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.stroke == egui::Stroke::new(1.0_f32, color.gamma_multiply(0.8)) => Some(rect.rect),
            _ => None,
        }).expect("Release card must have a status-colored frame")
    };
    let card = card_rect(&list, BLUE);
    let previous_card = card_rect(&list, GREEN);
    assert_eq!(card.x_range(), previous_card.x_range());
    assert!(card.bottom() < previous_card.top());
    let has_fill = |output: &egui::FullOutput, color| output.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Rect(rect) if rect.rect == card && rect.fill == color)
    });
    assert!(has_fill(&list, design::tile_fill(design::FLOW_TASK_FILL)));
    assert!(text_position(&list, "fixture output").is_none());
    let padding = card.right_center() - egui::vec2(4.0, 0.0);
    let hover = draw(&mut app, vec![egui::Event::PointerMoved(padding)]);
    assert!(has_fill(&hover, design::HOVER_FILL));
    draw(&mut app, crate::tests::click_events(padding));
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
            egui::Shape::Rect(rect) if rect.fill == crate::design::pill_fill(BLUE)
                && rect.rect.y_range().contains(runner.center().y) => Some(rect.rect),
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
