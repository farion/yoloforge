#[test]
fn stateless_claude_quota_drops_old_or_invalid_runner_samples() {
    use factory_protocol::provider_usage::ProviderUsage;
    let mut sample = ProviderUsage {
        checked_unix_ms: Some(100_000),
        ..Default::default()
    };
    assert!(runner_quota(Some(&sample), 100_000).is_some());
    assert!(runner_quota(Some(&sample), 100_000 + 300_000).is_some());
    assert!(runner_quota(
        Some(&sample),
        100_000 + factory_protocol::provider_usage::MAX_AGE_MS
    )
    .is_none());
    assert!(runner_quota(None, 100_000).is_none());
    sample.plan = Some("x".repeat(121));
    assert!(runner_quota(Some(&sample), 100_000).is_none());
}

#[test]
fn stateless_catalog_snapshot_preserves_revision_and_denies_revoked_credentials() {
    let wakes = crate::work_wakeup::Wakeups::default();
    let mut changes = wakes.models.subscribe();
    let before = *changes.borrow_and_update();
    let snapshot = catalog_snapshot(before, true, || {
        wakes.models.signal();
        Ok(true)
    })
    .unwrap();
    assert_eq!(snapshot.revision, before);
    assert!(snapshot.claude_enabled && snapshot.model_details);
    assert!(changes.has_changed().unwrap());
    assert!(matches!(
        catalog_snapshot(before, false, || panic!("revoked")),
        Err(StoreError::Forbidden(_))
    ));
}
