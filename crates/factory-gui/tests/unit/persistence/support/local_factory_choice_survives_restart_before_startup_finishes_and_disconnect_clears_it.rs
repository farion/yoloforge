#[test]
fn local_factory_choice_survives_restart_before_startup_finishes_and_disconnect_clears_it() {
    let directory = tempfile::tempdir().unwrap();
    let profile = RememberedFactory {
        local: Some(true), server: LOCAL_FACTORY_URL.into(),
        // The token may not exist yet when the first startup is still running.
        credential_file: directory.path().join("local/token"),
    };
    write_remembered_factory(directory.path(), &RememberedConnection::Connected(profile.clone())).unwrap();
    let remembered = read_remembered_factory(directory.path()).unwrap().unwrap();
    let RememberedConnection::Connected(restored) = &remembered else { panic!("Expected saved choice"); };
    assert!(restored.starts_local());
    assert!(!restored.credential_file.exists());
    let mut settings = Settings::default();
    settings.apply_remembered_factory(remembered);
    assert_eq!(settings.startup_server(String::new()), LOCAL_FACTORY_URL);
    write_remembered_factory(directory.path(), &RememberedConnection::Disconnected(())).unwrap();
    settings.apply_remembered_factory(read_remembered_factory(directory.path()).unwrap().unwrap());
    assert!(settings.server.is_empty());
    assert!(settings.credential_file.is_none());
    // Legacy profiles resume local startup; an explicit remote choice at the
    // same address still remains remote.
    let legacy: RememberedFactory = serde_json::from_value(serde_json::json!({
        "server": LOCAL_FACTORY_URL, "credential_file": "local/token",
    })).unwrap();
    assert!(legacy.starts_local());
    assert!(!RememberedFactory { local: Some(false), ..legacy }.starts_local());
}
