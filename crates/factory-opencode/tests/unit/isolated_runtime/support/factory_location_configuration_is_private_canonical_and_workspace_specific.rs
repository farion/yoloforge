#[test]
fn factory_location_configuration_is_private_canonical_and_workspace_specific() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("private/config");
    let workspace = temp.path().join("factory-engineer/project/repository");
    let other = temp.path().join("factory-engineer/other/repository");
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&other).unwrap();
    let file = location_config_file(&config, &workspace).unwrap();
    assert_eq!(file.parent().unwrap(), config.join("locations"));
    assert_eq!(
        file,
        location_config_file(&config, &workspace.join(".")).unwrap()
    );
    assert_ne!(file, location_config_file(&config, &other).unwrap());
    assert!(!workspace.join("opencode.json").exists());
    assert!(!workspace.parent().unwrap().join("opencode.json").exists());
}
