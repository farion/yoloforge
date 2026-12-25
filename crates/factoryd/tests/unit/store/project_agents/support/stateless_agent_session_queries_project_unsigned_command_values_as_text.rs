#[test]
fn stateless_agent_session_queries_project_unsigned_command_values_as_text() {
    // Command timestamps and ownership epochs are NUMERIC(20,0), not BIGINT.
    // Returning text lets the shared command decoder retain the full u64 range.
    assert!(SESSIONS.contains("created_ms::text AS created_ms"));
    assert!(NEXT_DELETION.contains("c.ownership_epoch::text AS ownership_epoch"));
}
