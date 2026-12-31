#[test]
fn stateless_git_distance_waits_only_for_a_missing_local_tip_with_a_readable_factory_head() {
    use super::project_sync::checked;
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    let missing = "a".repeat(40);
    assert!(!awaiting_transfer(repo, &missing, &"b".repeat(40)));
    checked(repo, &["init", "--bare", "--object-format=sha1"]).unwrap();
    let tree = checked(repo, &["mktree"]).unwrap();
    let head = checked(repo, &["commit-tree", &tree, "-m", "confirmed"]).unwrap();
    assert!(awaiting_transfer(repo, &missing, &head));
    assert!(!awaiting_transfer(repo, &head, &head));
    assert!(!awaiting_transfer(repo, &missing, &"b".repeat(40)));
    assert!(!awaiting_transfer(repo, "--all", &head));
    std::fs::write(repo.join("shallow"), &head).unwrap();
    assert!(!awaiting_transfer(repo, &missing, &head));
}

#[test]
fn stateless_git_distance_errors_name_the_blocker() {
    let repo = tempfile::tempdir().unwrap();
    let oid = "a".repeat(40);
    assert_eq!(
        super::project_sync::commit_distance_result(repo.path(), "--all", &oid),
        Err("Git-Abstand: ungültige Commit-ID".into())
    );
    assert_eq!(
        super::project_sync::commit_distance_result(repo.path(), &oid, &oid),
        Err("Git-Abstand: Factory-Repository fehlt".into())
    );
    std::fs::write(repo.path().join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(repo.path().join("shallow"), &oid).unwrap();
    assert_eq!(
        super::project_sync::commit_distance_result(repo.path(), &oid, &oid),
        Err("Git-Abstand: Repository enthält nur einen Teil der Historie".into())
    );
}
