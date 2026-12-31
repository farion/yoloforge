#[test]
fn stateless_disconnect_overrides_legacy_credentials_and_reconnect_restores_them() {
    let directory = tempfile::tempdir().unwrap();
    assert!(read_remembered_factory(directory.path()).unwrap().is_none());
    let profile = RememberedFactory {
        local: Some(false),
        server: "https://factory.example".into(),
        credential_file: "saved.token".into(),
    };
    // The existing on-disk object format remains readable.
    fs::write(
        directory.path().join("last-factory.json"),
        serde_json::to_vec(&profile).unwrap(),
    )
    .unwrap();
    let mut settings = Settings::default();
    settings.apply_remembered_factory(read_remembered_factory(directory.path()).unwrap().unwrap());
    let legacy = serde_json::to_vec(&settings).unwrap();
    write_remembered_factory(directory.path(), &RememberedConnection::Disconnected(())).unwrap();
    for desktop in [legacy.as_slice(), b"invalid json".as_slice()] {
        let mut restored: Settings = serde_json::from_slice(desktop).unwrap_or_default();
        restored
            .apply_remembered_factory(read_remembered_factory(directory.path()).unwrap().unwrap());
        assert!(restored.startup_server(String::new()).is_empty());
        assert!(restored.credential_file.is_none());
    }
    write_remembered_factory(
        directory.path(),
        &RememberedConnection::Connected(profile.clone()),
    )
    .unwrap();
    settings.apply_remembered_factory(read_remembered_factory(directory.path()).unwrap().unwrap());
    assert_eq!(settings.startup_server(String::new()), profile.server);
    assert_eq!(settings.credential_file, Some(profile.credential_file));
}
