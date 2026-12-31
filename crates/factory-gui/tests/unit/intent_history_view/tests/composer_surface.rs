#[test]
fn intent_composer_shares_chat_surface_without_panel_background_or_divider() {
    fn check(shape: &egui::Shape, panel: egui::Rect) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    check(shape, panel);
                }
            }
            egui::Shape::Rect(rect)
                if (rect.rect.min - panel.min).length() < 1.0
                    && (rect.rect.max - panel.max).length() < 1.0 =>
            {
                assert_eq!(
                    rect.fill,
                    egui::Color32::TRANSPARENT,
                    "composer panel must not paint a background"
                );
                assert!(
                    rect.stroke.is_empty(),
                    "composer panel must not paint a border"
                );
            }
            egui::Shape::LineSegment { points, stroke }
                if (points[0].y - panel.top()).abs() < 1.0
                    && (points[1].y - panel.top()).abs() < 1.0
                    && (points[1].x - points[0].x).abs() >= panel.width() - 2.0 =>
            {
                assert!(stroke.is_empty(), "composer must not have a top divider");
            }
            _ => {}
        }
    }
    for size in [egui::vec2(800.0, 600.0), egui::vec2(1360.0, 900.0)] {
        for state in [TicketState::InProgress, TicketState::WaitingAcceptance] {
            let (mut app, _, _) = setup();
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = state;
            let ctx = app.backend.context().clone();
            for _ in 0..2 {
                let output = crate::tests::shell_frame(&mut app, size, vec![]);
                let panel = ctx
                    .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-composer-panel")))
                    .unwrap();
                assert!(panel.width() > 200.0 && panel.height() > 50.0);
                for shape in &output.shapes {
                    check(&shape.shape, panel);
                }
            }
        }
    }
}
