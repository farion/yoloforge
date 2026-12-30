#[test]
fn stateless_queued_rework_survives_review_policy_changes_until_dispatch() {
    let source = include_str!("../../../../../src/store/validation.rs");
    let resolve = source.split_once("pub(super) fn resolve(").unwrap().1
        .split_once("pub(super) fn start(").unwrap().0;
    assert!(resolve.split_once("if !current_review(&reviewer)").unwrap().1
        .contains("TicketState::ReworkQueued"));
    let dispatch = source.split_once("pub(super) fn dispatch(").unwrap().1;
    assert!(dispatch.contains("t.execution_command=v.source_id"));
    assert!(dispatch.contains("v.followup IS NOT NULL AND t.status='rework_queued'"));
    assert!(dispatch.contains("followup = followup"));
    assert!(dispatch.contains("Some(previous.id)"));
    assert!(!dispatch.contains("current_review("));
    assert!(!dispatch.contains("retry_review("));
}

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
