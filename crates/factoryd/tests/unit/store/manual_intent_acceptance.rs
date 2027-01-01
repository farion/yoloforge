use super::*;

#[test]
fn manual_acceptance_requires_a_failed_integrator() {
    assert!(IntentAction::Accept.permitted_by(TicketState::MergerExhausted));
    assert!(!IntentAction::Accept.permitted_by(TicketState::IntegrationQueued));
    assert!(require_failed_merger(CommandState::Failed, Some("merger")).is_ok());
    for (state, role) in [
        (CommandState::Failed, Some("implementer")),
        (CommandState::Failed, None),
        (CommandState::Pending, Some("merger")),
        (CommandState::Accepted, Some("merger")),
        (CommandState::Succeeded, Some("merger")),
    ] {
        assert!(matches!(
            require_failed_merger(state, role),
            Err(StoreError::WorkState(_))
        ));
    }
}
