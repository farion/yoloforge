#[test]
fn runner_lock_io_errors_are_not_reported_as_release() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("runner-control.lock")).unwrap();
    assert!(runner_locks_released(root.path()).is_err());
}
