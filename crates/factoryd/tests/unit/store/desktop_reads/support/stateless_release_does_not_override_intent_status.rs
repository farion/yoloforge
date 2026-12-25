#[test]
fn stateless_release_does_not_override_intent_status() {
    // Both clients receive the actual lifecycle, including queue/recovery
    // actions. A private release checkout cannot gate an Intent's workspace.
    assert!(ROW_SQL.contains("t.status,"));
    assert!(!ROW_SQL.contains("project_releases"));
    assert!(!ROW_SQL.contains("release_active"));
}
