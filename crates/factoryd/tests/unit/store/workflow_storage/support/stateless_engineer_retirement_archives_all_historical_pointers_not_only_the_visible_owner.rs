#[test]
fn stateless_engineer_retirement_archives_all_historical_pointers_not_only_the_visible_owner() {
    let sql = include_str!("../../../../../postgres/161_retire_engineer.sql");
    assert!(sql.contains("UPDATE directs SET state='archived' WHERE release_agent"));
    assert!(!sql.contains("release_agents"), "superseded Engineer records are retired too");
}
