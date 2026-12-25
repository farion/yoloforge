#[test]
fn stateless_decisions_are_background_only_and_revision_checked_before_publish() {
    let reads=include_str!("../../../../src/store/directs.rs").split("pub(super) fn completed_decisions(").nth(1).unwrap()
        .split("pub(super) fn evaluate_decisions(").next().unwrap();
    assert!(reads.contains("FROM direct_decision_cache"));
    assert!(!reads.contains("DECISION_FACTS_SQL"));
    let worker=include_str!("../../../../src/store/direct_decisions.rs").split("#[cfg(test)]").next().unwrap();
    assert!(worker.find("tx.commit()?;\n        // The expensive").unwrap()<worker.find("self.0.try_write()").unwrap());
    assert!(worker.contains("LIMIT 16"));
    assert!(worker.contains("WHERE command_id=$1 AND revision=$2"));
    assert!(worker.contains("if old!=next"));
    let migration=include_str!("../../../../postgres/174_direct_decision_work.sql");
    for table in ["archive_messages","command_progress","commands","directs"] {
        assert!(migration.contains(&format!("ON {table}")));
    }
}
