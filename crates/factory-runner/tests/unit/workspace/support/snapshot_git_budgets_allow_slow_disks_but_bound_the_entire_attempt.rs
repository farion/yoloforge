#[test]
fn snapshot_git_budgets_allow_slow_disks_but_bound_the_entire_attempt() {
    let secs = Duration::from_secs;
    for args in [
        vec!["write-tree"],
        vec!["-c", "core.splitIndex=false", "write-tree"],
        vec!["commit-tree", "tree"],
    ] {
        assert_eq!(local_git_budget(&args), secs(30));
        assert!(secs(6) < local_git_budget(&args));
    }
    assert_eq!(local_git_budget(&["add", "--all"]), secs(120));
    assert_eq!(local_git_budget(&["read-tree", "HEAD"]), secs(120));
    for operation in ["status", "diff", "ls-files"] {
        assert_eq!(local_git_budget(&[operation]), secs(30));
    }
    let now = Instant::now();
    assert_eq!(
        remaining_git_budget(secs(120), Some(now + secs(7)), now).unwrap(),
        secs(7)
    );
    assert!(remaining_git_budget(secs(30), Some(now), now).is_err());
    assert!(SNAPSHOT_GIT_BUDGET_SECS < SNAPSHOT_RECOVERY_BUDGET_SECS);
    assert!(SNAPSHOT_RECOVERY_BUDGET_SECS * 1000 < SNAPSHOT_RECOVERY_CLAIM_MS);
    with_snapshot_git_budget(|| {
        let deadline = GIT_DEADLINE.get();
        with_snapshot_git_budget(|| {
            assert_eq!(GIT_DEADLINE.get(), deadline);
            Ok(())
        })?;
        assert_eq!(GIT_DEADLINE.get(), deadline);
        Ok(())
    })
    .unwrap();
    assert!(GIT_DEADLINE.get().is_none());
}
