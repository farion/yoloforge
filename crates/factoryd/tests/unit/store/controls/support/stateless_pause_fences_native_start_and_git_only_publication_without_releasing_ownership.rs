#[test]
fn stateless_pause_fences_native_start_and_git_only_publication_without_releasing_ownership() {
    assert!(!holds_execution(None));
    assert!(!holds_execution(Some(PauseState::Released)));
    for state in [
        PauseState::Requested,
        PauseState::HeldBeforeExecution,
        PauseState::InterruptUnverified,
        PauseState::SessionInterrupted,
        PauseState::Frozen,
        PauseState::ResumeRequested,
    ] {
        assert!(holds_execution(Some(state)));
    }
}
