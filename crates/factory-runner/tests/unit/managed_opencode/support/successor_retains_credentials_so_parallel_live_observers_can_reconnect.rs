#[test]
fn successor_retains_credentials_so_parallel_live_observers_can_reconnect() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("registration.json");
    let url = "http://127.0.0.1:4096";
    let password = server_password(&path, url).unwrap();
    replace_private(
        &path,
        &serde_json::to_vec(&serde_json::json!({"url":url,"password":password})).unwrap(),
    )
    .unwrap();
    assert_eq!(server_password(&path, url).unwrap(), password);
    assert_ne!(
        server_password(&path, "http://127.0.0.1:4097").unwrap(),
        password
    );
    replace_private(&path, br#"{"url":"http://127.0.0.1:4096","password":""}"#).unwrap();
    assert!(
        server_password(&path, url).is_err(),
        "Do not replace an invalid identity silently"
    );
}
