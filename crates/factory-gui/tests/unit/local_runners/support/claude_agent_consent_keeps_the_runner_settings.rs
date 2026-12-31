#[test]
fn claude_agent_consent_keeps_the_runner_settings() {
    let root = tempfile::tempdir().unwrap();
    let settings = root.path().join("managed-opencode.json");
    fs::write(&settings, r#"{"port":4711,"model_key_file":"/k"}"#).unwrap();
    let login = root.path().join(".claude");
    // A held journal represents ongoing Runner work. Consent must not touch it.
    let journal = fs::File::create(root.path().join("runner.lock")).unwrap();
    journal.lock().unwrap();
    save_claude_consent(root.path(), &login).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert_eq!(
        value,
        serde_json::json!({"port":4711,"model_key_file":"/k","claude_agent_config_dir":login})
    );
    assert!(claude_agent_consent(&settings, Path::new("relative")).is_err());
    fs::write(&settings, "[]").unwrap();
    assert!(claude_agent_consent(&settings, &login).is_err());
}
