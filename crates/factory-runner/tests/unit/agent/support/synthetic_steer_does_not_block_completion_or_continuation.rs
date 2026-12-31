#[test]
fn synthetic_steer_does_not_block_completion_or_continuation() {
    assert!(!blocks_session_completion(
        "inbox",
        &serde_json::json!({"type":"synthetic","delivery":"steer"})
    ));
    assert!(blocks_session_completion(
        "inbox",
        &serde_json::json!({"type":"user","delivery":"steer"})
    ));
    assert!(blocks_session_completion(
        "inbox",
        &serde_json::json!({"type":"synthetic","delivery":"queue"})
    ));
    assert!(blocks_session_completion("form", &serde_json::json!({})));
}
