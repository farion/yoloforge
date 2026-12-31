#[test]
fn infrastructure_tooltip_icon_and_name_have_separate_ink_bounds_from_the_first_frame() {
    for scale in [1.0, 1.5, 2.0] {
        for width in [240.0, 600.0] {
            for title in [
                "Laptop",
                "Runner mit einem langen Namen für einen schmalen Infrastruktur-Tooltip",
            ] {
                let app = live_fixture();
                let mut node = workers(&app, None, false, now_ms()).columns[0].1.remove(0);
                node.title = title.into();
                node.problems.clear();
                let ctx = app.backend.context().clone();
                for frame in 0..2 {
                    let mut input = crate::tests::frame_input(Vec2::new(width, 600.0), vec![]);
                    input
                        .viewports
                        .get_mut(&egui::ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(scale);
                    let output = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| problem_tooltip(ui, &node));
                    });
                    let text_bounds = |text: &str| {
                        output
                            .shapes
                            .iter()
                            .find_map(|shape| match &shape.shape {
                                egui::Shape::Text(label) if label.galley.text() == text => {
                                    Some(label.galley.mesh_bounds.translate(label.pos.to_vec2()))
                                }
                                _ => None,
                            })
                            .unwrap_or_else(|| panic!("Missing {text:?}"))
                    };
                    let icon = text_bounds(node.icon);
                    let name = text_bounds(title);
                    let problems = text_bounds(crate::tr!("Probleme: keine"));
                    assert!(
                        name.left() >= icon.right() + 6.0,
                        "scale {scale}, width {width}, frame {frame}: icon {icon:?}, name {name:?}"
                    );
                    assert!(
                        problems.top() > icon.bottom().max(name.bottom()),
                        "Problems must remain below the whole heading"
                    );
                    assert!(name.right()<=width-8.0,
                        "scale {scale}, width {width}, frame {frame}: name {name:?}, content {:?} must wrap within the available width",ctx.content_rect());
                }
            }
        }
    }
}
