#[test]
fn replacement_waits_for_control_lock_even_after_journal_release() {
    let root = tempfile::tempdir().unwrap();
    let journal = fs::File::create(root.path().join("runner.lock")).unwrap();
    let control = fs::File::create(root.path().join("runner-control.lock")).unwrap();
    journal.lock().unwrap();
    control.lock().unwrap();
    assert!(!runner_locks_released(root.path()).unwrap());
    drop(journal);
    assert!(!runner_locks_released(root.path()).unwrap(),
        "Journal release precedes control release during Runner departure");
    drop(control);
    assert!(tests::released(|| runner_locks_released(root.path()).unwrap()));
    assert!(tests::released(|| runner_locks_released(root.path()).unwrap()),
        "Probing must release its own locks");
}
