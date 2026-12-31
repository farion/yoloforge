#[test]
fn stateless_reviews_replace_idle_stopped_controllers_without_releasing_the_stop() {
    // A previous review completed during a stop. Its retained control must not
    // reserve the project's shared reviewer for unrelated future Intents.
    for state in [
        PauseState::Requested,
        PauseState::HeldBeforeExecution,
        PauseState::InterruptUnverified,
        PauseState::SessionInterrupted,
        PauseState::Frozen,
        PauseState::ResumeRequested,
    ] {
        for prepared in [false, true] {
            assert_eq!(
                review_controller_action(prepared, false, false, Some(state)),
                ReviewControllerAction::Replace,
                "{state:?}"
            );
            // Never replace an active reviewer while its stop is still running.
            assert_eq!(
                review_controller_action(prepared, true, false, Some(state)),
                ReviewControllerAction::Wait,
                "{state:?}"
            );
        }
    }
    assert_eq!(
        review_controller_action(true, false, false, Some(PauseState::Released)),
        ReviewControllerAction::Reuse
    );
    assert_eq!(
        review_controller_action(true, true, false, Some(PauseState::Released)),
        ReviewControllerAction::Wait
    );
}
