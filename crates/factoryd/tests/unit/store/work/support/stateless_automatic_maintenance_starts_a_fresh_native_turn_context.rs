#[test]
fn stateless_automatic_maintenance_starts_a_fresh_native_turn_context() {
    assert!(scoped_merger_prompt(&format!(
        "{PROJECT_MERGER_PREFIX}{}",
        "a".repeat(40)
    )));
    assert!(scoped_merger_prompt(&format!(
        "{PERSONAL_MERGER_PREFIX}1 base source"
    )));
    assert!(!scoped_merger_prompt(
        "Continue an interactive Merger conversation"
    ));
}
