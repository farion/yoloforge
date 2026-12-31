#[test]
fn claude_agent_connection_is_detected_only_for_claude_agent() {
    let connected = serde_json::json!({"data":[{"id":"openai","connections":[{"id":"a"}]},
        {"id":"claude-agent","connections":[{"type":"credential","id":"cred_1","method":"external"}]}]});
    assert!(claude_agent_has_connection(&connected).unwrap());
    assert!(!claude_agent_has_connection(
        &serde_json::json!({"data":[{"id":"claude-agent","connections":[]},
        {"id":"openai","connections":[{"id":"a"}]}]})
    )
    .unwrap());
    assert!(!claude_agent_has_connection(&serde_json::json!({"data":[]})).unwrap());
    assert!(claude_agent_has_connection(&serde_json::json!({"items":[]})).is_err());
}
