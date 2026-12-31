#[test]
fn direct_discard_rejects_worktree_edits_after_confirmation() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("work");
    std::fs::create_dir(&path).unwrap();
    git(&path, &["init", "-b", "main"]).unwrap();
    std::fs::write(path.join("tracked"), "confirmed").unwrap();
    git(&path, &["add", "tracked"]).unwrap();
    git(
        &path,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "confirmed",
        ],
    )
    .unwrap();
    let workspace = Workspace {
        path: path.display().to_string(),
        branch: "main".into(),
        base_commit: git(&path, &["rev-parse", "HEAD"]).unwrap(),
    };
    let journal = Journal::open(
        &root.path().join("journal"),
        "http://127.0.0.1:1",
        RunnerId::new(),
    )
    .unwrap();
    let id = CommandId::new();
    verify_direct_discard_tree(&journal, id, &workspace, root.path()).unwrap();
    std::fs::write(path.join("tracked"), "new local changes").unwrap();
    assert!(verify_direct_discard_tree(&journal, id, &workspace, root.path()).is_err());
    assert_eq!(
        std::fs::read_to_string(path.join("tracked")).unwrap(),
        "new local changes"
    );
}
