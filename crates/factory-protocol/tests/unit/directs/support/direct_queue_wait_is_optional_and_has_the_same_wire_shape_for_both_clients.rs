#[test]
fn direct_queue_wait_is_optional_and_has_the_same_wire_shape_for_both_clients() {
    let legacy = serde_json::json!({
        "id":CommandId::new(),"project_id":ProjectId::new(),"state":"open","created_unix_ms":1,
        "stream_id":null,"selection":null,"root_command_id":null,"current_command_id":null,
        "preparation_failed":false
    });
    let mut direct: Direct = serde_json::from_value(legacy).unwrap();
    assert!(direct.queue_wait.is_none());
    assert!(serde_json::to_value(&direct)
        .unwrap()
        .get("queue_wait")
        .is_none());
    for (wait, wire) in [
        (
            DirectQueueWait::Publication,
            serde_json::json!({"kind":"publication"}),
        ),
        (
            DirectQueueWait::Admission,
            serde_json::json!({"kind":"admission"}),
        ),
        (
            DirectQueueWait::CurrentTurn,
            serde_json::json!({"kind":"current_turn"}),
        ),
        (
            DirectQueueWait::Paused,
            serde_json::json!({"kind":"paused"}),
        ),
        (
            DirectQueueWait::Retry("fetch failed".into()),
            serde_json::json!({"kind":"retry","detail":"fetch failed"}),
        ),
    ] {
        direct.queue_wait = Some(wait.clone());
        let value = serde_json::to_value(&direct).unwrap();
        assert_eq!(value["queue_wait"], wire);
        assert_eq!(
            serde_json::from_value::<Direct>(value).unwrap().queue_wait,
            Some(wait)
        );
    }
}
