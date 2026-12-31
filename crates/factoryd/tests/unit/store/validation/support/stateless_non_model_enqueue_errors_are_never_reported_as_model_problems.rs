#[test]
fn stateless_non_model_enqueue_errors_are_never_reported_as_model_problems() {
    assert_eq!(enqueue_error_state(false), TicketState::ValidationBlocked);
    assert_eq!(enqueue_error_state(true), TicketState::ValidationTokenLimit);
    for token_limit in [false, true] {
        assert_eq!(enqueue_error_state(token_limit).pill_status(), "error");
    }
}
