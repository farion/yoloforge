#[test]
fn stateless_release_return_recovers_completed_history_without_replaying_deployment() {
    let pending = pending_query();
    assert!(pending.contains("r.runner_id=$1"));
    assert!(pending.contains("r.status='succeeded'"));
    assert!(pending.contains("r.status='failed' AND r.checkout_dirty IS NOT NULL"));
    assert!(pending.contains(
        "result.release_id IS NULL OR result.error IS NOT NULL OR NOT result.tags_returned"
    ));
    assert!(pending.contains("result.retry_after_ms"));
    assert!(!pending.contains("registration"));
    assert!(!pending.contains("started_ms>"));
    assert!(!pending.contains("active=1"));
    assert!(pending.contains(RETURNABLE) && deadline_query().contains(RETURNABLE));
    assert!(deadline_query().contains("min(result.retry_after_ms)"));
    assert!(deadline_query().contains("result.retry_after_ms>$2"));
    assert!(require_descendant(true).is_ok());
    assert!(require_descendant(false).is_err());
    let oid = "a".repeat(40);
    assert!(
        !needs_integration(&oid, &oid),
        "Unchanged release checkouts must not enqueue validation or integration"
    );
    assert!(
        needs_integration(&oid, &"b".repeat(40)),
        "The generated version commit must enter the regular integration pipeline"
    );
    assert!(
        require_same_result(&oid, &oid).is_ok(),
        "A lost response must replay the same receipt"
    );
    assert!(
        matches!(
            require_same_result(&oid, &"b".repeat(40)),
            Err(StoreError::RequestConflict)
        ),
        "A release cannot be rebound to a second result after admission"
    );
    let schema = include_str!("../../../../../postgres/current/release_returns.sql");
    assert!(schema.contains("PRIMARY KEY REFERENCES project_releases"));
    assert!(schema.contains("UNIQUE REFERENCES project_integrations"));
    for duplicate in ["oid text", "status text", "project_id text"] {
        assert!(!schema.contains(duplicate));
    }
}

#[test]
fn stateless_release_retry_deadline_never_republishes_an_unchanged_failure() {
    assert_eq!(retry_after(true, 1234), i64::MAX as u64);
    assert_eq!(retry_after(false, 1234), 61_234);
    assert!(
        deadline_query().contains("result.retry_after_ms<9223372036854775807"),
        "A known local blocker waits for inputs, not an idle timer"
    );
    assert!(failure_changed(None, "tag conflict"));
    assert!(!failure_changed(Some("tag conflict"), "tag conflict"));
    assert!(failure_changed(Some("tag conflict"), "remote unavailable"));
    // Error state is durable across restarts, not guessed from a bounded log.
    let migration = include_str!("../../../../../postgres/179_release_tag_error.sql");
    assert!(migration.contains("project_release_returns ADD COLUMN tag_error text"));
    assert_eq!(failure_target(None), Some(FailureTarget::Release(None)));
    assert_eq!(
        failure_target(Some((Some("conflict".into()), false, None))),
        Some(FailureTarget::Release(Some("conflict".into())))
    );
    assert_eq!(
        failure_target(Some((None, false, None))),
        Some(FailureTarget::Tags(None))
    );
    assert_eq!(
        failure_target(Some((None, false, Some("rejected".into())))),
        Some(FailureTarget::Tags(Some("rejected".into())))
    );
    assert_eq!(
        failure_target(Some((None, true, None))),
        None,
        "An already returned release cannot be reopened"
    );
}
