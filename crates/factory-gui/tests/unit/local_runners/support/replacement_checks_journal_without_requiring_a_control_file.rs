#[test]
fn replacement_checks_journal_without_requiring_a_control_file() {
    let root = tempfile::tempdir().unwrap();
    assert!(runner_locks_released(root.path()).unwrap());
    let journal = fs::File::create(root.path().join("runner.lock")).unwrap();
    journal.lock().unwrap();
    assert!(!runner_locks_released(root.path()).unwrap());
    drop(journal);
    assert!(tests::released(|| runner_locks_released(root.path()).unwrap()));
}
