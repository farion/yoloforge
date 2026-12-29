#[test]
fn transcript_horizontal_overflow_is_reachable_and_survives_resize() {
    let ctx = egui::Context::default();
    let draw = |width: f32, delta: egui::Vec2| {
        let mut geometry = None;
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 420.0))),
            events: vec![
                egui::Event::PointerMoved(egui::pos2(150.0, 150.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point, delta, modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let scroll = transcript_scroll_area().id_salt("overflow-regression")
                    .animated(false).scroll_source(egui::scroll_area::ScrollSource {
                        drag: false, ..Default::default()
                    }).show(ui, |ui| {
                        let start = ui.next_widget_position();
                        // Model an intrinsically wide native document row.
                        ui.allocate_space(egui::vec2(1800.0, 900.0));
                        start
                    });
                geometry = Some((scroll.state.offset, scroll.inner, scroll.inner_rect, scroll.content_size));
            });
        });
        geometry.unwrap()
    };
    for width in [820.0, 480.0] {
        for _ in 0..3 { draw(width, egui::Vec2::ZERO); }
        let (before, _, pane, content) = draw(width, egui::Vec2::ZERO);
        assert!(content.x > pane.width());
        draw(width, egui::vec2(-240.0, 0.0));
        for _ in 0..20 { draw(width, egui::Vec2::ZERO); }
        let (after, start, _, _) = draw(width, egui::Vec2::ZERO);
        assert!(after.x > before.x + 100.0, "Horizontal wheel must move the document");
        assert!(start.x < pane.left() - 100.0);
        assert_eq!(after.y, before.y, "Horizontal scrolling must not move vertically");
        draw(width, egui::vec2(10000.0, 0.0));
        for _ in 0..20 { draw(width, egui::Vec2::ZERO); }
        let (left, start, pane, _) = draw(width, egui::Vec2::ZERO);
        assert_eq!(left.x, 0.0);
        assert!((start.x - pane.left()).abs() < 1.0, "The original left edge stays reachable");
    }
    draw(480.0, egui::vec2(-240.0, -180.0));
    for _ in 0..20 { draw(480.0, egui::Vec2::ZERO); }
    let (offset, _, _, _) = draw(480.0, egui::Vec2::ZERO);
    assert!(offset.x > 100.0 && offset.y > 100.0, "Both axes must remain usable");
    for _ in 0..3 { draw(2200.0, egui::Vec2::ZERO); }
    let (offset, start, pane, content) = draw(2200.0, egui::Vec2::ZERO);
    assert!(content.x <= pane.width());
    assert_eq!(offset.x, 0.0, "Widening the window clears an obsolete horizontal offset");
    assert!((start.x - pane.left()).abs() < 1.0);
}
