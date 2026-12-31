#[test]
fn claude_catalog_uses_enabled_native_ids_not_provider_ids_or_variants() {
    let catalog = serde_json::json!({"data":[
        {"providerID":"claude-agent","id":"opus","modelID":"upstream","enabled":true,"variants":{"high":{}}},
        {"providerID":"claude-agent","id":"sonnet","enabled":true},
        {"providerID":"claude-agent","id":"opus","enabled":true},
        {"providerID":"claude-agent","id":"haiku","enabled":false},
        {"providerID":"anthropic","id":"opus-api","enabled":true}
    ]});
    assert_eq!(
        claude_agent_model_ids(&catalog).unwrap(),
        ["opus", "sonnet"]
    );
    assert!(claude_agent_model_ids(&serde_json::json!({})).is_err());
}
