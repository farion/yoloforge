use super::*;

#[test]
fn stateless_postgres_bridge_has_a_contiguous_plan_for_every_supported_entry() {
    for entry in 166..=189 {
        let actual=pending_steps(entry).map(|(from,_)|from).collect::<Vec<_>>();
        let expected=(entry..186).collect::<Vec<_>>();
        assert_eq!(actual,expected,"entry {entry}");
    }
    let source=include_str!("../../../src/store/bootstrap/bridge.rs");
    assert!(source.contains("if version == 186"));
    assert!(source.contains("if version == 187"));
    assert!(source.contains("if version == 188"));
    assert!(source.contains("version = CURRENT_SCHEMA"));
    for (_,sql) in STEPS {
        for forbidden in ["INSERT INTO commands","INSERT INTO tickets","UPDATE commands","UPDATE tickets",
            "DELETE FROM events","DELETE FROM requests","DROP TABLE history_"] {
            assert!(!sql.contains(forbidden),"{forbidden}");
        }
    }
}

#[test]
fn stateless_postgres_188_repairs_only_missing_attachment_relationships_without_rewriting_history() {
    let sql=include_str!("../../../postgres/188_history_attachments.sql");
    assert!(sql.contains("AND NOT EXISTS(SELECT 1 FROM information_schema.columns d"));
    assert!(sql.contains("d.column_name='data_digest'"));
    assert!(sql.contains("REFERENCES history_attachment_blobs(digest)"));
    assert!(sql.contains("history_attachment_single_copy"));
    assert!(sql.contains("factory_history_attachment_intern()"));
    assert!(sql.contains("factory_history_attachment_collect()"));
    for forbidden in ["UPDATE history_","DELETE FROM history_","INSERT INTO commands","INSERT INTO events",
        "DROP COLUMN data_value","clock_timestamp"] {
        assert!(!sql.contains(forbidden),"{forbidden}");
    }
}
