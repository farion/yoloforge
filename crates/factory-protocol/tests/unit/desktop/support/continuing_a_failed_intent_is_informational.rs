#[test]
fn continuing_a_failed_intent_is_informational() {
    assert_eq!(
        task_routing_level(INTENT_CONTINUED_AFTER_FAILURE_NOTE),
        TaskHistoryLevel::Info
    );
    assert_eq!(
        task_routing_level("Fortsetzung fehlgeschlagen"),
        TaskHistoryLevel::Error
    );
}
