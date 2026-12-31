#[test]
fn sync_tile_has_one_tooltip_per_label() {
    let title = "Runner with a long descriptive name that exceeds the tile width";
    let subtitle = "192.0.2.1 · /home/runner/projects/a-very-long-project-checkout-path";
    let commit = "0123456789abcdef0123456789abcdef01234567";
    for width in [360.0, 1200.0] {
        for expected in [title, subtitle, commit] {
            let ctx = egui::Context::default();
            crate::app::configure_style(&ctx);
            let mut draw = |events| {
                ctx.run(
                    crate::tests::frame_input(egui::vec2(width, 300.0), events),
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            super::sync_status_tile(
                                ui,
                                super::SyncTile {
                                    title,
                                    subtitle: Some(subtitle),
                                    status: "Synchron",
                                    icon: egui_phosphor::regular::CHECK_CIRCLE,
                                    color: crate::app::GREEN,
                                    working: false,
                                    clickable: true,
                                    commit: Some(commit),
                                    distance: None,
                                },
                                |_| {},
                            );
                        });
                    },
                )
            };
            for _ in 0..3 {
                let _ = draw(vec![]);
            }
            let output = draw(vec![]);
            let displayed = if expected == commit {
                "01234567…"
            } else {
                expected
            };
            let target = output
                .shapes
                .iter()
                .find_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        if text.galley.job.text == displayed {
                            let rect = text.galley.rect.translate(text.pos.to_vec2());
                            return Some(rect.intersect(shape.clip_rect).center());
                        }
                    }
                    None
                })
                .expect("Sync tile label must be visible");
            let baseline = output
                .shapes
                .iter()
                .filter(|shape| {
                    matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.job.text == expected)
                })
                .count();
            let text = crate::tests::hover_frame_text(&ctx, target, &mut draw);
            assert_eq!(
                text.iter().filter(|text| text.as_str() == expected).count(),
                baseline + 1,
                "Exactly one complete tooltip for {expected}, width={width}: {text:?}"
            );
        }
    }
}
