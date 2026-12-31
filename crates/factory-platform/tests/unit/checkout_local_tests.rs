use super::*;
use crate::checkout::git;

#[test]
fn identical_inflight_downloads_share_the_completed_git_source_only() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("same-commit.lock");
    let mut owner = FetchLock::join(&path).unwrap();
    let independent = FetchLock::join(&temp.path().join("different-commit.lock")).unwrap();
    let file = File::options().read(true).write(true).open(&path).unwrap();
    let source = temp.path().join("source");
    let destination = temp.path().join("destination");
    for repo in [&source, &destination] {
        std::fs::create_dir(repo).unwrap();
        git(repo, &["init", "--bare"]).unwrap();
    }
    let tree = git(&source, &["mktree"]).unwrap();
    let oid = git(
        &source,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit-tree",
            &tree,
            "-m",
            "Confirmed",
        ],
    )
    .unwrap();
    git(&source, &["update-ref", "refs/heads/main", &oid]).unwrap();
    std::thread::scope(|scope| {
        let peer = scope.spawn(|| FetchLock::join_file(&path, file).unwrap());
        owner.downloaded(source.to_str().unwrap(), &oid).unwrap();
        drop(owner);
        let mut next = peer.join().unwrap();
        assert!(next.fetch_local(destination.to_str().unwrap(), &[], &oid));
    });
    drop(independent);
    assert!(!path.exists());
    assert!(checkout::contains(destination.to_str().unwrap(), &oid));
}

#[test]
fn attachment_cache_is_not_a_project_change_or_part_of_submissions() {
    use crate::checkout::{changes, commit_runner, has_project_changes};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = root.to_str().unwrap();
    git(root, &["init", "-b", "main"]).unwrap();
    git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "Initial",
        ],
    )
    .unwrap();
    let head = git(root, &["rev-parse", "HEAD"]).unwrap();
    std::fs::create_dir(root.join(".factory-inputs")).unwrap();
    std::fs::write(root.join(".factory-inputs/.owner"), "marker").unwrap();
    git(root, &["add", ".factory-inputs/.owner"]).unwrap();
    std::fs::write(root.join(".factory-inputs/00.png"), "private").unwrap();
    assert_eq!(changes(path).unwrap(), None);
    assert!(!has_project_changes(root).unwrap());
    std::fs::write(root.join("project.txt"), "work").unwrap();
    assert!(changes(path).unwrap().is_some());
    commit_runner(path, &head).unwrap();
    assert_eq!(
        git(root, &["ls-tree", "-r", "--name-only", "HEAD"]).unwrap(),
        "project.txt"
    );
    assert_eq!(
        git(root, &["diff", "--cached", "--name-only"]).unwrap(),
        ".factory-inputs/.owner"
    );
    assert_eq!(changes(path).unwrap(), None);
}

#[test]
fn concurrent_copies_reuse_the_first_download_for_the_same_head() {
    let temp = tempfile::tempdir().unwrap();
    let lock = temp.path().join("project.lock");
    let mut first = FetchLock::open(&lock).unwrap();
    assert!(
        FetchLock::open(&lock).is_err(),
        "an independent checkout must not queue behind a download"
    );
    let source = temp.path().join("checkout");
    std::fs::create_dir(&source).unwrap();
    git(&source, &["init", "-b", "main"]).unwrap();
    git(
        &source,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "Approved",
        ],
    )
    .unwrap();
    let oid = git(&source, &["rev-parse", "HEAD"]).unwrap();
    let other = File::options().read(true).write(true).open(&lock).unwrap();
    assert!(matches!(
        other.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    first.downloaded(source.to_str().unwrap(), &oid).unwrap();
    drop(first);
    for (name, kind) in [("runner", "--bare"), ("desktop", "-q")] {
        let target = temp.path().join(name);
        std::fs::create_dir(&target).unwrap();
        git(&target, &["init", kind]).unwrap();
        let mut next = FetchLock::open(&lock).unwrap();
        assert!(next.fetch_local(target.to_str().unwrap(), &[], &oid));
        assert!(!next.fetch_local(target.to_str().unwrap(), &[], &"a".repeat(40)));
    }
}

#[test]
fn local_transfer_fetches_only_the_approved_commit_without_files_branches_or_tags() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    let target = temp.path().join("target");
    std::fs::create_dir(&source).unwrap();
    std::fs::create_dir(&target).unwrap();
    for path in [&source, &target] {
        git(path, &["init", "-b", "main"]).unwrap();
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
                "Initial",
            ],
        )
        .unwrap();
    }
    let before = git(&target, &["rev-parse", "HEAD"]).unwrap();
    std::fs::write(source.join("finished.txt"), "Finished").unwrap();
    git(&source, &["add", "."]).unwrap();
    git(
        &source,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "Finished",
        ],
    )
    .unwrap();
    let oid = git(&source, &["rev-parse", "HEAD"]).unwrap();
    std::fs::write(source.join("unfinished.txt"), "Not approved").unwrap();
    std::fs::write(target.join("user.txt"), "Keep").unwrap();
    let sources = vec![source.to_string_lossy().into_owned()];
    assert!(fetch_confirmed(target.to_str().unwrap(), &sources, &oid));
    assert_eq!(git(&target, &["rev-parse", "HEAD"]).unwrap(), before);
    assert!(!target.join("finished.txt").exists());
    assert!(!target.join("unfinished.txt").exists());
    assert_eq!(
        std::fs::read_to_string(target.join("user.txt")).unwrap(),
        "Keep"
    );
    assert!(git(&target, &["tag", "--list"]).unwrap().is_empty());
    assert!(!fetch_confirmed(
        target.to_str().unwrap(),
        &sources,
        &"1".repeat(40)
    ));
}
