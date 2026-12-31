#[cfg(all(test, target_os = "macos"))]
#[test]
fn claude_agent_links_only_the_login_keychain_into_the_isolated_home() {
    let (home, user) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let link = home.path().join("Library/Keychains");
    link_login_keychain(home.path(), true, Some(user.path())).unwrap();
    link_login_keychain(home.path(), true, Some(user.path())).unwrap();
    assert_eq!(
        fs::read_link(&link).unwrap(),
        user.path().join("Library/Keychains")
    );
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1);
    link_login_keychain(home.path(), false, Some(user.path())).unwrap();
    assert!(fs::symlink_metadata(&link).is_err());
    link_login_keychain(home.path(), true, None).unwrap();
    assert!(fs::symlink_metadata(&link).is_err());
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(
        home.path().join("Library"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    link_login_keychain(home.path(), true, Some(user.path())).unwrap();
    fs::remove_file(&link).unwrap();
    fs::create_dir(&link).unwrap();
    assert!(link_login_keychain(home.path(), true, Some(user.path())).is_err());
}
