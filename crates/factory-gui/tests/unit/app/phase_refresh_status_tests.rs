use super::*;

#[test]
fn phase_refresh_clears_reconnecting_status_without_stale_snapshot_regression() {
    let mut app = crate::tests::fixture();
    let snapshot = app.fixture_without_questions();
    let ticket = &mut snapshot.tickets[0];
    ticket.status = TicketState::ExecutionReconnecting;
    ticket.state_changed_unix_ms = 1;
    let mut running = ticket.clone();
    running.status = TicketState::InProgress;
    running.revision.0 += 1;
    running.state_changed_unix_ms = 200;
    let source = snapshot.commands[0].clone();
    app.view_intent_run(running.id, Some(source.id));
    app.indexed_contexts.insert(running.id);
    let stale = app.snapshot.as_ref().unwrap().as_ref().clone();
    let refresh = |ticket: &factory_core::Ticket| {
        Event::IntentPhaseRefresh(
            running.id,
            Ok(Box::new(desktop_reads::IntentContext {
                workspaces: Default::default(),
                integration_pending: false,
                intent: desktop_reads::IntentRow::from_ticket(ticket),
                commands: vec![source.clone()],
                streams: vec![],
                questions: vec![],
                next_before: None,
                problem: None,
                runner_offline: false,
                integration: None,
                review_outcomes: Default::default(),
            })),
        )
    };
    app.backend.emit_for_test(refresh(&running));
    app.receive();
    let assert_running = |app: &App| {
        let current = app
            .snapshot
            .as_ref()
            .unwrap()
            .tickets
            .iter()
            .find(|ticket| ticket.id == running.id)
            .unwrap();
        assert_eq!(current.status, TicketState::InProgress);
        assert_eq!(current.status.pill_status(), "working");
        assert_eq!(current.revision, running.revision);
        assert_eq!(current.state_changed_unix_ms, 200);
    };
    assert_running(&app);
    app.backend.emit_for_test(refresh(&stale.tickets[0]));
    app.receive();
    assert_running(&app);
    app.backend.emit_for_test(Event::Snapshot(Ok(stale)));
    app.receive();
    assert_running(&app);
}
