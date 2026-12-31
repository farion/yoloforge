use super::*;

#[test]
fn structured_tooltip_keeps_original_text_and_skips_empty_sections() {
    let info = InfoTooltip::new("Title", "**literal**, <data>\nsecond line")
        .section("Details", "first\n\nlast")
        .section("Empty", " ");
    assert_eq!(
        info.plain_text(),
        "Title\n**literal**, <data>\nsecond line\n\nDetails\nfirst\n\nlast"
    );
}

#[test]
fn structured_tooltip_wraps_and_separates_sections_on_small_screens() {
    for width in [240.0, 900.0] {
        let ctx = egui::Context::default();
        let info = InfoTooltip::new(
            "Title",
            "A longer description that should wrap on a narrow screen.",
        )
        .section("Details", "Body")
        .section("Status", "Ready");
        let mut rows = Vec::new();
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(width, 600.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    info.ui(ui);
                    assert!(ui.min_rect().right() <= width);
                });
            },
        );
        // Inspect the actual laid-out labels rather than an independent sizing formula.
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| info.ui(ui));
        });
        for shape in output.shapes {
            if let egui::Shape::Text(text) = shape.shape {
                rows.push((text.galley.text().to_owned(), text.pos.y));
            }
        }
        let y = |label: &str| rows.iter().find(|(text, _)| text == label).unwrap().1;
        assert!(y("Details") > y("Title") + 8.0);
        assert!(y("Status") > y("Body") + 8.0);
    }
}
