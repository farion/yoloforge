#[test]
fn working_waiting_and_error_cards_paint_at_their_click_target_during_animation() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context();
    let snapshot = app.snapshot.as_ref().unwrap();
    let mut ticket = snapshot.tickets[0].clone();
    let base = Rect::from_min_size(egui::pos2(32.0, 32.0), design::FLOW_CARD_SIZE);
    for status in [
        TicketState::InProgress,
        TicketState::ImplementationNeedsReply,
        TicketState::HandoffBlocked,
    ] {
        ticket.status = status;
        let mut tile = card(snapshot, &ticket);
        tile.working = status == TicketState::InProgress;
        // Cancel the ticket-specific phase offset to sample the old motion peaks.
        let period = match status {
            TicketState::InProgress => 2800,
            TicketState::ImplementationNeedsReply => 6700,
            _ => 2900,
        };
        let clock = period - ticket.id.0.as_u128() as u64 % period + 300;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let response = draw_card(
                    ui,
                    snapshot,
                    &tile,
                    &[],
                    base,
                    base.width(),
                    None,
                    None,
                    true,
                    clock,
                );
                assert_eq!(response.rect, base);
            });
        });
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(r) if r.rect == base && r.fill == design::tile_fill(design::FLOW_TASK_FILL))),
            "{status:?} card must be painted at its click target");
    }
}
