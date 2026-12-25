use super::*;
#[test]
fn occupied_mapping_lock_and_failed_clone_leave_existing_entries_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let mapping = tmp.path().join("repos.json");
    let original =
        serde_json::to_vec(&serde_json::json!({ProjectId::new().to_string():"/existing"}))
            .unwrap();
    fs::write(&mapping, &original).unwrap();
    let lock = File::create(tmp.path().join("repos.json.lock")).unwrap();
    lock.lock().unwrap();
    let dest = tmp.path().join("clone");
    assert!(setup(
        RepositoryCommand::Clone {
            project: ProjectId::new(),
            destination: dest.clone(),
            repositories: mapping.clone()
        },
        "/missing-source",
        "main"
    )
    .is_err());
    assert!(!dest.exists());
    drop(lock);
    assert!(setup(
        RepositoryCommand::Clone {
            project: ProjectId::new(),
            destination: dest,
            repositories: mapping.clone()
        },
        tmp.path().join("missing").to_str().unwrap(),
        "main"
    )
    .is_err());
    assert_eq!(fs::read(mapping).unwrap(), original);
}
#[test]
fn clone_fetch_preserves_dirty_checkout_and_mapping_never_retargets() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("source");
    fs::create_dir(&source).unwrap();
    git(Some(&source), &["init", "-b", "main"]).unwrap();
    git(
        Some(&source),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.test",
            "commit",
            "--allow-empty",
            "-m",
            "initial",
        ],
    )
    .unwrap();
    let id = ProjectId::new();
    let mapping = tmp.path().join("repos.json");
    let dest = tmp.path().join("checkout");
    setup(
        RepositoryCommand::Clone {
            project: id,
            destination: dest.clone(),
            repositories: mapping.clone(),
        },
        source.to_str().unwrap(),
        "main",
    )
    .unwrap();
    fs::write(dest.join("dirty"), "keep me").unwrap();
    git(
        Some(&dest),
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ],
    )
    .unwrap();
    let head = git(Some(&dest), &["rev-parse", "HEAD"]).unwrap();
    git(
        Some(&source),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.test",
            "commit",
            "--allow-empty",
            "-m",
            "next",
        ],
    )
    .unwrap();
    setup(
        RepositoryCommand::Fetch {
            project: id,
            repositories: mapping.clone(),
        },
        "unused",
        "main",
    )
    .unwrap();
    assert_eq!(git(Some(&dest), &["rev-parse", "HEAD"]).unwrap(), head);
    assert_ne!(
        git(Some(&dest), &["rev-parse", "refs/remotes/origin/main"]).unwrap(),
        head
    );
    assert_eq!(fs::read_to_string(dest.join("dirty")).unwrap(), "keep me");
    let before = fs::read(&mapping).unwrap();
    assert!(setup(
        RepositoryCommand::Register {
            project: id,
            directory: source.clone(),
            repositories: mapping.clone()
        },
        "unused",
        "main"
    )
    .is_err());
    assert_eq!(fs::read(&mapping).unwrap(), before);
    assert!(setup(
        RepositoryCommand::Clone {
            project: ProjectId::new(),
            destination: dest.clone(),
            repositories: mapping.clone()
        },
        source.to_str().unwrap(),
        "main"
    )
    .is_err());
    setup(
        RepositoryCommand::Register {
            project: id,
            directory: dest,
            repositories: mapping,
        },
        "unused",
        "main",
    )
    .unwrap();
}
