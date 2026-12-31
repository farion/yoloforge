#[test]
fn stateless_archive_cursor_uses_command_scoped_index_probes_including_empty_sessions() {
    for sql in [ROOT_ARCHIVE_LATEST, CHILD_ARCHIVE_LATEST] {
        assert!(sql.contains("FROM unnest($1::text[])"));
        assert!(sql.contains("CROSS JOIN LATERAL"));
        assert!(sql.contains("WHERE command_id=source.command_id"));
        assert!(sql.contains("ORDER BY sequence DESC LIMIT 1"));
        assert!(sql.contains("COALESCE(MAX(latest.sequence),0)"));
        assert!(!sql.contains("command_id=ANY"));
    }
    assert!(ROOT_ARCHIVE_LATEST.contains("child_session_id IS NULL"));
    assert!(CHILD_ARCHIVE_LATEST.contains("child_session_id=$2"));
    for sql in [ROOT_ARCHIVE_AFTER, ROOT_ARCHIVE_BEFORE] {
        assert!(sql.contains("FROM unnest($1::text[])"));
        assert!(sql.contains("WHERE command_id=source.command_id"));
        assert!(sql.contains("CROSS JOIN LATERAL"));
        assert_eq!(
            sql.matches("LIMIT 33").count(),
            2,
            "bound both each source and the combined page"
        );
        assert!(!sql.contains("command_id=ANY"));
    }
    let index = include_str!("../../../../../postgres/current/indexes.sql");
    assert!(
        index.contains("ON archive_messages(command_id,sequence) WHERE child_session_id IS NULL")
    );
}
