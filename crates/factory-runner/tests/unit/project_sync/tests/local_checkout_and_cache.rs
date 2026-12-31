#[test]
fn path_verification_accepts_a_moved_dirty_checkout_without_writing_it() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let old = root.join("old");
    let moved = root.join("moved");
    let managed = root.join("runner");
    fs::create_dir(&managed).unwrap();
    let base = checkout(&old);
    fs::write(old.join("base"), "not committed\n").unwrap();
    fs::rename(&old, &moved).unwrap();

    verify_personal_path(moved.to_str().unwrap(), &base, &managed).unwrap();
    assert!(verify_personal_path(old.to_str().unwrap(), &base, &managed).is_err());
    assert!(verify_personal_path(moved.to_str().unwrap(), &base, &root).is_err());
    assert!(verify_personal_path(moved.to_str().unwrap(), &"f".repeat(40), &managed).is_err());
    assert_eq!(
        tip(&moved, "refs/heads/main").as_deref(),
        Some(base.as_str())
    );
    assert_eq!(git(&moved, &["show", ":base"]).unwrap(), "base");
    assert_eq!(fs::read(moved.join("base")).unwrap(), b"not committed\n");
    assert!(tip(&moved, "refs/remotes/factory/main").is_none());
}

#[test]
fn personal_tracking_updates_only_the_factory_ref_and_rejects_an_unrelated_checkout() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let personal = root.join("personal");
    let base = checkout(&personal);
    let upstream = root.join(if cfg!(windows) {
        "upstream; repo"
    } else {
        "upstream: repo"
    });
    git_bulk(
        &root,
        &[
            "clone",
            "--",
            &git_path(&personal).unwrap(),
            &git_path(&upstream).unwrap(),
        ],
    )
    .unwrap();
    git(&upstream, &["config", "user.name", "Test"]).unwrap();
    git(&upstream, &["config", "user.email", "test@example.com"]).unwrap();
    let confirmed = commit_file(&upstream, "confirmed", "factory\n");
    let local = commit_file(&personal, "local", "private\n");
    fs::write(personal.join("base"), "staged\n").unwrap();
    git(&personal, &["add", "base"]).unwrap();
    fs::write(personal.join("base"), "draft\n").unwrap();
    update_personal_tracking(personal.to_str().unwrap(), &upstream, "main", &confirmed).unwrap();
    assert_eq!(
        tip(&personal, "refs/remotes/factory/main"),
        Some(confirmed.clone())
    );
    assert_eq!(tip(&personal, "HEAD"), Some(local));
    assert_eq!(git(&personal, &["show", ":base"]).unwrap(), "staged");
    assert_eq!(fs::read(personal.join("base")).unwrap(), b"draft\n");
    let other = root.join("other");
    checkout(&other);
    git(&other, &["checkout", "--orphan", "unrelated"]).unwrap();
    git(&other, &["commit", "-m", "different root"]).unwrap();
    let unrelated = tip(&other, "HEAD");
    assert_ne!(unrelated, Some(base));
    assert!(
        update_personal_tracking(other.to_str().unwrap(), &upstream, "main", &confirmed).is_err()
    );
    assert!(tip(&other, "refs/remotes/factory/main").is_none());
    assert!(git(&other, &["cat-file", "-e", &confirmed]).is_err());
    assert!(!other.join(".git/objects/info/alternates").exists());
    assert_eq!(tip(&other, "HEAD"), unrelated);
    assert_eq!(git(&other, &["status", "--porcelain"]).unwrap(), "");
}

#[test]
fn sync_project_folder_diagnostics_distinguish_missing_plain_and_nested_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Projekt mit Leerzeichen");
    let raw = path.to_str().unwrap();
    assert!(format!("{:#}", local_path(raw).unwrap_err()).contains("Ordner fehlt auf dem Runner"));
    fs::create_dir(&path).unwrap();
    assert!(format!("{:#}", local_path(raw).unwrap_err()).contains("Git erkennt keinen Checkout"));
    fs::remove_dir(&path).unwrap();
    checkout(&path);
    assert_eq!(local_path(raw).unwrap(), path.canonicalize().unwrap());
    let nested = path.join("unterordner");
    fs::create_dir(&nested).unwrap();
    assert!(
        format!("{:#}", local_path(nested.to_str().unwrap()).unwrap_err())
            .contains("Checkout-Hauptordner")
    );
}

#[test]
fn sync_updates_checked_out_main_but_preserves_feature_branches_and_dirty_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let local = root.join("local");
    let base = checkout(&local);
    let upstream = root.join("upstream");
    git_bulk(
        &root,
        &[
            "clone",
            "--",
            &git_path(&local).unwrap(),
            &git_path(&upstream).unwrap(),
        ],
    )
    .unwrap();
    git(&upstream, &["config", "user.name", "Test"]).unwrap();
    git(&upstream, &["config", "user.email", "test@example.com"]).unwrap();
    let head = commit_file(&upstream, "reviewer", "formatted\n");
    fs::write(local.join("base"), "uncommitted\n").unwrap();
    assert!(align(&local, &upstream, "main", &head, None).is_err());
    assert_eq!(tip(&local, "HEAD").unwrap(), base);
    assert_eq!(
        fs::read_to_string(local.join("base")).unwrap(),
        "uncommitted\n"
    );
    fs::write(local.join("base"), "base\n").unwrap();
    align(&local, &upstream, "main", &head, None).unwrap();
    assert_eq!(tip(&local, "HEAD").unwrap(), head);
    assert_eq!(
        fs::read_to_string(local.join("reviewer")).unwrap(),
        "formatted\n"
    );
    fs::write(local.join("notes.txt"), "untracked draft\n").unwrap();
    align(&local, &upstream, "main", &head, None).unwrap();
    assert_eq!(
        fs::read_to_string(local.join("notes.txt")).unwrap(),
        "untracked draft\n"
    );
    fs::write(
        local.join("reviewer"),
        "old or locally edited representation\n",
    )
    .unwrap();
    assert!(
        align(&local, &upstream, "main", &head, None).is_err(),
        "Matching refs alone do not prove that the local checkout reflects main"
    );
    fs::write(local.join("reviewer"), "formatted\n").unwrap();
    git(&local, &["checkout", "-b", "feature"]).unwrap();
    fs::write(local.join("base"), "feature draft\n").unwrap();
    let next = commit_file(&upstream, "next", "next\n");
    align(&local, &upstream, "main", &next, None).unwrap();
    assert_eq!(tip(&local, "refs/heads/main").unwrap(), next);
    assert_eq!(tip(&local, "HEAD").unwrap(), head);
    assert_eq!(
        git(&local, &["symbolic-ref", "--short", "HEAD"]).unwrap(),
        "feature"
    );
    assert_eq!(
        fs::read_to_string(local.join("base")).unwrap(),
        "feature draft\n"
    );
    assert!(!local.join("next").exists());
    let legacy = root.join("legacy.git");
    git_bulk(
        &root,
        &[
            "clone",
            "--bare",
            "--",
            &git_path(&local).unwrap(),
            &git_path(&legacy).unwrap(),
        ],
    )
    .unwrap();
    let linked = root.join("linked-main");
    git_bulk(
        &legacy,
        &["worktree", "add", &git_path(&linked).unwrap(), "main"],
    )
    .unwrap();
    let latest = commit_file(&upstream, "latest", "latest\n");
    align(&legacy, &upstream, "main", &latest, None).unwrap();
    assert_eq!(tip(&legacy, "refs/heads/main").unwrap(), latest);
    assert_eq!(tip(&linked, "HEAD").unwrap(), latest);
    assert_eq!(
        fs::read_to_string(linked.join("latest")).unwrap(),
        "latest\n"
    );
    assert!(
        git(&linked, &["status", "--porcelain"]).unwrap().is_empty(),
        "Updating a bare legacy ref must not leave a checked-out main with a stale index"
    );
    // Even ignored incoming paths must never be overwritten.
    fs::write(legacy.join("info/exclude"), "incoming\n").unwrap();
    fs::write(linked.join("incoming"), "ignored local data\n").unwrap();
    let obstructed = commit_file(&upstream, "incoming", "remote data\n");
    assert!(align(&legacy, &upstream, "main", &obstructed, None).is_err());
    assert_eq!(tip(&linked, "HEAD").unwrap(), latest);
    assert_eq!(
        fs::read_to_string(linked.join("incoming")).unwrap(),
        "ignored local data\n"
    );
}

#[test]
fn sync_cache_retains_displaced_commits_without_duplicate_backup_writes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let local = root.join("local");
    let base = checkout(&local);
    let head = commit_file(&local, "next", "new shared main\n");
    for already_pinned in [false, true] {
        let cache = root.join(format!("cache-{already_pinned}"));
        #[cfg(windows)]
        let cache = {
            let mut path = cache;
            while path.as_os_str().len() < 210 {
                path.push("runner-private-project-cache");
            }
            path
        };
        init(&cache, &head).unwrap();
        fetch(&cache, &local, &format!("{head}:refs/heads/main")).unwrap();
        git(&cache, &["update-ref", "refs/heads/main", &base]).unwrap();
        git(&cache, &["update-ref", APPLIED, &base]).unwrap();
        pin_sync_commit(&cache, &head).unwrap();
        let pin = format!("refs/factory/commits/{base}");
        let pin_lock = cache.join(format!("{pin}.lock"));
        if already_pinned {
            pin_sync_commit(&cache, &base).unwrap();
            fs::write(&pin_lock, format!("{base}\n")).unwrap();
        }
        // Reproduce the interrupted old backup write. Neither stale nor
        // active locks on that obsolete duplicate may gate canonical sync.
        let backup = cache.join(format!("refs/yoloforge/sync-backups/{base}"));
        let backup_lock = backup.with_extension("lock");
        fs::create_dir_all(backup_lock.parent().unwrap()).unwrap();
        fs::write(&backup_lock, format!("{base}\n")).unwrap();
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        let active_lock = options.open(&backup_lock).unwrap();
        align_cache(&cache, "main", &head, Some(&base), Some(&base), None).unwrap();
        align_cache(&cache, "main", &head, Some(&head), Some(&head), None).unwrap();
        assert_eq!(tip(&cache, "refs/heads/main").as_ref(), Some(&head));
        assert_eq!(tip(&cache, APPLIED).as_ref(), Some(&head));
        assert_eq!(
            tip(&cache, &pin).as_ref(),
            Some(&base),
            "Displaced commits remain retained"
        );
        drop(active_lock);
        assert_eq!(
            fs::read_to_string(&backup_lock).unwrap(),
            format!("{base}\n")
        );
        assert!(!backup.exists(), "No redundant backup reference is created");
        if already_pinned {
            assert_eq!(
                fs::read_to_string(&pin_lock).unwrap(),
                format!("{base}\n"),
                "An existing immutable pin is never rewritten or its lock deleted"
            );
        }
    }
}

#[test]
fn sync_cache_never_silently_rewinds_an_unmerged_or_concurrently_published_main() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let local = root.join("local");
    let base = checkout(&local);
    let head = commit_file(&local, "published", "keep me\n");
    let cache = root.join("cache");
    init(&cache, &head).unwrap();
    fetch(&cache, &local, &format!("{head}:refs/heads/main")).unwrap();
    git(&cache, &["update-ref", APPLIED, &base]).unwrap();
    assert!(align_cache(&cache, "main", &base, Some(&head), Some(&base), None).is_err());
    assert_eq!(tip(&cache, "refs/heads/main").unwrap(), head);
    assert!(
        align_cache(&cache, "main", &head, Some(&base), Some(&base), None).is_err(),
        "CAS must reject a publication that raced the sync pass"
    );
    assert_eq!(tip(&cache, "refs/heads/main").unwrap(), head);
    assert_eq!(tip(&cache, APPLIED).unwrap(), base);
    align_cache(&cache, "main", &head, Some(&head), Some(&base), None).unwrap();
    assert_eq!(tip(&cache, APPLIED).unwrap(), head);
}

#[cfg(windows)]
#[test]
fn reviewed_native_fetch_reads_parent_objects_from_long_windows_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let mut source = fs::canonicalize(tmp.path()).unwrap();
    while source.as_os_str().len() < 210 {
        source.push("runner-project-sync-cache");
    }
    fs::create_dir_all(&source).unwrap();
    let source = fs::canonicalize(source).unwrap();
    let base = seed(&source).unwrap();
    let tree = git(&source, &["rev-parse", &format!("{base}^{{tree}}")]).unwrap();
    let head = git_env(
        &source,
        &["commit-tree", &tree, "-p", &base, "-m", "Reviewed snapshot"],
        &[
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@example.com"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_COMMITTER_EMAIL", "test@example.com"),
        ],
    )
    .unwrap();
    git(&source, &["update-ref", "refs/heads/main", &head]).unwrap();
    let destination = fs::canonicalize(tmp.path()).unwrap().join("received");
    init(&destination, &head).unwrap();
    fetch(&destination, &source, &head).unwrap();
    assert_eq!(
        git(&destination, &["rev-parse", &format!("{head}^")]).unwrap(),
        base
    );
    git(
        &destination,
        &["cat-file", "-e", &format!("{base}^{{commit}}")],
    )
    .unwrap();
}
