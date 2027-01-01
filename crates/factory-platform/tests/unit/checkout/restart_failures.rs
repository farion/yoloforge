use super::*;
use std::time::Instant;

#[test]
fn manual_request_survives_restart_and_commit_before_upload_without_waiting_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    let base = commit(dir.path(), "base");
    std::fs::write(dir.path().join("file"), "manual content").unwrap();
    let scope = "project/runner";
    QuietPeriod::request_now(path, scope).unwrap();
    let mut restarted = QuietPeriod::default();
    let observed = pending_contents(path, &base, scope).unwrap();
    restarted
        .observe_saved(path, scope, observed, Instant::now(), 1_000)
        .unwrap();
    assert!(restarted.deadline(Instant::now(), false).is_none());
    let oid = commit_runner(path, &base).unwrap();
    let fingerprint = pending_contents(path, &base, scope).unwrap().unwrap();
    restarted.committed(path, scope, fingerprint).unwrap();
    let mut restarted = QuietPeriod::default();
    restarted
        .observe_saved(path, scope, Some(fingerprint), Instant::now(), 2_000)
        .unwrap();
    assert!(restarted.deadline(Instant::now(), false).is_none());
    assert_eq!(current(path).unwrap(), Some(oid));
    restarted.finish_request(path, scope).unwrap();
    std::fs::write(dir.path().join("file"), "later content").unwrap();
    restarted
        .observe_saved(
            path,
            scope,
            pending_contents(path, &base, scope).unwrap(),
            Instant::now(),
            3_000,
        )
        .unwrap();
    assert!(
        restarted.deadline(Instant::now(), false).is_some(),
        "later edits have their own quiet period"
    );
}

#[test]
fn porcelain_hash_keeps_staged_content_renames_deletions_and_untracked_paths() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    prepare(path, "main").unwrap();
    std::fs::write(dir.path().join("before"), "base").unwrap();
    commit(dir.path(), "base");
    git(dir.path(), &["mv", "before", "after"]).unwrap();
    let renamed = changes(path).unwrap().unwrap();
    std::fs::write(dir.path().join("after"), "edited after rename").unwrap();
    let edited = changes(path).unwrap().unwrap();
    assert_ne!(renamed, edited);
    git(dir.path(), &["add", "--all"]).unwrap();
    std::fs::write(dir.path().join("after"), "base").unwrap();
    assert_ne!(
        changes(path).unwrap(),
        Some(renamed),
        "the staged blob is part of content identity"
    );
    std::fs::remove_file(dir.path().join("after")).unwrap();
    let deleted = changes(path).unwrap();
    // Windows does not allow line breaks in file names.
    let untracked = if cfg!(windows) {
        "new file"
    } else {
        "new\nfile"
    };
    std::fs::write(dir.path().join(untracked), "untracked").unwrap();
    assert_ne!(changes(path).unwrap(), deleted);
}
