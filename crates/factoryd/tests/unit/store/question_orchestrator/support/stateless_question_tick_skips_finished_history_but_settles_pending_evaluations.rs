#[test]
fn stateless_question_tick_skips_finished_history_but_settles_pending_evaluations() {
    for state in [
        QuestionState::Pending,
        QuestionState::AnswerQueued,
        QuestionState::Answered,
        QuestionState::Unknown,
        QuestionState::Rejected,
    ] {
        assert_eq!(needs_tick(state, None), state == QuestionState::Pending);
        assert!(needs_tick(state, Some("pending")));
        for outcome in [
            "human: approval required",
            "discarded: permission no longer pending",
            "answer queued",
        ] {
            assert!(!needs_tick(state, Some(outcome)));
        }
    }
}
