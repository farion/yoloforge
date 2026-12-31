#[test]
fn stateless_supervisor_postprocessing_cannot_spawn_or_control_other_jobs() {
    for action in [
        SupervisorAction::Continue,
        SupervisorAction::Compact,
        SupervisorAction::Terminate,
        SupervisorAction::Reallocate,
    ] {
        assert!(!postprocessing_action(action));
    }
    assert!(postprocessing_action(SupervisorAction::Wait));
    assert!(postprocessing_action(SupervisorAction::Close));
}
