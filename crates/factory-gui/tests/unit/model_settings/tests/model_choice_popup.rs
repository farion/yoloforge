#[test]
fn model_choice_popup_fits_labels_has_one_tooltip_and_selects() {
    for screen_width in [320.0, 800.0, 1200.0] {
        for scale in [1.0, 2.0] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(scale);
            ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
            let title = "GPT-6 Astra Fast / OpenAI";
            let catalog = vec![ModelAccess {
                id: "openai".into(),
                name: "OpenAI".into(),
                models: vec![
                    "GPT-6 Astra Fast".into(),
                    if screen_width == 320.0 {
                        "Long model name ".repeat(20)
                    } else {
                        "GPT-6 Luna".into()
                    },
                ],
                details: Default::default(),
                transports: Default::default(),
            }];
            let screen =
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(screen_width, 700.0));
            let mut selected = None;
            let mut time = 0.0;
            let mut draw = |events| {
                time += 0.1;
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        time: Some(time),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            // Exercise horizontal constraint near the right screen edge too.
                            ui.horizontal(|ui| {
                                ui.add_space(screen_width - 200.0);
                                super::model_choices::choice_with_width(
                                    ui,
                                    "model-popup-test",
                                    &catalog,
                                    &mut selected,
                                    "Default",
                                    None,
                                    170.0,
                                );
                            });
                        });
                    },
                )
            };
            let _ = draw(vec![]);
            let (id, button) = ctx
                .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-model-choice")))
                .unwrap();
            assert!((button.width() - 170.0).abs() < 1.0);
            egui::Popup::open_id(&ctx, id.with("popup"));
            let _ = draw(vec![]);
            let output = draw(vec![]);
            let popup = ctx.memory(|m| m.area_rect(id.with("popup"))).unwrap();
            assert!(screen.contains_rect(popup), "{popup:?} {screen:?}");
            assert!(popup.width() > button.width() + 50.0, "{popup:?}");
            if screen_width > 320.0 {
                assert!(
                    popup.width() < screen_width / 2.0,
                    "menu should fit its content: {popup:?}"
                );
            }
            let row_text = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == title => Some(text),
                    _ => None,
                })
                .expect("model row must be rendered");
            assert!(
                !row_text.galley.elided,
                "ordinary model names must be fully readable"
            );
            let hover = row_text.pos + row_text.galley.size() / 2.0;
            let _ = draw(vec![egui::Event::PointerMoved(hover)]);
            let _ = draw(vec![]);
            let output = draw(vec![]);
            fn count_title(shape: &egui::Shape, title: &str) -> usize {
                match shape {
                    egui::Shape::Text(text) => usize::from(text.galley.job.text == title),
                    egui::Shape::Vec(shapes) => shapes.iter().map(|s| count_title(s, title)).sum(),
                    _ => 0,
                }
            }
            assert_eq!(
                output
                    .shapes
                    .iter()
                    .map(|s| count_title(&s.shape, title))
                    .sum::<usize>(),
                2,
                "one model row plus exactly one full-text tooltip"
            );
            for pressed in [true, false] {
                let _ = draw(vec![
                    egui::Event::PointerMoved(hover),
                    egui::Event::PointerButton {
                        pos: hover,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            drop(draw);
            assert_eq!(
                selected,
                Some(ModelSelection {
                    access_id: "openai".into(),
                    model_id: "GPT-6 Astra Fast".into(),
                }),
                "screen={screen_width}, scale={scale}, hover={hover:?}, popup={popup:?}"
            );
            assert!(!egui::Popup::is_id_open(&ctx, id.with("popup")));
        }
    }
}
