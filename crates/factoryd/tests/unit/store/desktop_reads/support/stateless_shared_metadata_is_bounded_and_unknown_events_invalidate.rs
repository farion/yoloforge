#[test]
fn stateless_shared_metadata_is_bounded_and_unknown_events_invalidate() {
    assert!(SHARED_VALIDATION_SQL.contains("LIMIT 257"));
    assert!(SHARED_VALIDATION_SQL.contains("count(*)>256"));
    assert!(SHARED_VALIDATION_SQL.contains("kind<>ALL"));
    for kind in [
        "ticket.updated",
        "ticket.created",
        "task.deleted",
        "project.sync",
        "project.updated",
        "device.enrolled",
        "device.created",
        "desktop.aggregates",
        "future.event",
    ] {
        assert!(
            !SHARED_STABLE_EVENTS.contains(&kind),
            "{kind} must invalidate shared metadata"
        );
    }
    let mut query = ViewQuery {
        shared_since: Some(10),
        view: "tasks".into(),
        ..Default::default()
    };
    assert_eq!(shared_cursor(&query, 11), None);
    query.project = Some(ProjectId::new());
    assert_eq!(shared_cursor(&query, 9), None);
    assert_eq!(shared_cursor(&query, 10), Some(10));
    query.project = None;
    query.view = "overview".into();
    assert_eq!(shared_cursor(&query, 11), Some(10));
    query.shared_since = None;
    assert_eq!(shared_cursor(&query, 11), None);
}
