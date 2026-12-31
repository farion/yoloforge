#[test]
fn stateless_chat_session_list_reads_numeric_timestamps_through_the_unsigned_text_decoder() {
    // commands.created_ms is NUMERIC(20,0), not BIGINT. A direct integer
    // Row::get fails even for ordinary timestamps; casting to BIGINT would
    // instead reject the upper half of the stored unsigned range.
    let schema = include_str!("../../../../../postgres/current/core.sql");
    let commands = schema
        .split_once("CREATE TABLE commands(")
        .unwrap()
        .1
        .split_once(");")
        .unwrap()
        .0;
    assert!(commands.contains("created_ms numeric(20,0) NOT NULL"));
    assert!(SESSION_LIST_SQL.contains("c.created_ms::text AS created_ms"));
    assert!(!SESSION_LIST_SQL.contains("created_ms::bigint"));
    assert!(SESSION_LIST_SQL.contains("s.project_id=$1"));
    assert!(SESSION_LIST_SQL.contains("c.rowid<$2"));
    assert!(SESSION_LIST_SQL.contains("ORDER BY c.rowid DESC LIMIT 26"));
}
