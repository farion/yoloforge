#[test]
fn stateless_native_result_grace_is_durable_and_automatic() {
    assert_eq!(retry_after_ms(Some("execution_idle"), 100), 30_100);
    assert_eq!(retry_after_ms(Some("opencode_unavailable"), 100), 5_100);
    assert_eq!(
        retry_after_ms(Some("claude_agent_unconfigured"), 100),
        60_100
    );
    assert_eq!(retry_after_ms(None, 100), 0);
    assert_eq!(retry_after_ms(Some("execution_idle"), u64::MAX), u64::MAX);
    assert!(!blocker_requires_input("execution_idle"));
}
