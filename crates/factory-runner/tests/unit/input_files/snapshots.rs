use super::*;
use crate::workspace::{git, git_env, git_path};

fn snapshot_workspace() -> tempfile::TempDir {
    let dir = workspace();
    let path = dir.path();
    git(path, &["config", "user.name", "Test"]).unwrap();
    git(path, &["config", "user.email", "test@example.com"]).unwrap();
    git(
        path,
        &[
            "config",
            "filter.snapshot-test.clean",
            "printf '%s\\n' %f >> filter.log; cat",
        ],
    )
    .unwrap();
    git(path, &["config", "filter.snapshot-test.smudge", "cat"]).unwrap();
    git(path, &["config", "filter.snapshot-test.required", "true"]).unwrap();
    fs::write(
        path.join(".gitattributes"),
        "*.asset filter=snapshot-test\n",
    )
    .unwrap();
    fs::write(path.join(".gitignore"), "filter.log\n*.ignored\n").unwrap();
    for (name, contents) in [
        ("unchanged.asset", "unchanged asset"),
        ("edited.asset", "original asset"),
        ("source.txt", "original source"),
        ("deleted.txt", "delete me"),
        ("assumed.txt", "assumed original"),
        ("skipped.txt", "skipped original"),
    ] {
        let file = path.join(name);
        fs::write(&file, contents).unwrap();
        // Avoid Git's racy-index protection legitimately rehashing a file
        // written in the same timestamp tick as the index.
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(
                std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000),
            ))
            .unwrap();
    }
    git(path, &["add", "--all"]).unwrap();
    git(path, &["commit", "-m", "base"]).unwrap();
    fs::write(path.join("filter.log"), "").unwrap();
    dir
}

fn index_path(workspace: &Path) -> std::path::PathBuf {
    git(
        workspace,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )
    .unwrap()
    .into()
}

#[test]
fn snapshot_retries_skip_unchanged_clean_filters_but_process_changed_assets() {
    let dir = snapshot_workspace();
    let path = dir.path();
    let index = index_path(path);
    let original = fs::read(&index).unwrap();
    let head = git(path, &["rev-parse", "HEAD"]).unwrap();
    let expected = git(path, &["rev-parse", "HEAD^{tree}"]).unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let pending = temporary.path().join("index");
    let pending = git_path(&pending).unwrap();
    let env = [("GIT_INDEX_FILE", pending.as_ref())];
    for _ in 0..2 {
        stage_snapshot(path, &env).unwrap();
        assert_eq!(git_env(path, &["write-tree"], &env).unwrap(), expected);
        assert_eq!(fs::read_to_string(path.join("filter.log")).unwrap(), "");
        assert_eq!(fs::read(&index).unwrap(), original);
    }
    fs::write(path.join("edited.asset"), "changed asset contents").unwrap();
    stage_snapshot(path, &env).unwrap();
    let tree = git_env(path, &["write-tree"], &env).unwrap();
    assert_eq!(
        git(path, &["show", &format!("{tree}:edited.asset")]).unwrap(),
        "changed asset contents"
    );
    let filtered = fs::read_to_string(path.join("filter.log")).unwrap();
    assert!(!filtered.is_empty());
    assert!(filtered.lines().all(|file| file == "edited.asset"));
    assert_eq!(fs::read(&index).unwrap(), original);
    assert_eq!(git(path, &["rev-parse", "HEAD"]).unwrap(), head);
}

#[test]
fn snapshot_captures_working_files_including_hidden_changes_without_mutating_agent_index() {
    let dir = snapshot_workspace();
    let path = dir.path();
    fs::write(path.join("source.txt"), "staged source").unwrap();
    fs::write(path.join("staged-new.txt"), "staged new").unwrap();
    git(path, &["add", "--", "source.txt", "staged-new.txt"]).unwrap();
    fs::write(path.join("source.txt"), "unstaged source").unwrap();
    fs::write(path.join("staged-new.txt"), "unstaged new").unwrap();
    fs::remove_file(path.join("deleted.txt")).unwrap();
    fs::write(path.join("untracked.txt"), "untracked contents").unwrap();
    fs::write(path.join("local.ignored"), "not part of review").unwrap();
    git(path, &["update-index", "--assume-unchanged", "assumed.txt"]).unwrap();
    git(path, &["update-index", "--skip-worktree", "skipped.txt"]).unwrap();
    fs::write(path.join("assumed.txt"), "changed assumed contents").unwrap();
    fs::write(path.join("skipped.txt"), "changed skipped contents").unwrap();
    let index = index_path(path);
    let original = fs::read(&index).unwrap();
    let head = git(path, &["rev-parse", "HEAD"]).unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let pending = temporary.path().join("index");
    let pending = git_path(&pending).unwrap();
    let env = [("GIT_INDEX_FILE", pending.as_ref())];
    stage_snapshot(path, &env).unwrap();
    let tree = git_env(path, &["write-tree"], &env).unwrap();
    for (name, expected) in [
        ("source.txt", "unstaged source"),
        ("staged-new.txt", "unstaged new"),
        ("untracked.txt", "untracked contents"),
        ("assumed.txt", "changed assumed contents"),
        ("skipped.txt", "changed skipped contents"),
        ("unchanged.asset", "unchanged asset"),
    ] {
        assert_eq!(
            git(path, &["show", &format!("{tree}:{name}")]).unwrap(),
            expected
        );
        assert_eq!(fs::read_to_string(path.join(name)).unwrap(), expected);
    }
    for name in ["deleted.txt", "local.ignored", "filter.log"] {
        assert!(git(path, &["ls-tree", &tree, "--", name])
            .unwrap()
            .is_empty());
    }
    assert_eq!(fs::read_to_string(path.join("filter.log")).unwrap(), "");
    assert!(!path.join("deleted.txt").exists());
    assert_eq!(fs::read(&index).unwrap(), original);
    assert_eq!(git(path, &["rev-parse", "HEAD"]).unwrap(), head);
}

#[test]
fn snapshot_detects_same_size_edits_in_the_original_index_timestamp_tick() {
    let dir = snapshot_workspace();
    let path = dir.path();
    git(path, &["config", "core.trustctime", "false"]).unwrap();
    let index = index_path(path);
    let modified = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    fs::File::options()
        .write(true)
        .open(&index)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(modified))
        .unwrap();
    fs::write(path.join("source.txt"), "modified source").unwrap();
    fs::File::options()
        .write(true)
        .open(path.join("source.txt"))
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(modified))
        .unwrap();
    let original = fs::read(&index).unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let pending = temporary.path().join("index");
    let pending = git_path(&pending).unwrap();
    let env = [("GIT_INDEX_FILE", pending.as_ref())];
    stage_snapshot(path, &env).unwrap();
    let tree = git_env(path, &["write-tree"], &env).unwrap();
    assert_eq!(
        git(path, &["show", &format!("{tree}:source.txt")]).unwrap(),
        "modified source"
    );
    assert_eq!(fs::read(&index).unwrap(), original);
}

#[test]
fn snapshot_without_an_existing_index_keeps_it_absent() {
    let dir = snapshot_workspace();
    let path = dir.path();
    let index = index_path(path);
    fs::remove_file(&index).unwrap();
    fs::write(path.join("source.txt"), "working source").unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let pending = temporary.path().join("index");
    let pending = git_path(&pending).unwrap();
    let env = [("GIT_INDEX_FILE", pending.as_ref())];
    stage_snapshot(path, &env).unwrap();
    let tree = git_env(path, &["write-tree"], &env).unwrap();
    assert_eq!(
        git(path, &["show", &format!("{tree}:source.txt")]).unwrap(),
        "working source"
    );
    assert!(!index.exists());
}

#[test]
fn snapshot_uses_the_linked_worktree_index_without_changing_either_index() {
    let dir = snapshot_workspace();
    let main = dir.path();
    let linked = tempfile::tempdir().unwrap();
    let linked_path = git_path(linked.path()).unwrap();
    git(
        main,
        &["worktree", "add", "--detach", linked_path.as_ref(), "HEAD"],
    )
    .unwrap();
    let path = linked.path();
    git(path, &["update-index", "--split-index"]).unwrap();
    fs::write(path.join("source.txt"), "linked worktree source").unwrap();
    let main_index = index_path(main);
    let linked_index = index_path(path);
    let original_main = fs::read(&main_index).unwrap();
    let original_linked = fs::read(&linked_index).unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let pending = temporary.path().join("index");
    let pending = git_path(&pending).unwrap();
    let env = [("GIT_INDEX_FILE", pending.as_ref())];
    stage_snapshot(path, &env).unwrap();
    let tree = git_env(path, &["write-tree"], &env).unwrap();
    assert_eq!(
        git(path, &["show", &format!("{tree}:source.txt")]).unwrap(),
        "linked worktree source"
    );
    assert_eq!(
        fs::read_to_string(main.join("source.txt")).unwrap(),
        "original source"
    );
    assert_eq!(fs::read(&main_index).unwrap(), original_main);
    assert_eq!(fs::read(&linked_index).unwrap(), original_linked);
}

#[test]
fn snapshot_rejects_the_original_index_before_changing_it() {
    let dir = snapshot_workspace();
    let path = dir.path();
    let index = index_path(path);
    let original = fs::read(&index).unwrap();
    fs::write(path.join("source.txt"), "working source").unwrap();
    let index = git_path(&index).unwrap();
    let env = [("GIT_INDEX_FILE", index.as_ref())];
    assert!(stage_snapshot(path, &env).is_err());
    assert_eq!(fs::read(index.as_ref()).unwrap(), original);
}
