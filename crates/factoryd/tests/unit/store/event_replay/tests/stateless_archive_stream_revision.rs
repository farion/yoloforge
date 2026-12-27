#[test]
fn stateless_archive_stream_revision_uses_the_existing_normalized_contract() {
    assert_eq!(super::event_variant("archive.updated",&serde_json::json!(7)).unwrap(),"Revision");
    assert!(super::event_variant("archive.updated",&serde_json::json!({"messages":[]})).is_err(),
        "Archive events must reference the native archive, not duplicate its bodies in event storage");
}
