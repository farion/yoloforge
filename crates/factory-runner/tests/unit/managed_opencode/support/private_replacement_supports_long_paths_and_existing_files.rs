#[test]
fn private_replacement_supports_long_paths_and_existing_files() {
    let temp = tempfile::tempdir().unwrap();
    let mut directory = temp.path().to_path_buf();
    while directory.as_os_str().len() < 210 {
        directory.push("runner-build-cache-worktrees");
    }
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{}.json", "a".repeat(64)));
    replace_private(&path, b"first").unwrap();
    replace_private(&path, b"replacement").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"replacement");
    factory_platform::ensure_private(&path.canonicalize().unwrap()).unwrap();
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
}
