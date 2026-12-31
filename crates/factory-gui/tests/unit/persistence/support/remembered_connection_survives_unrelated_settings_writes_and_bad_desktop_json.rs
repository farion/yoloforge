#[cfg(test)]
#[test]
fn remembered_connection_survives_unrelated_settings_writes_and_bad_desktop_json() {
    let directory = tempfile::tempdir().unwrap();
    let credential = save_connection_token_in(
        &directory.path().join("credentials"),
        "https://factory.example",
        "test-secret",
    )
    .unwrap();
    let profile = RememberedFactory {
        local: Some(false),
        server: "https://factory.example".into(),
        credential_file: credential,
    };
    write_remembered_factory(
        directory.path(),
        &RememberedConnection::Connected(profile.clone()),
    )
    .unwrap();
    let desktop = directory.path().join("desktop.json");
    for content in [
        b"{\"server\":\"https://old.example\"}".as_slice(),
        b"invalid json".as_slice(),
    ] {
        fs::write(&desktop, content).unwrap();
        let mut settings: Settings =
            serde_json::from_slice(&fs::read(&desktop).unwrap()).unwrap_or_default();
        settings
            .apply_remembered_factory(read_remembered_factory(directory.path()).unwrap().unwrap());
        let url = settings.startup_server(String::new());
        assert_eq!(url, profile.server);
        assert_eq!(
            settings.credential_for(&url),
            Some(&profile.credential_file)
        );
        assert!(settings.credential_for("https://old.example").is_none());
    }
    assert!(
        !fs::read_to_string(directory.path().join("last-factory.json"))
            .unwrap()
            .contains("test-secret")
    );
}
