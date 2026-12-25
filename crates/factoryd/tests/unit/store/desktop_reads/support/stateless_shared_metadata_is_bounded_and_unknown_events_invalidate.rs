#[test]
fn stateless_shared_metadata_is_bounded_and_unknown_events_invalidate() {
    assert!(SHARED_VALIDATION_SQL.contains("LIMIT 257"));
    assert!(SHARED_VALIDATION_SQL.contains("count(*)>256"));
    assert!(SHARED_VALIDATION_SQL.contains("kind<>ALL"));
    for kind in ["ticket.updated","ticket.created","task.deleted","project.sync","project.updated",
        "device.enrolled","device.created","desktop.aggregates","future.event"] {
        assert!(!SHARED_STABLE_EVENTS.contains(&kind),"{kind} must invalidate shared metadata");
    }
    let route=include_str!("../../../../../src/lib.rs");
    assert!(route.contains("if query.shared_boot!=Some(app.boot_id) {query.shared_since=None;}"));
}
