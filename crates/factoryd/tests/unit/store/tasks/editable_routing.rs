use super::*;

#[test]
fn routing_does_not_make_unassigned_input_read_only() {
    for status in [
        TicketState::Draft,
        TicketState::Backlog,
        TicketState::Ready,
        TicketState::DispatchPreparing,
        TicketState::Dispatching,
        TicketState::DispatchRetry,
    ] {
        assert!(editable_before_assignment(status, None, None));
        assert!(!editable_before_assignment(
            status,
            Some(CommandId::new()),
            None
        ));
        assert!(!editable_before_assignment(
            status,
            None,
            Some(CommandId::new())
        ));
    }
    assert!(!editable_before_assignment(
        TicketState::InProgress,
        None,
        None
    ));
}
