use super::*;




#[test]
fn stateless_selected_compactions_use_only_one_indexed_latest_record_per_command() {
    assert!(LATEST_SELECTED.contains("unnest($1::text[])"));
    assert!(LATEST_SELECTED.contains("WHERE command_id=selected.command_id"));
    assert!(LATEST_SELECTED.contains("ORDER BY rowid DESC NULLS LAST,request_id DESC LIMIT 1"));
    assert!(!LATEST_SELECTED.contains("json"));
    assert!(!LATEST_SELECTED.contains("OFFSET"));
    let migration=include_str!("../../../../postgres/current/indexes.sql");
    assert!(migration.contains("compactions(command_id,rowid DESC NULLS LAST,request_id DESC)"));
}


// Compile-only without explicit database test permission.
