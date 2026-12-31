#[test]
fn claude_agent_is_native_and_requires_local_opt_in() {
    let directory = tempfile::tempdir().unwrap();
    let mut config =
        serde_json::json!({"policies":[{"action":"provider.use","resource":"*","effect":"deny"}]});
    assert!(configure_claude_agent(&mut config, Some(directory.path()), false).is_err());
    let mut disabled = config.clone();
    configure_claude_agent(&mut disabled, None, false).unwrap();
    assert_eq!(disabled["policies"][1]["effect"], "deny");
    assert!(disabled.get("providers").is_none());
    configure_claude_agent(&mut config, Some(directory.path()), true).unwrap();
    assert_eq!(config["policies"][1]["effect"], "allow");
    assert_eq!(
        config["providers"]["claude-agent"],
        serde_json::json!({"settings":{"configDir":directory.path()}})
    );
}
