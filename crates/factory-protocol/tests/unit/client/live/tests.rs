use super::*;
#[test]
fn archive_frames_allow_the_native_batch_limit_and_its_envelope() {
    let event = FactoryEvent {
        sequence: 2,
        kind: "archive.updated".into(),
        aggregate_id: "command".into(),
        created_unix_ms: 1,
        payload: serde_json::json!({"archive":{"entries":[{"message":{
            "id":"large-native-output","type":"assistant","text":"x".repeat(8*1024*1024)
        }}]}}),
    };
    let bytes = format!(
        "id: 2\ndata: {}\n\n",
        serde_json::to_string(&event).unwrap()
    );
    assert!(bytes.len() < MAX_EVENT_FRAME_BYTES);
    assert!(bytes.len() > 2 * 1024 * 1024);
    assert_eq!(
        parse(bytes.trim_end().as_bytes(), 1).unwrap().unwrap().kind,
        "archive.updated"
    );
}
#[test]
fn frames_handle_split_crlf_unicode_heartbeats_and_invalid_replay() {
    let event = FactoryEvent {
        sequence: 2,
        kind: "test".into(),
        aggregate_id: "a".into(),
        created_unix_ms: 1,
        payload: serde_json::json!({"text":"Grüße"}),
    };
    let mut bytes = b": keepalive\r\n\r".to_vec();
    assert!(frame(&mut bytes).is_none());
    bytes.extend_from_slice(b"\n");
    assert!(parse(&frame(&mut bytes).unwrap(), 1).unwrap().is_none());
    bytes.extend_from_slice(
        format!(
            "id: 2\r\ndata: {}\r\n\r\n",
            serde_json::to_string(&event).unwrap()
        )
        .as_bytes(),
    );
    let value = frame(&mut bytes).unwrap();
    assert_eq!(parse(&value, 1).unwrap().unwrap().sequence, 2);
    assert!(parse(&value, 2).is_err());
    assert!(parse(b"id: 3\ndata: {}", 1).is_err());
}
