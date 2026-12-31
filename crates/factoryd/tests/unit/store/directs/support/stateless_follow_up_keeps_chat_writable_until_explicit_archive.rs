#[test]
fn stateless_proposal_keys_preserve_independent_receipts_across_answers() {
    use factory_protocol::directs::follow_up_key;
    let mut receipts = std::collections::BTreeMap::new();
    for (answer, index) in [("a", 1), ("b", 2), ("a", 2), ("b", 0), ("a", 0), ("b", 1)] {
        let key = follow_up_key(answer, index, 3);
        assert!(valid_proposal_key(&key));
        assert!(receipts.insert(key, (answer, index)).is_none());
    }
    assert_eq!(receipts["a"], ("a", 2));
    assert_eq!(receipts["b#follow-up:1"], ("b", 1));
    assert!(valid_proposal_key(&follow_up_key(&"a".repeat(512), 0, 3)));
    assert!(!valid_proposal_key(&"a".repeat(513)));
}

#[test]
fn stateless_follow_up_keeps_chat_writable_until_explicit_archive() {
    let mut direct: Direct = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "project_id":ProjectId::new(), "state":"open",
        "created_unix_ms":1, "decision_pending":true, "preparation_failed":false
    }))
    .unwrap();
    for key in ["answer#follow-up:0", "answer", "other"] {
        validate_proposal(&direct, direct.project_id, Some(key), false).unwrap();
        assert_eq!(direct.state, DirectState::Open);
        assert!(direct.decision_pending);
    }
    direct.state = requested_archive_state(direct.state, true, false).unwrap();
    assert_eq!(direct.state, DirectState::Archived);
    assert!(validate_proposal(&direct, direct.project_id, Some("other"), false).is_err());
}
