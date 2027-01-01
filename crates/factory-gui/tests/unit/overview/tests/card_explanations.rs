#[test]
fn overview_omits_repeated_status_and_its_spacing_but_keeps_additional_information() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let s = app.snapshot.as_ref().unwrap();
    let mut tile = card(s, &s.tickets[0]);
    let status = tile.status(s).into_owned();
    let detail = "Zusätzliche Information zum nächsten Arbeitsschritt.";
    let mut heights = Vec::new();
    for explanation in ["", status.as_str(), detail] {
        tile.explanation = explanation.to_owned();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let width = 300.0;
                let height = card_height(ui, s, &tile, width);
                heights.push(height);
                let rect = Rect::from_min_size(ui.cursor().min, egui::vec2(width, height));
                draw_card(ui, s, &tile, &[], rect, width, None, None, false, 0);
            });
        });
        let count = |value: &str| {
            output.shapes.iter().filter(|entry| {
                matches!(&entry.shape, egui::Shape::Text(text) if text.galley.text() == value)
            }).count()
        };
        assert_eq!(count(&status), 1, "Status nur einmal anzeigen");
        assert_eq!(count(detail), usize::from(explanation == detail));
    }
    assert_eq!(heights[0], heights[1]);
    assert!(heights[2] > heights[1]);
    assert_eq!(
        design::card_explanation("Wartet auf Start", " Wartet  auf\nStart "),
        None
    );
    assert_eq!(
        design::card_explanation("Bereit", "Bereit: Laptop offline"),
        Some("Bereit: Laptop offline")
    );
}
