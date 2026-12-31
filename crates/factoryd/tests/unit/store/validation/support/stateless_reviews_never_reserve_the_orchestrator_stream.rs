#[test]
fn stateless_reviews_never_reserve_the_orchestrator_stream() {
    for prepared in [false, true] {
        for busy in [false, true] {
            assert_eq!(
                review_controller_action(prepared, busy, true, None),
                ReviewControllerAction::Replace
            );
        }
    }
    assert_eq!(
        review_controller_action(true, false, false, None),
        ReviewControllerAction::Reuse
    );
    assert_eq!(
        review_controller_action(true, true, false, None),
        ReviewControllerAction::Wait
    );
    assert_eq!(
        review_controller_action(false, true, false, None),
        ReviewControllerAction::Wait
    );
    assert_eq!(
        review_controller_action(false, false, false, None),
        ReviewControllerAction::Replace
    );
}
