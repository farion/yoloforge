#[test]
fn saved_consent_is_loaded_at_next_start_but_not_by_running_process_refresh() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("managed-opencode.json");
    let config = root.path().join("opencode.jsonc");
    fs::write(&path, r#"{"port":4711}"#).unwrap();
    let first = read_settings(&path).unwrap();
    let mut running = serde_json::json!({});
    configure_claude_agent(&mut running, first.claude_agent_config_dir.as_deref(), true).unwrap();
    fs::write(&config, serde_json::to_vec(&running).unwrap()).unwrap();

    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "port":4711, "claude_agent_config_dir":root.path()
        }))
        .unwrap(),
    )
    .unwrap();
    let mut refresh = read_settings(&path).unwrap();
    retain_process_consent(&mut refresh, &config).unwrap();
    assert!(refresh.claude_agent_config_dir.is_none());
    assert!(first.claude_agent_config_dir.is_none());
    assert_eq!(
        fs::read(&config).unwrap(),
        serde_json::to_vec(&running).unwrap()
    );

    let next = read_settings(&path).unwrap();
    let mut started = serde_json::json!({});
    configure_claude_agent(&mut started, next.claude_agent_config_dir.as_deref(), true).unwrap();
    assert_eq!(
        started["providers"]["claude-agent"]["settings"]["configDir"],
        serde_json::json!(root.path())
    );
    assert!(configure_claude_agent(
        &mut serde_json::json!({}),
        next.claude_agent_config_dir.as_deref(),
        false
    )
    .is_err());
    fs::write(&config, serde_json::to_vec(&started).unwrap()).unwrap();
    let mut refresh = first;
    retain_process_consent(&mut refresh, &config).unwrap();
    assert_eq!(
        refresh.claude_agent_config_dir.as_deref(),
        Some(root.path())
    );
    configure_claude_agent(&mut started, None, true).unwrap();
    fs::write(&config, serde_json::to_vec(&started).unwrap()).unwrap();
    retain_process_consent(&mut refresh, &config).unwrap();
    assert!(
        refresh.claude_agent_config_dir.is_none(),
        "A provider entry alone is not consent"
    );
}
