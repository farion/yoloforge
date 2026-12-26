#[test]
fn claude_runner_options_require_current_factory_consent() {
    let missing = serde_json::json!({"selected":null,"runners":[]});
    assert!(serde_json::from_value::<ClaudeRunnerOptions>(missing.clone()).is_err());
    for granted in [false, true] {
        let mut wire = missing.clone();
        wire["factory_granted"] = granted.into();
        let options: ClaudeRunnerOptions = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(options.factory_granted, granted);
        assert_eq!(serde_json::to_value(options).unwrap(), wire);
    }
}
