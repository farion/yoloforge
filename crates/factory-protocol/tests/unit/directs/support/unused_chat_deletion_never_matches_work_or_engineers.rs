#[test]
fn unused_chat_deletion_never_matches_work_or_engineers() {
    let empty: Direct = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "project_id":ProjectId::new(), "state":"open",
        "created_unix_ms":1, "stream_id":null, "selection":null,
        "root_command_id":null, "current_command_id":null, "preparation_failed":false
    }))
    .unwrap();
    assert!(empty.is_unused());
    for (field, value) in [
        ("release_agent", serde_json::json!(true)),
        ("state", serde_json::json!("archived")),
        ("state", serde_json::json!("archiving")),
        ("stream_id", serde_json::json!(StreamId::new())),
        ("root_command_id", serde_json::json!(CommandId::new())),
        ("current_command_id", serde_json::json!(CommandId::new())),
        (
            "selection",
            serde_json::json!({"runner_id":RunnerId::new(),"model":null,"optional_mcps":null}),
        ),
        ("queue_wait", serde_json::json!({"kind":"admission"})),
        ("decision_pending", serde_json::json!(true)),
        ("preparation_failed", serde_json::json!(true)),
    ] {
        let mut wire = serde_json::to_value(&empty).unwrap();
        wire[field] = value;
        assert!(
            !serde_json::from_value::<Direct>(wire).unwrap().is_unused(),
            "{field}"
        );
    }
    let legacy = serde_json::json!({"request_id":RequestId::new()});
    let delete: DeleteDirect = serde_json::from_value(legacy.clone()).unwrap();
    assert!(!delete.only_if_empty);
    assert_eq!(
        serde_json::to_value(delete).unwrap(),
        legacy,
        "preserve receipt fingerprints"
    );
}
