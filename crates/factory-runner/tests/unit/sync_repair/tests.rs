use super::*;

#[test]
fn repair_leaves_a_checkout_with_broken_git_metadata_in_place() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let cache = root.join("cache");
    let head = seed(&cache).unwrap();
    let path = root.join("project");
    fs::create_dir(&path).unwrap();
    let gitfile = b"gitdir: ../missing-metadata\n";
    fs::write(path.join(".git"), gitfile).unwrap();
    fs::write(path.join("draft"), b"keep me").unwrap();

    assert!(restore_local(path.to_str().unwrap(), &cache, &cache, "main", &head).is_err());
    assert_eq!(fs::read(path.join(".git")).unwrap(), gitfile);
    assert_eq!(fs::read(path.join("draft")).unwrap(), b"keep me");
    assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
}

#[test]
fn repair_restores_missing_sources_and_preserves_occupied_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let cache = root.join("cache");
    let head = seed(&cache).unwrap();
    git(&cache, &["update-ref", "refs/heads/main", &head]).unwrap();
    let path = root.join("missing");
    restore_local(path.to_str().unwrap(), &cache, &cache, "main", &head).unwrap();
    assert_eq!(tip(&path, "HEAD").as_deref(), Some(head.as_str()));
    let occupied = root.join("occupied");
    fs::create_dir(&occupied).unwrap();
    fs::write(occupied.join("private"), b"keep original bytes").unwrap();
    restore_local(occupied.to_str().unwrap(), &cache, &cache, "main", &head).unwrap();
    assert_eq!(tip(&occupied, "HEAD").as_deref(), Some(head.as_str()));
    let backup = fs::read_dir(&root)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(".factory-sync-backup-")
        })
        .unwrap();
    assert_eq!(
        fs::read(backup.join("private")).unwrap(),
        b"keep original bytes"
    );
    assert!(
        restore_local(root.to_str().unwrap(), &cache, &cache, "main", &head).is_err(),
        "An incorrect project mapping must never move the runner's storage"
    );
    assert_eq!(
        tip(&cache, "refs/heads/main").as_deref(),
        Some(head.as_str())
    );
}
