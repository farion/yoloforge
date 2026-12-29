use super::*;

#[test]
fn stateless_postgres_bridge_has_a_contiguous_plan_for_every_supported_entry() {
    for entry in 166..=194 {
        let actual=pending_steps(entry).map(|(from,_)|from).collect::<Vec<_>>();
        let expected=(entry..186).collect::<Vec<_>>();
        assert_eq!(actual,expected,"entry {entry}");
    }
    let source=include_str!("../../../src/store/bootstrap/bridge.rs");
    assert!(source.contains("if version == 186"));
    assert!(source.contains("if version == 187"));
    assert!(source.contains("if version == 188"));
    assert!(source.contains("if version == 189"));
    assert!(source.contains("if version == 190"));
    assert!(source.contains("if version == 191"));
    assert!(source.contains("if version == 192"));
    assert!(source.contains("if version == 193"));
    assert!(source.contains("/current/model_reasoning.sql"));
    for (_,sql) in STEPS {
        for forbidden in ["INSERT INTO commands","INSERT INTO tickets","UPDATE commands","UPDATE tickets",
            "DELETE FROM events","DELETE FROM requests","DROP TABLE history_"] {
            assert!(!sql.contains(forbidden),"{forbidden}");
        }
    }
}

#[test]
fn stateless_postgres_193_converges_both_shipped_schema_variants() {
    let source=include_str!("../../../src/store/bootstrap/bridge.rs");
    let upgrade=source.split_once("if version == 193 {").unwrap().1
        .split_once("anyhow::ensure!").unwrap().0;
    let probe=upgrade.find("to_regclass(format('%I.factory_reasoning',current_schema()))").unwrap();
    let guard=upgrade.find("if !reasoning_installed {").unwrap();
    let reasoning=upgrade.find("/current/model_reasoning.sql").unwrap();
    let history=upgrade.find("structured_storage::migrate_event_replay_contracts(tx)?").unwrap();
    let purge=upgrade.find("/current/purge_events.sql").unwrap();
    let version=upgrade.find("version = 194").unwrap();
    assert!(probe<guard && guard<reasoning && reasoning<history && history<purge && purge<version);
    assert!(upgrade.contains("UPDATE factory_schema SET version=$1"));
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

#[test]
fn stateless_postgres_interrupt_history_upgrade_matches_the_generated_fresh_contract() {
    let fresh = include_str!("../../../postgres/current/history/history_interrupt_session.sql");
    let additive = include_str!("../../../postgres/event_replay_history/187_history_interrupt_session.sql");
    assert!(fresh.starts_with("CREATE TABLE history_interrupt_session ("));
    assert_eq!(fresh.split_once("CREATE FUNCTION").unwrap().0,
        additive.replace("CREATE TABLE IF NOT EXISTS", "CREATE TABLE"));
    for sql in [fresh, INTERRUPT_HISTORY] {
        assert!(sql.contains("REFERENCES requests(id) ON DELETE CASCADE"));
        assert!(sql.contains("history_kind='InterruptSession'"));
        assert!(sql.contains("request_id_value bytea"));
        assert!(sql.contains("command_id_value bytea"));
        assert!(sql.contains("history_interrupt_session_sources_valid()"));
    }
    assert!(INTERRUPT_HISTORY.contains("CREATE OR REPLACE FUNCTION factory_guard_event_sources()"));
    for forbidden in ["UPDATE commands", "DELETE FROM requests", "DROP TABLE", " jsonb", " json"] {
        assert!(!INTERRUPT_HISTORY.contains(forbidden));
    }
}
