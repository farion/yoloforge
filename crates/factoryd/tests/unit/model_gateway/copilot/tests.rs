use super::*;
use serde_json::json;

#[test]
fn oauth_uses_the_public_copilot_endpoint_and_accepts_non_expiring_device_credentials() {
    let mut entry = Entry {
        id: "test".into(),
        label: "test".into(),
        integration_id: COPILOT_INTEGRATION.into(),
        active: true,
        value: json!({"type":"oauth","methodID":"device","refresh":"test-token","expires":0}),
    };
    assert_eq!(from_entry(&entry).unwrap().endpoint, DEFAULT_ENDPOINT);
    entry.value["metadata"] = json!({"apiEndpoint":"https://api.business.githubcopilot.com"});
    assert!(from_entry(&entry).is_some());
    for invalid in [
        "https://githubcopilot.com.example.com",
        "http://api.githubcopilot.com",
        "https://api.githubcopilot.com:444",
        "https://api.githubcopilot.com/other",
    ] {
        entry.value["metadata"]["apiEndpoint"] = json!(invalid);
        assert!(from_entry(&entry).is_none(), "{invalid}");
    }
}

#[test]
fn catalog_keeps_allowed_tool_models_and_their_native_protocols() {
    let model = |id: &str, path: &str, tools: bool| {
        json!({
            "id":id,"supported_endpoints":[path],
            "capabilities":{"supports":{"tool_calls":tools},"limits":{"max_output_tokens":1,"max_prompt_tokens":2}}
        })
    };
    let (models, transports) = collect_models(&json!({"data":[
        model("gpt-5","/responses",true), model("claude-sonnet","/v1/messages",true),
        model("gpt-4o","/chat/completions",true), model("plain","/chat/completions",false)
    ]}))
    .unwrap();
    assert_eq!(models, ["gpt-5", "claude-sonnet", "gpt-4o"]);
    assert_eq!(transports["gpt-5"], ModelTransport::Responses);
    assert_eq!(transports["claude-sonnet"], ModelTransport::Messages);
    assert_eq!(transports["gpt-4o"], ModelTransport::Chat);
}
