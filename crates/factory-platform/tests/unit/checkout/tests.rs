use super::*;
mod restart_failures;

#[test]
fn incoming_fast_forward_preserves_staging_and_rejects_overlapping_writes_without_stashing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.to_str().unwrap();
    prepare(path, "main").unwrap();
    std::fs::write(root.join("work"), "original").unwrap();
    let base = commit(root, "base");
    let upstream = tempfile::tempdir().unwrap();
    git(
        root,
        &[
            "clone",
            "--",
            ".",
            &crate::git_path(upstream.path()).unwrap(),
        ],
    )
    .unwrap();
    std::fs::write(upstream.path().join("incoming"), "new").unwrap();
    let first = commit(upstream.path(), "new file");
    std::fs::write(upstream.path().join("work"), "overlap").unwrap();
    let second = commit(upstream.path(), "same file");
    import(path, &second, &factory_repository(upstream.path(), &second)).unwrap();
    std::fs::write(root.join("work"), "staged").unwrap();
    git(root, &["add", "work"]).unwrap();
    std::fs::write(root.join("work"), "unstaged").unwrap();
    std::fs::write(root.join("draft"), "untracked").unwrap();
    git(root, &["config", "merge.autoStash", "true"]).unwrap();
    assert_eq!(current(path).unwrap(), Some(base));
    let before = observe_contents(path, &first, "test")
        .unwrap()
        .pending
        .unwrap();
    assert!(advance_during_edits(path, &first, true).unwrap());
    assert_eq!(
        observe_contents(path, &first, "test").unwrap().pending,
        Some(before)
    );
    assert!(!advance_during_edits(path, &second, true).unwrap());
    assert!(fast_forward(path, &second, true).is_err());
    assert_eq!(current(path).unwrap(), Some(first));
    assert_eq!(git(root, &["show", ":work"]).unwrap(), "staged");
    assert_eq!(std::fs::read(root.join("work")).unwrap(), b"unstaged");
    assert_eq!(std::fs::read(root.join("draft")).unwrap(), b"untracked");
    assert_eq!(std::fs::read(root.join("incoming")).unwrap(), b"new");
    assert!(git(root, &["stash", "list"]).unwrap().is_empty());
}

#[test]
fn index_lock_failure_identifies_the_write_and_preserves_the_lock_and_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    let base = commit(dir.path(), "base");
    std::fs::write(dir.path().join("file"), "local edits").unwrap();
    let lock = dir.path().join(".git/index.lock");
    std::fs::write(&lock, "held by another writer").unwrap();
    let error = format!("{:#}", commit_runner(path, &base).unwrap_err());
    assert!(error.contains("git add --all -- ."), "{error}");
    assert!(error.contains("Git-Indexsperre ist noch frisch"), "{error}");
    assert!(error.contains("index.lock"), "{error}");
    assert_eq!(
        std::fs::read_to_string(lock).unwrap(),
        "held by another writer"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("file")).unwrap(),
        "local edits"
    );
    assert_eq!(current(path).unwrap().as_deref(), Some(base.as_str()));
}

#[test]
fn incoming_sync_preserves_live_index_lock_and_skips_it_for_current_head() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.to_str().unwrap();
    prepare(path, "main").unwrap();
    std::fs::write(root.join("work"), "original").unwrap();
    let base = commit(root, "base");
    let upstream = tempfile::tempdir().unwrap();
    git(
        root,
        &[
            "clone",
            "--",
            ".",
            &crate::git_path(upstream.path()).unwrap(),
        ],
    )
    .unwrap();
    std::fs::write(upstream.path().join("incoming"), "new").unwrap();
    let head = commit(upstream.path(), "new file");
    import(path, &head, &factory_repository(upstream.path(), &head)).unwrap();
    std::fs::write(root.join("work"), "draft").unwrap();
    let lock = root.join(".git/index.lock");
    std::fs::write(&lock, "another writer").unwrap();
    assert!(!advance_during_edits(path, &base, true).unwrap());
    let error = format!("{:#}", advance_during_edits(path, &head, true).unwrap_err());
    assert!(error.contains("git read-tree --dry-run"), "{error}");
    assert!(error.contains("Git-Indexsperre ist noch frisch"), "{error}");
    assert_eq!(std::fs::read_to_string(&lock).unwrap(), "another writer");
    assert_eq!(current(path).unwrap().as_deref(), Some(base.as_str()));
    assert_eq!(std::fs::read_to_string(root.join("work")).unwrap(), "draft");
    std::fs::remove_file(lock).unwrap();
    assert!(advance_during_edits(path, &head, true).unwrap());
    assert_eq!(std::fs::read_to_string(root.join("work")).unwrap(), "draft");
}

#[test]
fn missing_git_comparison_is_a_blocker_not_local_changes_or_a_quiet_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    commit(dir.path(), "base");
    let missing = "f".repeat(40);
    let error = pending_contents(path, &missing, "project/runner")
        .unwrap_err()
        .to_string();
    assert!(error.contains("Git-Vergleich fehlgeschlagen"), "{error}");
    assert!(error.contains("Not a valid commit name"), "{error}");
    assert!(changes(path).unwrap().is_none());
}

#[test]
fn restart_preserves_deadline_and_identical_events_do_not_extend_it() {
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    let now = Instant::now();
    let mut quiet = QuietPeriod::default();
    quiet
        .observe_saved(path, "project/runner", Some(1), now, 1_000)
        .unwrap();
    assert_eq!(quiet.deadline_ms(now, 1_000, false), Some(301_000));
    let mut restarted = QuietPeriod::default();
    restarted
        .observe_saved(
            path,
            "project/runner",
            Some(1),
            now + Duration::from_secs(200),
            201_000,
        )
        .unwrap();
    assert_eq!(
        restarted.deadline_ms(now + Duration::from_secs(200), 201_000, false),
        Some(301_000)
    );
    restarted
        .observe_saved(
            path,
            "project/runner",
            Some(1),
            now + Duration::from_secs(301),
            302_000,
        )
        .unwrap();
    assert!(restarted
        .deadline(now + Duration::from_secs(301), false)
        .is_none());
    restarted
        .observe_saved(
            path,
            "project/runner",
            Some(2),
            now + Duration::from_secs(302),
            303_000,
        )
        .unwrap();
    assert_eq!(
        restarted.deadline_ms(now + Duration::from_secs(302), 303_000, false),
        Some(603_000)
    );
    assert!(restarted.deadline(now, true).is_none());
}

#[test]
fn own_commit_does_not_restart_expired_quiet_period_after_crash_before_upload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    let now = std::time::Instant::now();
    let mut quiet = QuietPeriod::default();
    quiet
        .observe_saved(path, "project/runner", Some(1), now, 1_000)
        .unwrap();
    quiet.committed(path, "project/runner", 2).unwrap();
    let mut restarted = QuietPeriod::default();
    restarted
        .observe_saved(path, "project/runner", Some(2), now, 400_000)
        .unwrap();
    assert!(restarted.deadline(now, false).is_none());
}

#[test]
fn detached_runner_spec_and_existing_commits_use_same_pipeline_without_branch_switch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    let base = commit(dir.path(), "base");
    git(dir.path(), &["checkout", "--detach"]).unwrap();
    std::fs::write(dir.path().join("SPEC.md"), "chat specification").unwrap();
    let dirty = pending_contents(path, &base, "p/runner").unwrap().unwrap();
    let oid = commit_runner(path, &base).unwrap();
    assert!(git(dir.path(), &["symbolic-ref", "--quiet", "HEAD"]).is_err());
    assert_ne!(
        pending_contents(path, &base, "p/runner").unwrap(),
        Some(dirty)
    );
    assert!(
        pending_contents(path, &base, "p/runner").unwrap().is_some(),
        "clean unpublished commits still wait"
    );
    acknowledge_submission(path, "p/runner", &oid).unwrap();
    assert!(
        pending_contents(path, &base, "p/runner").unwrap().is_none(),
        "upload receipt suppresses feedback"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("SPEC.md")).unwrap(),
        "chat specification"
    );
    assert_eq!(current(path).unwrap(), Some(oid.clone()));
    assert_eq!(advance_runner(path, &oid).unwrap().1, TargetPhase::Current);
    assert_eq!(
        git(dir.path(), &["rev-parse", "main"]).unwrap(),
        base,
        "no chat branch change"
    );
}

#[test]
fn staged_contents_are_observed_even_when_worktree_and_porcelain_are_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    std::fs::write(dir.path().join("file"), "base").unwrap();
    commit(dir.path(), "base");
    std::fs::write(dir.path().join("file"), "staged one").unwrap();
    git(dir.path(), &["add", "file"]).unwrap();
    std::fs::write(dir.path().join("file"), "working").unwrap();
    let first = changes(path).unwrap();
    let status = git(dir.path(), &["status", "--porcelain"]).unwrap();
    std::fs::write(dir.path().join("file"), "staged two").unwrap();
    git(dir.path(), &["add", "file"]).unwrap();
    std::fs::write(dir.path().join("file"), "working").unwrap();
    assert_eq!(git(dir.path(), &["status", "--porcelain"]).unwrap(), status);
    assert_ne!(changes(path).unwrap(), first);
}

#[test]
fn uploaded_tip_waits_without_transfer_but_new_factory_heads_still_reconcile() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let path = root.to_str().unwrap();
    prepare(path, "main").unwrap();
    let base = commit(root, "Factory");
    let local = commit(root, "Local");
    let scope = "project/desktop";
    assert!(!awaiting_integration(path, &base, Some(&local), scope).unwrap());
    acknowledge_submission(path, scope, &local).unwrap();
    assert!(awaiting_integration(path, &base, Some(&local), scope).unwrap());
    assert!(!awaiting_integration(path, &base, Some(&local), "another/desktop").unwrap());
    assert!(!awaiting_integration(path, &local, Some(&local), scope).unwrap());
    assert!(!awaiting_integration(path, &base, None, scope).unwrap());
    let newer = commit(root, "New Factory");
    assert!(!awaiting_integration(path, &newer, Some(&local), scope).unwrap());
    git(root, &["checkout", "-b", "other", &base]).unwrap();
    let divergent = commit(root, "Divergent Factory");
    assert!(awaiting_integration(path, &divergent, Some(&local), scope).unwrap());
    assert!(
        !awaiting_integration(path, &"f".repeat(40), Some(&local), scope).unwrap(),
        "Missing Factory objects must be downloaded before deciding whether integration finished"
    );
}

#[test]
fn quiet_period_uses_five_minutes_since_last_content_change() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let at = |seconds| now + Duration::from_secs(seconds);
    let mut quiet = QuietPeriod::default();
    quiet.observe(Some(1), now);
    assert_eq!(quiet.deadline(at(299), false), Some(at(300)));
    quiet.observe(Some(1), at(299)); // identical observation is not a write
    assert_eq!(quiet.deadline(at(300), false), None);
    assert_eq!(
        quiet.wake_at(),
        Some(at(300)),
        "an elapsed wakeup must not disappear during reporting"
    );
    quiet.observe(Some(2), at(300)); // same name, different content
    assert_eq!(quiet.deadline(at(599), false), Some(at(600)));
    assert_eq!(quiet.deadline(at(600), false), None);
}

#[test]
fn published_deadline_is_stable_across_observations_and_clock_adjustments() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let mut quiet = QuietPeriod::default();
    quiet.observe(Some(1), now);
    assert_eq!(quiet.deadline_ms(now, 1000, false), Some(301000));
    quiet.observe(Some(1), now + Duration::from_secs(1));
    assert_eq!(
        quiet.deadline_ms(now + Duration::from_secs(1), 2001, false),
        Some(301000)
    );
    assert_eq!(
        quiet.deadline_ms(now + Duration::from_secs(2), 90000, false),
        Some(301000)
    );
    assert_eq!(quiet.deadline_ms(now, 1000, true), None);
    quiet.observe(None, now);
    assert_eq!(quiet.deadline_ms(now, 1000, false), None);
}

#[test]
fn quiet_period_reverts_cancel_and_manual_trigger_skips_only_current_wait() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let mut quiet = QuietPeriod::default();
    quiet.observe(Some(1), now);
    assert_eq!(quiet.deadline(now, true), None);
    assert!(quiet.deadline(now, false).is_some());
    quiet.observe(None, now);
    assert_eq!(quiet.deadline(now, false), None);
    quiet.observe(Some(2), now + Duration::from_secs(10));
    assert_eq!(
        quiet.deadline(now, false),
        Some(now + Duration::from_secs(310))
    );
}

#[test]
fn observation_detects_same_filename_edits_and_reversions_without_index_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    std::fs::write(dir.path().join("file"), b"base\0data").unwrap();
    commit(dir.path(), "base");
    assert_eq!(changes(path).unwrap(), None);
    let untracked = if cfg!(windows) {
        "new-file"
    } else {
        "new\nfile"
    };
    for name in ["file", untracked] {
        std::fs::write(dir.path().join(name), b"edit\0one").unwrap();
        let first = changes(path).unwrap().unwrap();
        let status = git(dir.path(), &["status", "--porcelain", "-z"]).unwrap();
        std::fs::write(dir.path().join(name), b"edit\0two").unwrap();
        assert_eq!(
            git(dir.path(), &["status", "--porcelain", "-z"]).unwrap(),
            status
        );
        assert_ne!(changes(path).unwrap(), Some(first));
    }
    std::fs::remove_file(dir.path().join(untracked)).unwrap();
    std::fs::write(dir.path().join("file"), b"base\0data").unwrap();
    assert_eq!(changes(path).unwrap(), None);
}

#[test]
fn competing_triggers_share_lock_and_cannot_create_duplicate_or_empty_commits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    std::fs::write(dir.path().join("file"), "base").unwrap();
    let head = commit(dir.path(), "base");
    std::fs::write(dir.path().join("file"), "edit").unwrap();
    let automatic = lock(path).unwrap();
    assert!(
        try_lock(path).unwrap().is_none(),
        "manual trigger must wait"
    );
    let oid = commit_all(path, &head).unwrap();
    drop(automatic);
    let _manual = lock(path).unwrap();
    assert_eq!(commit_all(path, &head).unwrap(), oid);
    // A later write stays visible and starts its own quiet period.
    std::fs::write(dir.path().join("file"), "later edit").unwrap();
    assert!(changes(path).unwrap().is_some());
    assert_eq!(current(path).unwrap(), Some(oid));
}

fn commit(path: &Path, message: &str) -> String {
    git(path, &["add", "--all"]).unwrap();
    git(
        path,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            message,
        ],
    )
    .unwrap();
    git(path, &["rev-parse", "HEAD"]).unwrap()
}

fn factory_repository(path: &Path, oid: &str) -> PathBuf {
    let reference = format!("refs/factory/commits/{oid}");
    git(path, &["update-ref", &reference, oid]).unwrap();
    path.canonicalize().unwrap()
}

#[test]
fn canonical_repository_fetch_uses_local_transport_without_changing_checkout() {
    let source = tempfile::tempdir().unwrap();
    git(source.path(), &["init", "-b", "main"]).unwrap();
    std::fs::write(source.path().join("file"), "Factory content").unwrap();
    let head = commit(source.path(), "Factory initial");
    let repository = factory_repository(source.path(), &head);
    #[cfg(windows)]
    assert!(repository.to_str().unwrap().starts_with(r"\\?\"));
    let local = tempfile::tempdir().unwrap();
    let path = local.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    std::fs::write(local.path().join("draft"), "local edits").unwrap();

    for _ in 0..2 {
        import(path, &head, &repository).unwrap();
        assert_eq!(
            git(local.path(), &["rev-parse", "refs/factory/confirmed"]).unwrap(),
            head
        );
        assert!(contains(path, &head));
        assert_eq!(current(path).unwrap(), None);
        assert_eq!(
            std::fs::read_to_string(local.path().join("draft")).unwrap(),
            "local edits"
        );
        assert!(!local.path().join("file").exists());
        assert!(git(local.path(), &["remote"]).unwrap().is_empty());
    }
}

#[test]
fn folder_import_preserves_files_history_remotes_and_ignored_content() {
    for existing_git in [false, true] {
        let source = tempfile::tempdir().unwrap();
        git(source.path(), &["init", "-b", "main"]).unwrap();
        let head = commit(source.path(), "Factory initial");
        let repository = factory_repository(source.path(), &head);
        let local = tempfile::tempdir().unwrap();
        let path = local.path().to_str().unwrap();
        std::fs::write(local.path().join(".gitignore"), "private\n").unwrap();
        std::fs::write(local.path().join("private"), "ignored secret").unwrap();
        std::fs::write(local.path().join("file"), "original").unwrap();
        let original = if existing_git {
            git(local.path(), &["init", "-b", "existing-branch"]).unwrap();
            git(
                local.path(),
                &[
                    "remote",
                    "add",
                    "origin",
                    "https://example.invalid/repo.git",
                ],
            )
            .unwrap();
            Some(commit(local.path(), "Existing history"))
        } else {
            None
        };
        std::fs::write(local.path().join("file"), "local edits").unwrap();
        prepare_import(path, "main").unwrap();
        let _lock = lock(path).unwrap();
        import(path, &head, &repository).unwrap();
        attach_import_base(path, &head).unwrap();
        assert_eq!(
            std::fs::read_to_string(local.path().join("file")).unwrap(),
            "local edits"
        );
        let oid = commit_all(path, &head).unwrap();
        assert_eq!(
            git(local.path(), &["show", &format!("{oid}:file")]).unwrap(),
            "local edits"
        );
        assert!(git(local.path(), &["ls-files", "private"])
            .unwrap()
            .is_empty());
        assert_eq!(
            std::fs::read_to_string(local.path().join("private")).unwrap(),
            "ignored secret"
        );
        git(local.path(), &["merge-base", "--is-ancestor", &head, &oid]).unwrap();
        if let Some(original) = original {
            git(
                local.path(),
                &["merge-base", "--is-ancestor", &original, &oid],
            )
            .unwrap();
            assert_eq!(
                git(local.path(), &["branch", "--show-current"]).unwrap(),
                "existing-branch"
            );
            assert_eq!(
                git(local.path(), &["remote", "get-url", "origin"]).unwrap(),
                "https://example.invalid/repo.git"
            );
        }
        attach_import_base(path, &head).unwrap();
        assert_eq!(
            current(path).unwrap(),
            Some(oid.clone()),
            "Retries must not create another import commit"
        );
        git(
            source.path(),
            &[
                "-c",
                "protocol.file.allow=always",
                "fetch",
                super::super::git_path(local.path()).unwrap().as_ref(),
                &oid,
            ],
        )
        .unwrap();
        assert_eq!(
            git(source.path(), &["cat-file", "-t", &oid]).unwrap(),
            "commit"
        );
    }
}

#[test]
fn folder_import_refuses_to_attach_a_nonempty_factory_without_changing_local_files() {
    let source = tempfile::tempdir().unwrap();
    git(source.path(), &["init", "-b", "main"]).unwrap();
    std::fs::write(source.path().join("factory"), "content").unwrap();
    let head = commit(source.path(), "Not empty");
    let repository = factory_repository(source.path(), &head);
    let local = tempfile::tempdir().unwrap();
    let path = local.path().to_str().unwrap();
    std::fs::write(local.path().join("local"), "keep").unwrap();
    prepare_import(path, "main").unwrap();
    import(path, &head, &repository).unwrap();
    assert!(attach_import_base(path, &head).is_err());
    assert_eq!(current(path).unwrap(), None);
    assert_eq!(
        std::fs::read_to_string(local.path().join("local")).unwrap(),
        "keep"
    );
    assert!(!local.path().join("factory").exists());
}

#[test]
fn local_sync_initializes_empty_checkout_and_fast_forwards_without_commits() {
    let source = tempfile::tempdir().unwrap();
    git(source.path(), &["init", "-b", "main"]).unwrap();
    std::fs::write(source.path().join("file"), "base").unwrap();
    let base = commit(source.path(), "base");
    let repository = factory_repository(source.path(), &base);
    let target = tempfile::tempdir().unwrap();
    let path = target.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    assert_eq!(
        apply(path, &base, &repository).unwrap(),
        (Some(base.clone()), TargetPhase::Current)
    );
    assert_eq!(
        std::fs::read_to_string(target.path().join("file")).unwrap(),
        "base"
    );
    std::fs::write(source.path().join("file"), "new").unwrap();
    let next = commit(source.path(), "next");
    let repository = factory_repository(source.path(), &next);
    assert_eq!(
        apply(path, &next, &repository).unwrap(),
        (Some(next.clone()), TargetPhase::Current)
    );
    assert_eq!(current(path).unwrap(), Some(next));
    assert_eq!(
        git(target.path(), &["rev-list", "--count", "HEAD"]).unwrap(),
        "2"
    );
}

#[test]
fn automatic_sync_preserves_dirty_files_index_and_unsubmitted_commits() {
    let source = tempfile::tempdir().unwrap();
    git(source.path(), &["init", "-b", "main"]).unwrap();
    std::fs::write(source.path().join("file"), "base").unwrap();
    let base = commit(source.path(), "base");
    let target = tempfile::tempdir().unwrap();
    let path = target.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    apply(path, &base, &factory_repository(source.path(), &base)).unwrap();
    std::fs::write(source.path().join("file"), "Factory").unwrap();
    let next = commit(source.path(), "Factory");
    let repository = factory_repository(source.path(), &next);
    std::fs::write(target.path().join("file"), "local staged").unwrap();
    git(target.path(), &["add", "file"]).unwrap();
    std::fs::write(target.path().join("draft"), "local untracked").unwrap();
    let index = git(target.path(), &["write-tree"]).unwrap();
    assert_eq!(
        apply(path, &next, &repository).unwrap(),
        (Some(base.clone()), TargetPhase::LocalChanges)
    );
    assert_eq!(git(target.path(), &["write-tree"]).unwrap(), index);
    assert_eq!(
        std::fs::read_to_string(target.path().join("file")).unwrap(),
        "local staged"
    );
    assert_eq!(
        std::fs::read_to_string(target.path().join("draft")).unwrap(),
        "local untracked"
    );
    let local = commit(target.path(), "own work");
    assert_eq!(
        apply(path, &next, &repository).unwrap(),
        (Some(local.clone()), TargetPhase::LocalChanges)
    );
    assert_eq!(current(path).unwrap(), Some(local.clone()));
    assert!(
        contains(path, &next),
        "Read-only object fetch remains available on dirty/diverged copies"
    );
    assert_eq!(
        commit_all(path, &next).unwrap(),
        local,
        "Submitting divergence does not require a manual pull"
    );
}

#[test]
fn explicit_submit_commits_complete_working_state_but_not_ignored_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let root = path.to_str().unwrap();
    git(path, &["init", "-b", "main"]).unwrap();
    std::fs::write(path.join("deleted"), "old").unwrap();
    std::fs::write(path.join(".gitignore"), "secret\n").unwrap();
    let base = commit(path, "base");
    std::fs::remove_file(path.join("deleted")).unwrap();
    std::fs::write(path.join("new"), "new work").unwrap();
    std::fs::write(path.join("secret"), "never submit").unwrap();
    let oid = commit_all(root, &base).unwrap();
    assert_ne!(oid, base);
    assert!(git(path, &["cat-file", "-e", &format!("{oid}:new")]).is_ok());
    assert!(git(path, &["cat-file", "-e", &format!("{oid}:deleted")]).is_err());
    assert!(git(path, &["cat-file", "-e", &format!("{oid}:secret")]).is_err());
    assert_eq!(
        std::fs::read_to_string(path.join("secret")).unwrap(),
        "never submit"
    );
    assert_eq!(
        commit_all(root, &base).unwrap(),
        oid,
        "Retries do not manufacture another commit"
    );
}

#[test]
fn setup_and_lock_never_replace_existing_content_or_concurrent_work() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    std::fs::write(dir.path().join("keep"), "existing content").unwrap();
    assert!(prepare(path, "main").is_err());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("keep")).unwrap(),
        "existing content"
    );
    assert!(!dir.path().join(".git").exists());
    let empty = tempfile::tempdir().unwrap();
    let path = empty.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    let first = lock(path).unwrap();
    assert!(lock(path).is_err());
    drop(first);
    lock(path).expect("The checkout lock must be available after dropping its owner");
}

#[cfg(target_os = "linux")]
#[test]
fn dropping_checkout_lock_releases_it_with_a_duplicated_descriptor() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    let guard = lock(path).unwrap();
    // dup and fork both retain the same open file description. Hold a
    // duplicate to reproduce the interval between a concurrent fork and exec.
    let inherited = guard.file.try_clone().unwrap();
    assert!(
        lock(path).is_err(),
        "A live owner must exclude another checkout operation"
    );
    drop(guard);
    let next = lock(path).expect("A stale inherited descriptor must not extend ownership");
    drop(inherited);
    assert!(
        lock(path).is_err(),
        "Closing the inherited descriptor must not unlock the new owner"
    );
    drop(next);
}

#[test]
fn empty_factory_tree_is_a_valid_initial_checkout() {
    let source = tempfile::tempdir().unwrap();
    git(source.path(), &["init", "-b", "main"]).unwrap();
    let base = commit(source.path(), "empty base");
    let target = tempfile::tempdir().unwrap();
    let path = target.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    assert_eq!(
        apply(path, &base, &factory_repository(source.path(), &base)).unwrap(),
        (Some(base), TargetPhase::Current)
    );
}

#[test]
fn incoming_tracked_file_never_overwrites_an_ignored_local_file() {
    let source = tempfile::tempdir().unwrap();
    git(source.path(), &["init", "-b", "main"]).unwrap();
    std::fs::write(source.path().join(".gitignore"), "secret\n").unwrap();
    let base = commit(source.path(), "base");
    let target = tempfile::tempdir().unwrap();
    let path = target.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    apply(path, &base, &factory_repository(source.path(), &base)).unwrap();
    std::fs::write(target.path().join("secret"), "local secret").unwrap();
    std::fs::remove_file(source.path().join(".gitignore")).unwrap();
    std::fs::write(source.path().join("secret"), "Factory content").unwrap();
    let next = commit(source.path(), "incoming file");
    assert!(apply(path, &next, &factory_repository(source.path(), &next)).is_err());
    assert_eq!(current(path).unwrap(), Some(base));
    assert_eq!(
        std::fs::read_to_string(target.path().join("secret")).unwrap(),
        "local secret"
    );
}

#[test]
fn native_fetch_contains_exact_selected_commit_without_touching_branch_or_draft() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let root = path.to_str().unwrap();
    git(path, &["init", "-b", "main"]).unwrap();
    let commit = |msg| {
        git(
            path,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--allow-empty",
                "-m",
                msg,
            ],
        )
        .unwrap()
    };
    commit("base");
    let base = git(path, &["rev-parse", "HEAD"]).unwrap();
    assert_eq!(local_phase(root, &base).unwrap().1, TargetPhase::Current);
    commit("selected");
    let selected = git(path, &["rev-parse", "HEAD"]).unwrap();
    commit("later");
    let later = git(path, &["rev-parse", "HEAD"]).unwrap();
    std::fs::write(path.join("draft"), b"not committed").unwrap();
    assert_eq!(current(root).unwrap(), Some(later.clone()));
    assert_eq!(
        local_phase(root, &base).unwrap().1,
        TargetPhase::LocalChanges
    );
    let target = tempfile::tempdir().unwrap();
    let target_path = target.path().to_str().unwrap();
    prepare(target_path, "main").unwrap();
    import(target_path, &selected, &factory_repository(path, &selected)).unwrap();
    assert_eq!(
        git(target.path(), &["rev-parse", "refs/factory/confirmed"]).unwrap(),
        selected
    );
    assert_eq!(current(target_path).unwrap(), None);
    assert_eq!(git(path, &["rev-parse", "refs/heads/main"]).unwrap(), later);
    assert_eq!(std::fs::read(path.join("draft")).unwrap(), b"not committed");
}
