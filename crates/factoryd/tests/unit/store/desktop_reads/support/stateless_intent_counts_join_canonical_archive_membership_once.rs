#[test]
fn stateless_intent_counts_join_canonical_archive_membership_once() {
    assert_eq!(
        INTENT_COUNTS_SQL.matches("JOIN archived_intents").count(),
        1
    );
    assert!(!INTENT_COUNTS_SQL.contains("EXISTS(SELECT 1 FROM archived_intents"));
    assert!(INTENT_COUNTS_SQL.contains("a.id IS NULL AND t.status<>'draft'"));
    assert!(INTENT_COUNTS_SQL.contains("a.id IS NULL AND t.status='draft'"));
    assert!(INTENT_COUNTS_SQL.contains("a.id IS NOT NULL"));
    assert!(INTENT_COUNTS_SQL.contains("hashtextextended(t.id,t.revision)"));
    assert!(INTENT_COUNTS_SQL.contains("JOIN active_projects"));
    assert!(INTENT_COUNTS_SQL.contains("deleted_intents"));
}
