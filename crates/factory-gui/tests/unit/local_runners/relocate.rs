#[test]
fn desktop_migration_waits_for_both_locks_and_keeps_enrollment() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let old = temp.path().join(RunnerId::new().to_string());
    let target = temp.path().join("short");
    fs::create_dir(&old)?;
    let files = [
        "credential.json",
        "runner.token",
        "runner.sqlite3",
        "runner.sqlite3-wal",
    ];
    for name in files {
        fs::write(old.join(name), name)?;
    }
    for name in ["runner.lock", "runner-control.lock"] {
        let held = fs::File::create(old.join(name))?;
        held.try_lock()?;
        let error = relocate_idle_runner(&old, &target).unwrap_err();
        assert!(error.is::<RestoreDeferred>());
        assert!(old.is_dir() && !target.exists());
    }
    relocate_idle_runner(&old, &target)?;
    assert!(!old.exists());
    for name in files {
        assert_eq!(fs::read_to_string(target.join(name))?, name);
    }
    Ok(())
}
