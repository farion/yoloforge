#[test]
fn stateless_waiting_turn_releases_only_an_accepted_continuation() {
    for deferred in [false, true] {
        for native_pending in [false, true] {
            for question_open in [false, true] {
                assert_eq!(
                    waiting_turn_can_settle(deferred, native_pending, question_open),
                    deferred && !native_pending && !question_open
                );
            }
        }
    }
}
