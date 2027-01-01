#[test]
fn acceptance_history_is_a_purple_user_action_including_its_details() {
    let (mut app, _, _) = setup();
    let event = TaskHistoryEntry {
        sequence: 1,
        created_unix_ms: 1798067298000,
        message: "Warten auf Abnahme".into(),
        level: factory_protocol::TaskHistoryLevel::UserAction,
        log: Some("Acceptance details".into()),
        command_id: None,
        factory_order: None,
        review_rework: false,
        command_state: None,
    };
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            Row::Event(event.clone()).show(ui, &mut app, 0, None);
        });
    });
    let text = crate::tests::frame_text(&output);
    assert_eq!(
        text,
        vec![
            egui_phosphor::regular::USER,
            "Warten auf Abnahme",
            "Acceptance details"
        ]
    );
    for shape in &output.shapes {
        if let egui::Shape::Text(text) = &shape.shape {
            assert!(text
                .galley
                .job
                .sections
                .iter()
                .all(|section| section.format.color == crate::app::PURPLE));
        }
    }
    assert_eq!(
        crate::design::history_color(event.level, crate::app::PETROL),
        crate::app::PURPLE
    );
}
