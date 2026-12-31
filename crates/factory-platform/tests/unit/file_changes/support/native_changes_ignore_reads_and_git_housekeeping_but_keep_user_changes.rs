#[test]
fn native_changes_ignore_reads_and_git_housekeeping_but_keep_user_changes() {
    use notify::event::{AccessKind, ModifyKind};
    use std::path::Path;
    let root = Path::new("/checkout").to_path_buf();
    for path in [
        "file",
        "Cargo.lock",
        "nested/yarn.lock",
        ".git/HEAD",
        ".git/index",
        ".git/refs/heads/main",
        ".git/refs/tags/v1",
        ".git/packed-refs",
        ".git/factory-local-sync-chats",
    ] {
        assert!(relevant(
            &Event::new(EventKind::Modify(ModifyKind::Any)).add_path(root.join(path)),
            &[(root.clone(), false)]
        ));
    }
    for path in [
        ".git/factory-sync-quiet-123",
        ".git/index.lock",
        ".git/objects/aa/object",
        ".git/logs/HEAD",
        ".git/FETCH_HEAD",
        ".git/refs/remotes/factory/main",
    ] {
        assert!(!relevant(
            &Event::new(EventKind::Modify(ModifyKind::Any)).add_path(root.join(path)),
            &[(root.clone(), false)]
        ));
    }
    assert!(!relevant(
        &Event::new(EventKind::Access(AccessKind::Any)).add_path(root.join("file")),
        &[(root, true)]
    ));
}
