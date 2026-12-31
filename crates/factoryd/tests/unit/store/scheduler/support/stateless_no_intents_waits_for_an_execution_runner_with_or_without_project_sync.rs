#[test]
fn stateless_no_intents_waits_for_an_execution_runner_with_or_without_project_sync() {
    assert_eq!(
        assignment_blocker(None, false, false).0,
        TicketState::WaitingRunner
    );
    let sync = factory_protocol::project_sync::State {
        head: Some("a".repeat(40)),
        ..Default::default()
    };
    assert_eq!(
        assignment_blocker(Some(&sync), false, false).0,
        TicketState::WaitingRunner
    );
    assert_eq!(
        assignment_blocker(Some(&sync), true, false).0,
        TicketState::WaitingSynchronization
    );
}
