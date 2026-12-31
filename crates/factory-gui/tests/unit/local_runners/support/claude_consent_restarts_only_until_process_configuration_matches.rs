#[test]
fn claude_consent_restarts_only_until_process_configuration_matches() {
    let root = tempfile::tempdir().unwrap();
    let id = RunnerId::new();
    assert!(!claude_restart_pending(root.path(), id, true).unwrap());
    let settings = root.path().join("managed-opencode.json");
    atomic_json(&settings, &serde_json::json!({"port":4711})).unwrap();
    assert!(!claude_restart_pending(root.path(), id, true).unwrap());
    let login = root.path().join(".claude");
    save_claude_consent(root.path(), &login).unwrap();
    assert!(
        !claude_restart_pending(root.path(), id, true).unwrap(),
        "first start loads consent"
    );
    let config = root
        .path()
        .join(format!("opencode-{id}/config/opencode/opencode.jsonc"));
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    atomic_json(&config, &serde_json::json!({})).unwrap();
    assert!(
        claude_restart_pending(root.path(), id, true).unwrap(),
        "old saved consent is discovered"
    );
    assert!(
        !claude_restart_pending(root.path(), id, false).unwrap(),
        "a stopped runner loads consent on startup"
    );
    let mut active = serde_json::json!({
        "providers":{"claude-agent":{"settings":{"configDir":login}}},
        "policies":[{"action":"provider.use","resource":"claude-agent","effect":"allow"}]
    });
    atomic_json(&config, &active).unwrap();
    assert!(
        !claude_restart_pending(root.path(), id, true).unwrap(),
        "no catalog/login-dependent restart loop"
    );
    active["policies"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "action":"provider.use","resource":"claude-agent","effect":"deny"
        }));
    atomic_json(&config, &active).unwrap();
    assert!(
        claude_restart_pending(root.path(), id, true).unwrap(),
        "effective policy is the last one"
    );
    fs::write(&config, "invalid config").unwrap();
    assert!(claude_restart_pending(root.path(), id, true).is_err());
    assert!(
        !claude_restart_pending(root.path(), id, false).unwrap(),
        "stale configuration cannot block startup"
    );
}
