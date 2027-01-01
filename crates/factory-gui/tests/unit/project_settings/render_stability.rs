use super::*;

#[test]
fn settings_text_and_geometry_stay_still_across_idle_frames_and_resizes() {
    for (factory, loaded) in [(true, false), (true, true), (false, true)] {
        let mut app = crate::tests::fixture();
        if loaded {
            crate::model_settings::seed(&mut app, true);
        }
        let ctx = app.backend.context().clone();
        let project = app.settings.project.unwrap();
        let mut dialog = if factory {
            Dialog::FactorySettings
        } else {
            Dialog::project_settings(project)
        };
        let modal_id = if factory {
            egui::Id::new("factory-settings-dialog")
        } else {
            egui::Id::new(("factory-project-settings", Some(project)))
        };
        app.factory_settings = Some(ProjectSettings::factory());
        let mut time = 0.0;
        // Keep the dialog and context alive across DPI changes, like moving
        // an open settings window between monitors.
        for scale in [1.0, 1.1, 1.25, 4.0 / 3.0, 1.5, 1.75, 2.0] {
            ctx.set_pixels_per_point(scale);
            for &section in if factory {
                &ProjectSection::FACTORY
            } else {
                &ProjectSection::ALL
            } {
                if let Dialog::ProjectSettings(settings) = &mut dialog {
                    settings.selected = section;
                } else {
                    app.factory_settings.as_mut().unwrap().selected = section;
                }
                for size in [
                    egui::vec2(820.0, 560.0),
                    egui::vec2(1360.0, 900.0),
                    egui::vec2(821.0, 561.0),
                    egui::vec2(1280.0, 720.0) / scale,
                ] {
                    let mut previous = None;
                    for frame in 0..26 {
                        let mut input = crate::tests::frame_input(size, vec![]);
                        time += 1.0;
                        input.time = Some(time);
                        let output = ctx.run(input, |ctx| {
                            assert!(!dialog.show(ctx, &mut app));
                        });
                        assert_eq!(output.pixels_per_point, scale);
                        let bounds = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
                        let text: Vec<_> = output
                            .shapes
                            .iter()
                            .filter_map(|shape| match &shape.shape {
                                egui::Shape::Text(text) => Some((
                                    text.galley.job.text.clone(),
                                    text.pos,
                                    text.galley.rect,
                                    shape.clip_rect,
                                )),
                                _ => None,
                            })
                            .collect();
                        assert!(!text.is_empty() || frame == 0);
                        let primitives = ctx.tessellate(
                            output
                                .shapes
                                .into_iter()
                                .filter(|shape| matches!(shape.shape, egui::Shape::Text(_)))
                                .collect(),
                            output.pixels_per_point,
                        );
                        let meshes: Vec<_> = primitives
                            .into_iter()
                            .map(|primitive| {
                                let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive
                                else {
                                    panic!("text must tessellate to a mesh");
                                };
                                (primitive.clip_rect, mesh)
                            })
                            .collect();
                        let current = (bounds, text, meshes);
                        if frame >= 10 {
                            let description = format!(
                                "factory={factory}, loaded={loaded}, scale={scale}, \
                                 section={section:?}, size={size:?}, idle frame={frame}"
                            );
                            assert!(previous.as_ref().unwrap() == &current, "{description}");
                        }
                        previous = Some(current);
                    }
                }
            }
        }
    }
}

#[test]
fn settings_navigation_keeps_its_width_and_scrolls_to_the_last_section() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        ctx.set_pixels_per_point(scale);
        let mut dialog = Dialog::FactorySettings;
        let mut time = 0.0;
        let mut render = |events| {
            time += 1.0;
            let mut input = crate::tests::frame_input(egui::vec2(820.0, 560.0), events);
            input.time = Some(time);
            ctx.run(input, |ctx| {
                assert!(!dialog.show(ctx, &mut app));
            })
        };
        for _ in 0..10 {
            render(vec![]);
        }
        let (_, nav, pane) = ctx
            .data_mut(|d| {
                d.get_temp::<(f32, egui::Rect, egui::Rect)>(egui::Id::new("test-settings-geometry"))
            })
            .unwrap();
        // 27% of the dialog content, clamped to 215..245 pt. A scrollbar
        // belongs inside that budget, rather than widening the navigation.
        assert!((nav.width() - 215.0).abs() <= 1.0 / scale, "{nav:?}");
        assert!(pane.left() > nav.right());
        let language = || {
            ctx.data_mut(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new((
                    "test-project-section",
                    ProjectSection::Language.title(),
                )))
            })
            .unwrap()
        };
        let before = language();
        assert!(before.bottom() > nav.bottom(), "{before:?} {nav:?}");
        render(vec![
            egui::Event::PointerMoved(nav.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -500.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        for _ in 0..10 {
            render(vec![]);
        }
        let after = language();
        assert!(after.top() < before.top(), "{before:?} {after:?}");
        assert!(
            nav.expand(1.0 / scale).contains_rect(after),
            "{nav:?} {after:?}"
        );
        render(crate::tests::click_events(after.center()));
        drop(render);
        assert_eq!(
            app.factory_settings.as_ref().unwrap().selected,
            ProjectSection::Language
        );
        assert!(app.settings.pending.is_empty());
    }
}
