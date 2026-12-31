use super::*;

fn failed_release(app: &App) -> Release {
    Release {
        id: RequestId::new(),
        project: app.settings.project.unwrap(),
        runner: app.snapshot.as_ref().unwrap().runners[0].id,
        tag: Some("v1.2.3".into()),
        status: Status::Failed,
        cancel_requested: false,
        started_unix_ms: 0,
        finished_unix_ms: Some(1_000),
        script: "script".into(),
        checkout_commit: None,
        checkout_dirty: None,
        attributes: Default::default(),
    }
}

#[test]
fn failed_release_fix_button_is_right_aligned_and_loads_log_without_opening_output() {
    let mut app = crate::tests::fixture();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .extend([
            CAPABILITY.into(),
            factory_protocol::directs::CAPABILITY.into(),
        ]);
    let mut release = failed_release(&app);
    release.tag =
        Some("v1.2.3-with-a-long-release-title-that-must-not-overlap-the-agent-button".into());
    let title = release.tag.clone().unwrap();
    let project = release.project;
    let id = release.id;
    app.releases.overviews.insert(
        project,
        Overview {
            history: vec![release],
            ..Default::default()
        },
    );
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let draw = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(520.0, 400.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    design::icon_button(ui, egui_phosphor::regular::PLUS, "Header reference", None);
                    show(ui, app);
                });
            },
        )
    };
    let output = draw(&mut app, vec![]);
    let action = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == egui_phosphor::regular::ROBOT => {
                Some(
                    text.galley
                        .mesh_bounds
                        .translate(text.pos.to_vec2())
                        .center(),
                )
            }
            _ => None,
        })
        .expect("Failed release must offer an agent action");
    let button_rect = |label| {
        ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(("test-icon-button", label))))
            .unwrap()
    };
    let repair_rect = button_rect(crate::tr!("Release im Chat reparieren"));
    let header_rect = button_rect("Header reference");
    assert_eq!(repair_rect.size(), header_rect.size());
    assert_eq!(
        repair_rect.size(),
        egui::Vec2::splat(design::ICON_BUTTON_SIZE)
    );
    let button_fill = |rect: egui::Rect| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(shape) if shape.rect == rect => Some(shape.fill),
                _ => None,
            })
            .expect("Standard button must paint its surface")
    };
    assert_eq!(button_fill(repair_rect), button_fill(header_rect));
    let title_rect = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == title => {
                Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
            }
            _ => None,
        })
        .expect("Release title must remain visible");
    assert!(
        title_rect.right() <= repair_rect.left(),
        "{title_rect:?} overlaps {repair_rect:?}"
    );
    assert!(action.x > 450.0, "{action:?}");
    assert!(
        app.releases.pending.is_empty(),
        "Rendering must not fetch logs"
    );
    draw(&mut app, crate::tests::click_events(action));
    assert!(
        app.releases.output.is_none(),
        "Fix action must not open the log dialog"
    );
    assert_eq!(app.releases.pending.len(), 1);
    assert!(app
        .releases
        .pending
        .values()
        .any(|op| *op == Operation::FixChat(project, id)));
    assert!(
        app.settings.pending.is_empty(),
        "No chat before the log arrives"
    );
    for status in [Status::Running, Status::Succeeded, Status::Cancelled] {
        app.releases.overviews.get_mut(&project).unwrap().history[0].status = status;
        let output = draw(&mut app, vec![]);
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == egui_phosphor::regular::ROBOT)));
    }
}

#[test]
fn fix_chat_requires_matching_failed_release_and_includes_full_log() {
    for valid in [false, true] {
        let mut app = crate::tests::fixture();
        let release = failed_release(&app);
        let project = release.project;
        app.releases
            .pending
            .insert(42, Operation::FixChat(project, release.id));
        let log = format!("{}\nlast failure\n```", "compiler detail\n".repeat(1_000));
        let result = if valid {
            Ok(json!(Detail {
                release,
                log: log.clone()
            }))
        } else {
            Ok(json!({"error":"missing log"}))
        };
        assert!(response(&mut app, 42, &result));
        assert!(app.releases.pending.is_empty());
        assert_eq!(app.settings.pending.len(), usize::from(valid));
        if valid {
            let request = &app.settings.pending[0];
            assert_eq!(request.path, "/v1/directs");
            assert_eq!(request.body["project_id"], json!(project));
            let prompt = &app.settings.pending_chat_prompts[&request.id];
            assert!(prompt.ends_with(&log));
            assert!(prompt.contains("Regressionstests"));
            assert!(prompt.contains("Kein Release, Deployment, Push oder Ändern von Tags."));
        }
    }
}

#[test]
fn completed_release_duration_is_visible_in_list_and_output() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    app.settings.page = Page::Releases;
    let id = RequestId::new();
    let release = Release {
        tag: Some("v1.2.3".into()),
        id,
        project,
        runner: app.snapshot.as_ref().unwrap().runners[0].id,
        status: Status::Succeeded,
        cancel_requested: false,
        started_unix_ms: 10_000,
        finished_unix_ms: Some(75_000),
        script: "test-script".into(),
        checkout_commit: None,
        checkout_dirty: None,
        attributes: Default::default(),
    };
    app.releases.overviews.insert(
        project,
        Overview {
            history: vec![release.clone()],
            ..Default::default()
        },
    );
    app.releases.details.insert(
        (project, id),
        Detail {
            release,
            log: "done".into(),
        },
    );
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let has_duration = |output: &egui::FullOutput| {
        output.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Dauer: 1 min 5 s")
    })
    };
    let list = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
    });
    assert!(has_duration(&list));
    app.releases
        .overviews
        .get_mut(&project)
        .unwrap()
        .history
        .clear();
    app.releases.output = Some((project, id));
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
        show_dialog(ctx, &mut app);
    });
    let detail = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
        show_dialog(ctx, &mut app);
    });
    assert!(
        has_duration(&detail),
        "output={:?}, labels={:?}",
        app.releases.output,
        detail
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(&text.galley.job.text),
                _ => None,
            })
            .collect::<Vec<_>>()
    );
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
            next_before: None,
            validations: vec![],
            handoffs: vec![],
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
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(ui, app));
                show_dialog(ctx, app);
            },
        )
    };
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
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.stroke == egui::Stroke::new(1.0_f32, color.gamma_multiply(0.8)) =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("Release card must have a status-colored frame")
    };
    let card = card_rect(&list, BLUE);
    let previous_card = card_rect(&list, GREEN);
    assert_eq!(card.x_range(), previous_card.x_range());
    assert!(card.bottom() < previous_card.top());
    let has_fill = |output: &egui::FullOutput, color| {
        output.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Rect(rect) if rect.rect == card && rect.fill == color)
    })
    };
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
            egui::Shape::Rect(rect)
                if rect.fill == crate::design::pill_fill(BLUE)
                    && rect.rect.y_range().contains(runner.center().y) =>
            {
                Some(rect.rect)
            }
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
    draw(
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(app.releases.output.is_none());
    let list = draw(&mut app, vec![]);
    assert!(text_position(&list, "v1.2.3").is_some());
    assert!(text_position(&list, "fixture output").is_none());
}
