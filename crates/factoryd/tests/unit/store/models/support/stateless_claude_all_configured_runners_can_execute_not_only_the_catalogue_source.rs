#[test]
fn stateless_claude_all_configured_runners_can_execute_not_only_the_catalogue_source() {
    assert!(claude_runner_available(true, true, true));
    assert!(!claude_runner_available(false, true, true));
    assert!(!claude_runner_available(true, false, true));
    assert!(!claude_runner_available(true, true, false));
}
