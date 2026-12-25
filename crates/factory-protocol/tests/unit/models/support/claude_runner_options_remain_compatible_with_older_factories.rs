#[test]
fn claude_runner_options_remain_compatible_with_older_factories() {
    let options: ClaudeRunnerOptions = serde_json::from_value(
        serde_json::json!({"selected":null,"runners":[]})).unwrap();
    assert!(!options.factory_granted);
}
