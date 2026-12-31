use super::*;
use crate::checkout;

#[test]
fn repository_corruption_is_distinct_from_network_permissions_and_locks() {
    for message in [
        "fatal: bad object HEAD",
        "fatal: Not a valid commit name aaaa",
        "warning: unable to find all commit-graph files",
        "fatal: bad tree object aaaa",
        "remote: not our ref aaaa",
        "fatal: not a git repository",
    ] {
        assert!(damaged_objects(message), "{message}");
    }
    for message in [
        "fatal: could not read Username",
        "fatal: Authentication failed",
        "fatal: Unable to create index.lock: File exists",
        "Failed to connect",
        "Permission denied",
        "fatal: could not parse config file",
    ] {
        assert!(!damaged_objects(message), "{message}");
    }
}

fn repository() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    checkout::prepare(root.to_str().unwrap(), "main").unwrap();
    std::fs::write(root.join("file"), "base").unwrap();
    checkout::git(root, &["add", "."]).unwrap();
    checkout::git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "base",
        ],
    )
    .unwrap();
    let head = checkout::current(root.to_str().unwrap()).unwrap().unwrap();
    (dir, head)
}

#[test]
fn verification_detects_missing_tree_even_when_commit_object_exists() {
    let (dir, head) = repository();
    let tree = checkout::git(dir.path(), &["rev-parse", "HEAD^{tree}"]).unwrap();
    std::fs::remove_file(
        dir.path()
            .join(".git/objects")
            .join(&tree[..2])
            .join(&tree[2..]),
    )
    .unwrap();
    assert!(checkout::contains(dir.path().to_str().unwrap(), &head));
    assert!(verify(dir.path().to_str().unwrap(), &head).is_err());
}

#[test]
fn graph_rebuild_preserves_dirty_index_branch_and_files() {
    let (dir, head) = repository();
    let root = dir.path();
    std::fs::write(root.join("file"), "staged").unwrap();
    checkout::git(root, &["add", "file"]).unwrap();
    std::fs::write(root.join("file"), "unstaged").unwrap();
    let index = std::fs::read(root.join(".git/index")).unwrap();
    checkout::git(root, &["config", "core.commitGraph", "false"]).unwrap();
    rebuild_graph(root.to_str().unwrap()).unwrap();
    verify(root.to_str().unwrap(), &head).unwrap();
    assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), index);
    assert_eq!(
        std::fs::read_to_string(root.join("file")).unwrap(),
        "unstaged"
    );
    assert_eq!(
        checkout::git(root, &["symbolic-ref", "--short", "HEAD"]).unwrap(),
        "main"
    );
    assert_eq!(
        checkout::current(root.to_str().unwrap()).unwrap(),
        Some(head)
    );
    assert_eq!(
        checkout::git(root, &["config", "core.commitGraph"]).unwrap(),
        "false"
    );
    assert!(root
        .join(".git/objects/info/commit-graphs/commit-graph-chain")
        .is_file());
}

#[test]
fn shared_git_commands_respect_native_long_checkout_root_support() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = dir.path().to_path_buf();
    for _ in 0..15 {
        root.push("runner-long-checkout-path");
    }
    std::fs::create_dir_all(&root).unwrap();
    let path = root.to_str().unwrap();
    assert!(path.len() > 300);
    // core.longpaths covers paths *inside* a repository, not Git's startup
    // discovery of its own overlong root/config (git-for-windows/git#3372).
    // Use Git itself as the capability oracle, not the OS name or a skipped
    // test. A Git version that supports this root must pass the positive path.
    let control = native_git_version(dir.path(), dir.path());
    assert!(
        control.status.success(),
        "Native Git control failed: {}",
        String::from_utf8_lossy(&control.stderr)
    );
    let native = native_git_version(dir.path(), &root);
    if !native.status.success() {
        assert!(
            cfg!(windows),
            "Native Git must support long roots on this platform"
        );
        let diagnostic = String::from_utf8_lossy(&native.stderr);
        assert!(
            diagnostic.contains("cannot change to") && diagnostic.contains("Filename too long"),
            "Only Git's explicit startup path limit is an unsupported capability: {diagnostic}"
        );
        let error = checkout::prepare(path, "main").unwrap_err();
        assert!(
            error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.raw_os_error() == Some(267))
                || error.to_string().contains("Filename too long"),
            "Unexpected failure: {error:#}"
        );
        assert!(
            !root.join(".git").exists(),
            "Unsupported roots must not be partially initialized"
        );
        let existing = root.join("user-work");
        std::fs::write(&existing, "preserve").unwrap();
        assert!(checkout::prepare_import(path, "main").is_err());
        assert_eq!(std::fs::read_to_string(existing).unwrap(), "preserve");
        assert!(
            !root.join(".git").exists(),
            "Failed imports must preserve the existing directory"
        );
        return;
    }
    checkout::prepare(path, "main").unwrap();
    checkout::git(
        &root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "base",
        ],
    )
    .unwrap();
    let head = checkout::current(path).unwrap().unwrap();
    rebuild_graph(path).unwrap();
    verify(path, &head).unwrap();
}

fn native_git_version(cwd: &std::path::Path, root: &std::path::Path) -> std::process::Output {
    let mut native = std::process::Command::new("git");
    for (key, _) in std::env::vars_os().filter(|(key, _)| key.to_string_lossy().starts_with("GIT_"))
    {
        native.env_remove(key);
    }
    native
        .current_dir(cwd)
        .env("LC_ALL", "C")
        .args(["-c", "core.longpaths=true", "-C"])
        .arg(crate::git_path(root).unwrap().as_ref())
        .arg("version")
        .output()
        .unwrap()
}

#[test]
fn shared_git_commands_preserve_long_file_paths_and_dirty_contents() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.to_str().unwrap();
    checkout::prepare(path, "main").unwrap();
    let mut relative = std::path::PathBuf::new();
    for _ in 0..15 {
        relative.push("runner-long-checkout-path");
    }
    std::fs::create_dir_all(root.join(&relative)).unwrap();
    relative.push("file");
    let file = root.join(&relative);
    assert!(file.as_os_str().len() > 300);
    std::fs::write(&file, "base").unwrap();
    checkout::git(root, &["add", "."]).unwrap();
    checkout::git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "long file paths",
        ],
    )
    .unwrap();
    let head = checkout::current(path).unwrap().unwrap();
    let relative = crate::git_path(&relative).unwrap();
    assert_eq!(
        checkout::git(root, &["show", &format!("HEAD:{relative}")]).unwrap(),
        "base"
    );
    std::fs::write(&file, "staged").unwrap();
    checkout::git(root, &["add", "."]).unwrap();
    std::fs::write(&file, "unstaged").unwrap();
    let untracked = file.with_file_name("new-file");
    std::fs::write(&untracked, "new").unwrap();
    let index = std::fs::read(root.join(".git/index")).unwrap();
    let status = checkout::git(root, &["status", "--porcelain", "--untracked-files=all"]).unwrap();
    rebuild_graph(path).unwrap();
    verify(path, &head).unwrap();
    assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), index);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "unstaged");
    assert_eq!(std::fs::read_to_string(untracked).unwrap(), "new");
    assert_eq!(
        checkout::git(root, &["status", "--porcelain", "--untracked-files=all"]).unwrap(),
        status
    );
    assert_eq!(
        checkout::git(root, &["symbolic-ref", "--short", "HEAD"]).unwrap(),
        "main"
    );
    assert_eq!(checkout::current(path).unwrap(), Some(head));
}
