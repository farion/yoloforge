#[test]
fn model_reasoning_fields_are_side_by_side_in_factory_and_project_settings() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    let project = app.project().unwrap().id;
    app.models.projects.entry(project).or_default().value = Some(ProjectModelSettings {
        reasoning: Default::default(),
        revision: factory_core::Revision(1),
        roles: RoleModels::default(),
    });
    let ctx = app.backend.context().clone();
    for width in [760.0, 1100.0, 1700.0] {
        for (mut pane, section, scope) in [
            (
                ProjectSettings::factory(),
                ProjectSection::DefaultModels,
                "factory-models",
            ),
            (
                ProjectSettings::new(project),
                ProjectSection::Models,
                "project-models",
            ),
        ] {
            pane.selected = section;
            let _ = ctx.run(
                crate::tests::frame_input(egui::vec2(width, 1200.0), vec![]),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| pane.show(ui, &mut app, 1100.0));
                },
            );
            let mut ids: Vec<_> = [
                "orchestrator",
                "implementer",
                "reviewer",
                "supervisor",
                "memorizer",
                "merger",
            ]
            .into_iter()
            .map(|role| egui::Id::new((scope, role)))
            .collect();
            if scope == "factory-models" {
                ids.push(egui::Id::new("factory-default"));
            }
            let mut previous: Option<egui::Rect> = None;
            for id in ids {
                let (model, reasoning): (egui::Rect, egui::Rect) =
                    ctx.data_mut(|d| d.get_temp(id.with("test-fields")).unwrap());
                assert!(
                    (model.top() - reasoning.top()).abs() < 0.1,
                    "{width} {section:?}: {model:?} {reasoning:?}"
                );
                assert!((model.height() - reasoning.height()).abs() < 0.1);
                assert!((reasoning.left() - model.right() - 16.0).abs() < 0.1);
                assert!(
                    reasoning.right() < width,
                    "{width} {section:?}: {reasoning:?}"
                );
                if let Some(previous) = previous {
                    if id != egui::Id::new("factory-default") {
                        assert!(model.top() > previous.bottom(), "{previous:?} {model:?}");
                    }
                }
                previous = Some(model);
            }
        }
    }
}

#[test]
fn adjacent_model_and_reasoning_choices_select_and_normalize_preferences() {
    let ctx = egui::Context::default();
    let catalog = vec![ModelAccess {
        id: "provider".into(),
        name: "Provider".into(),
        models: vec!["first".into(), "second".into()],
        details: [
            (
                "first".into(),
                ModelDetails {
                    name: "First".into(),
                    variants: vec!["high".into()],
                },
            ),
            (
                "second".into(),
                ModelDetails {
                    name: "Second".into(),
                    variants: vec!["low".into()],
                },
            ),
        ]
        .into(),
        transports: Default::default(),
    }];
    let mut model = Some(ModelSelection {
        access_id: "provider".into(),
        model_id: "first".into(),
    });
    let mut reasoning = Reasoning::Inherit;
    let mut draw = |events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(800.0, 600.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    super::model_choices::model_reasoning_row(
                        ui,
                        "interactive-row",
                        "Model",
                        &catalog,
                        &mut model,
                        &mut reasoning,
                        None,
                        "Default",
                        None,
                    );
                });
            },
        )
    };
    let _ = draw(vec![]);
    for (hook, title) in [
        ("test-reasoning-choice", "high"),
        ("test-model-choice", "Second / Provider"),
    ] {
        let (id, _): (egui::Id, egui::Rect) =
            ctx.data_mut(|d| d.get_temp(egui::Id::new(hook)).unwrap());
        egui::Popup::open_id(&ctx, id.with("popup"));
        let _ = draw(vec![]);
        let output = draw(vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == title => {
                    Some(text.pos + text.galley.size() / 2.0)
                }
                _ => None,
            })
            .expect("choice is visible");
        for pressed in [true, false] {
            let _ = draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(
            !egui::Popup::is_id_open(&ctx, id.with("popup")),
            "choice was selected"
        );
    }
    drop(draw);
    assert_eq!(model.unwrap().model_id, "second");
    assert_eq!(reasoning, Reasoning::ModelDefault);
}
