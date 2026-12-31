#[test]
fn agent_card_wraps_description_and_keeps_cleanup_errors_visible() {
    use factory_protocol::project_agents::CleanupStatus;

    let ctx = egui::Context::default();
    let role = ROLES[0];
    let mut view = View {
        data: Some(ProjectAgents::default()),
        ..Default::default()
    };
    let render = |view: &View, width| {
        let mut card = egui::Rect::NOTHING;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                card = show_card(ui, width, role, view, true).rect;
            });
        });
        let last_line = view
            .data
            .as_ref()
            .and_then(|data| data.cleanup.get(role.0))
            .and_then(|cleanup| cleanup.error.as_deref())
            .unwrap_or_else(|| (role.3)());
        let text_bottom = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == last_line => {
                    Some(text.pos.y + text.galley.rect.bottom())
                }
                _ => None,
            })
            .expect("last text block is visible");
        assert!((card.bottom() - text_bottom - f32::from(design::FLOW_CARD_INSET)).abs() <= 1.0);
        card.height()
    };

    let wide = render(&view, 420.0);
    let narrow = render(&view, 210.0);
    // Allow only the new pill row and the list card's 4 pt row spacing above it.
    assert!(wide < 80.0 + design::FLOW_PILL_HEIGHT + 4.0 && narrow > wide);

    view.data.as_mut().unwrap().cleanup.insert(
        role.0.into(),
        CleanupStatus {
            pending: 2,
            error: Some("HTTP 503".into()),
        },
    );
    assert!(render(&view, 210.0) > narrow);
}
