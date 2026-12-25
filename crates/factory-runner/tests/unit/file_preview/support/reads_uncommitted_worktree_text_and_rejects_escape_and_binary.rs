#[test]
fn reads_uncommitted_worktree_text_and_rejects_escape_and_binary() {
    let work = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let doc = work.path().join("new report.md");
    std::fs::write(&doc, "new worktree text\n").unwrap();
    std::fs::write(other.path().join("private"), "not for preview").unwrap();
    crate::test_symlink_file(&other.path().join("private"), &work.path().join("escape")).unwrap();
    for link in [
        "new%20report.md#L1".into(),
        reqwest::Url::from_file_path(&doc).unwrap().to_string(),
    ] {
        assert!(
            matches!(read(work.path(), &link), Preview::Text { content } if content == "new worktree text\n")
        );
    }
    for link in [
        "escape",
        "%2e%2e/private",
        "file://remote/private",
        ".git",
        ".factory-inputs/capture",
    ] {
        assert!(matches!(read(work.path(), link), Preview::FileUnavailable));
    }
    std::fs::write(&doc, [0, 159]).unwrap();
    assert!(matches!(
        read(work.path(), "new%20report.md"),
        Preview::File { .. }
    ));
    std::fs::write(&doc, vec![b'x'; LIMIT + 1]).unwrap();
    assert!(matches!(
        read(work.path(), "new%20report.md"),
        Preview::Text { content } if content.ends_with("\n…")
    ));
}
