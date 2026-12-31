#[test]
fn stateless_engineer_history_is_project_scoped_without_copying_or_discarding_legacy_messages() {
    assert!(ENGINEER_ARCHIVE_SOURCES.contains("owner.project_id=s.project_id"));
    assert!(ENGINEER_ARCHIVE_SOURCES.contains("requested.command_id=$1"));
    assert!(ENGINEER_ARCHIVE_SOURCES.contains("=d.root_command_id"));
    assert!(ENGINEER_ARCHIVE_SOURCES.contains("a.role='release-agent'"));
    assert!(ENGINEER_ARCHIVE_SOURCES.contains("project_agent_session_deletions"));
    assert!(ENGINEER_ARCHIVE_SOURCES.ends_with("UNION SELECT $1"));
    for destructive in ["INSERT", "DELETE", "UPDATE"] {
        assert!(!ENGINEER_ARCHIVE_SOURCES.contains(destructive));
    }
}
