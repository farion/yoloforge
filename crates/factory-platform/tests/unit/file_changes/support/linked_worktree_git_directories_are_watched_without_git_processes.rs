#[test]
fn linked_worktree_git_directories_are_watched_without_git_processes() {
    let temp = tempfile::tempdir().unwrap();
    // Native notifications use canonical paths (including /private on macOS
    // and the extended-length prefix on Windows), just like update's gitdirs.
    let root = temp.path().canonicalize().unwrap();
    let checkout = root.join("checkout");
    let metadata = root.join("metadata");
    let common = root.join("common");
    for path in [&checkout, &metadata, &common] {
        std::fs::create_dir(path).unwrap();
    }
    std::fs::write(checkout.join(".git"), "gitdir: ../metadata\n").unwrap();
    std::fs::write(metadata.join("commondir"), "../common\n").unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    let mut watcher = FileChanges::new(move || {
        let _ = send.send(());
    })
    .unwrap();
    watcher.update(vec![checkout.clone()]).unwrap();
    let roots = watcher.requested.lock().unwrap();
    assert!(roots.contains(&(metadata.canonicalize().unwrap(), true)));
    assert!(roots.contains(&(common.canonicalize().unwrap(), true)));
    use notify::event::ModifyKind;
    let change = |path| Event::new(EventKind::Modify(ModifyKind::Any)).add_path(path);
    assert!(relevant(&change(metadata.join("HEAD")), &roots));
    assert!(relevant(&change(common.join("refs/heads/main")), &roots));
    assert!(!relevant(
        &change(common.join("refs/remotes/factory/main")),
        &roots
    ));
    drop(roots);
    std::fs::write(metadata.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    watcher.check().unwrap();
}
