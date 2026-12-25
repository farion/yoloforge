#[cfg(all(test, unix))]
#[test]
fn checkout_lock_recovery_never_removes_live_or_foreign_locks() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("index.lock");
    let (mut guard, file) = lock_checkout_index(&path).unwrap();
    assert!(recover_checkout_lock(&path).is_err());
    assert!(path.exists());
    // Model the lock files left by a killed process, with the OS lease gone.
    guard.path = None;
    guard.proof = None;
    // Other parallel tests may be between fork and exec with an inherited fd.
    // Release the lease explicitly to model the stated post-crash condition.
    fs2::FileExt::unlock(&file).unwrap();
    drop(file);
    drop(guard);
    recover_checkout_lock(&path).unwrap();
    assert!(!path.exists());
    fs::write(&path, "foreign Git lock").unwrap();
    assert!(lock_checkout_index(&path).is_err());
    recover_checkout_lock(&path).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "foreign Git lock");
}
