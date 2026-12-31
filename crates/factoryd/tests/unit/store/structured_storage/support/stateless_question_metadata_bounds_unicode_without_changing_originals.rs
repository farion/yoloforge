#[test]
fn stateless_question_metadata_bounds_unicode_without_changing_originals() {
    let original = "🔧".repeat(321);
    let preview = metadata_preview(&original, 320);
    assert_eq!(preview.chars().count(), 320);
    assert!(preview.ends_with('…'));
    assert_eq!(metadata_preview("short", 320), "short");
    assert_eq!(original.chars().count(), 321);
}

#[test]
fn stateless_purge_metadata_deduplicates_command_and_followup_inputs() {
    let value = serde_json::json!({"agent_spec":{"images":[{"data":"abc"}]},"followup":{"files":[{"data":"abc"},{"data":""}]},"prompt":"text"});
    let meta = events::extract_event_meta("command.updated", &value);
    assert_eq!(
        meta.input_hashes,
        BTreeSet::from([
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".into(),
        ])
    );
    let empty = serde_json::json!({"data":"abc"});
    assert!(events::extract_event_meta("command.updated", &empty)
        .input_hashes
        .is_empty());
}
