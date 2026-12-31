#[test]
fn stateless_engineer_cleanup_uses_original_checkout_receipt_for_existing_jobs() {
    assert!(NEXT_DELETION.contains("queued.id=j.execution_id"));
    assert!(NEXT_DELETION.contains("root_agent.command_id=j.root_id"));
    assert!(NEXT_DELETION.contains(
        "c.id=CASE WHEN root_agent.role='release-agent' THEN j.root_id ELSE j.execution_id END"
    ));
    assert!(NEXT_DELETION.contains("c.runner_id=queued.runner_id"));
    assert!(NEXT_DELETION.starts_with("SELECT j.root_id,c.id,c.ownership_epoch::text"));
}
