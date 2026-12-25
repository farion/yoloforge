#[test]
fn stateless_git_distance_errors_name_the_blocker() {
    let repo = tempfile::tempdir().unwrap();
    let oid = "a".repeat(40);
    assert_eq!(super::project_sync::commit_distance_result(repo.path(), "--all", &oid),
        Err("Git-Abstand: ungültige Commit-ID".into()));
    assert_eq!(super::project_sync::commit_distance_result(repo.path(), &oid, &oid),
        Err("Git-Abstand: Factory-Repository fehlt".into()));
    std::fs::write(repo.path().join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(repo.path().join("shallow"), &oid).unwrap();
    assert_eq!(super::project_sync::commit_distance_result(repo.path(), &oid, &oid),
        Err("Git-Abstand: Repository enthält nur einen Teil der Historie".into()));
}
