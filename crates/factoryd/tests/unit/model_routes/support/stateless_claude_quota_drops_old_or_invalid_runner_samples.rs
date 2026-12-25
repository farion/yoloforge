#[test]
fn stateless_claude_quota_drops_old_or_invalid_runner_samples() {
    use factory_protocol::provider_usage::ProviderUsage;
    let mut sample = ProviderUsage { checked_unix_ms: Some(100_000), ..Default::default() };
    assert!(runner_quota(Some(&sample), 100_000).is_some());
    assert!(runner_quota(Some(&sample), 100_000 + 300_000).is_some());
    assert!(runner_quota(Some(&sample), 100_000 + factory_protocol::provider_usage::MAX_AGE_MS).is_none());
    assert!(runner_quota(None, 100_000).is_none());
    sample.plan = Some("x".repeat(121));
    assert!(runner_quota(Some(&sample), 100_000).is_none());
}
