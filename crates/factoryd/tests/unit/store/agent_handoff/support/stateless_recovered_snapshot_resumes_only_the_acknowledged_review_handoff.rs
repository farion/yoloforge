#[test]
fn stateless_recovered_snapshot_resumes_only_the_acknowledged_review_handoff() {
    for status in [
        TicketState::ValidationQueued,
        TicketState::ValidationFinalizing,
    ] {
        assert!(recovered_handoff_ready(
            status,
            CommandState::Succeeded,
            true,
            true
        ));
    }
    for status in [
        TicketState::ManualHeld,
        TicketState::InProgress,
        TicketState::Done,
        TicketState::Cancelled,
    ] {
        assert!(!recovered_handoff_ready(
            status,
            CommandState::Succeeded,
            true,
            true
        ));
    }
    for state in [
        CommandState::Pending,
        CommandState::Accepted,
        CommandState::Failed,
    ] {
        assert!(!recovered_handoff_ready(
            TicketState::ValidationFinalizing,
            state,
            true,
            true
        ));
    }
    assert!(!recovered_handoff_ready(
        TicketState::ValidationFinalizing,
        CommandState::Succeeded,
        false,
        true
    ));
    assert!(!recovered_handoff_ready(
        TicketState::ValidationFinalizing,
        CommandState::Succeeded,
        true,
        false
    ));
}
