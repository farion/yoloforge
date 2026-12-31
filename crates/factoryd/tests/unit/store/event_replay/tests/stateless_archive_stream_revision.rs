#[test]
fn stateless_archive_stream_revision_uses_the_existing_normalized_contract() {
    assert_eq!(
        super::event_variant("archive.updated", &serde_json::json!(7)).unwrap(),
        "Revision"
    );
    assert!(super::event_variant("archive.updated",&serde_json::json!({"messages":[]})).is_err(),
        "Archive events must reference the native archive, not duplicate its bodies in event storage");
}

#[test]
fn stateless_subagent_archive_notifications_use_the_committed_history_transport() {
    let payload = serde_json::to_value(Revision(1)).unwrap();
    assert_eq!(
        super::event_variant("archive.subagents", &payload).unwrap(),
        "Revision"
    );
    for invalid in [serde_json::json!(-1), serde_json::json!({"sessions":[]})] {
        assert!(super::event_variant("archive.subagents", &invalid).is_err());
    }
}
