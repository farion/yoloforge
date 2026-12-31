use super::*;

#[test]
fn location_routing_preserves_native_nuls_and_detects_real_location_changes() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let mut db = store.0.get().unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch("SET CONSTRAINTS ALL DEFERRED").unwrap();
    let command = RunnerCommand {
        id: CommandId::new(),
        stream_id: StreamId::new(),
        runner_id: RunnerId::new(),
        intent_key: None,
        ownership_epoch: 1,
        kind: CommandKind::RunAgent,
        state: CommandState::Succeeded,
        result: None,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
        created_unix_ms: 1,
    };
    super::command_storage::insert(&tx, &command).unwrap();
    for (index, (message, changed)) in [
        (serde_json::json!({"type":"assistant","content":[{"text":"U\u{0000}T\u{0000}F\u{0000}"}]}), false),
        (serde_json::json!({"type":"location-switched","previous":{"location":{"directory":"C:\\work"}},
            "location":{"directory":"C:\\work"},"note":"\u{0000}"}), false),
        (serde_json::json!({"type":"location-switched","previous":{"location":{"directory":"C:\\work"}},
            "location":{"directory":"C:\\other"},"note":"\u{0000}"}), true),
    ].into_iter().enumerate() {
        let raw = message.to_string();
        let id = format!("message-{index}");
        let seq = super::structured_storage::insert_archive_message(
            &tx, command.id, &id, "test", 1, 1, &message, raw.len(),
        ).unwrap();
        assert_eq!(session_location_changed(&tx, &command).unwrap(), changed);
        let retained = super::structured_storage::archive_messages_by_sequences(&tx, &[seq]).unwrap();
        assert_eq!(retained.get(&seq), Some(&message));
    }
}
