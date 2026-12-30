#[test]
fn stateless_review_recovery_retires_only_old_reviews_and_keeps_source_and_approval_gates() {
    let source = include_str!("../../../../../src/store/validation.rs");
    let recovery = source.split("fn recover_exhausted(").nth(1).unwrap().split("#[cfg(test)]").next().unwrap();
    assert!(recovery.contains("v.source_id=t.execution_command"));
    assert!(recovery.contains("v.rework_id IS NULL"));
    assert!(recovery.contains("m.held=1"));
    assert!(recovery.contains("retry_review(tx"));
    let retry = source.rsplit("fn retry_review(").next().unwrap()
        .split("pub(super) fn resume_after_clarification").next().unwrap();
    assert!(retry.contains("delivery::defer"));
    assert!(retry.contains("SET retired=1"));
    assert!(retry.contains("TicketState::ValidationReviewFailed"));
    assert_eq!(TicketState::ValidationReviewFailed.lifecycle(), TicketState::Validating);
    for text in [recovery, retry] {
        assert!(!text.contains("ValidationExhausted"));
        assert!(!text.contains("require_intent_attention"));
        assert!(!text.contains("enqueue_with"));
        assert!(!text.contains("validation.approved"));
        assert!(!text.contains("execution_command ="));
    }
    let start = source.rsplit("pub(super) fn start(").next().unwrap()
        .split("fn configure_review").next().unwrap();
    assert!(start.contains("m.stream_id=c.stream_id AND m.held=1"));
    assert!(start.contains("q.state IN ('pending','answer_queued','rejected')"));
    assert!(start.contains("v.source_id=c.id AND v.retired=0"));
}
