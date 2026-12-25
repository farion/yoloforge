#[test]
fn stateless_follow_up_keeps_chat_writable_until_explicit_archive() {
    let mut direct: Direct = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "project_id":ProjectId::new(), "state":"open",
        "created_unix_ms":1, "decision_pending":true, "preparation_failed":false
    })).unwrap();
    for _ in 0..2 {
        complete_follow_up(&mut direct);
        assert_eq!(direct.state, DirectState::Open);
        assert!(!direct.decision_pending);
    }
    direct.state = requested_archive_state(direct.state, true, false).unwrap();
    assert_eq!(direct.state, DirectState::Archived);
}
