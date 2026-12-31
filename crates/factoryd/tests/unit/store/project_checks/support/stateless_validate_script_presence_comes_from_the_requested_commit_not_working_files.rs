#[test]
fn stateless_validate_script_presence_comes_from_the_requested_commit_not_working_files() {
    let repository = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .current_dir(repository.path())
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-b", "main"]);
    git(&["commit", "--allow-empty", "-m", "No validation yet"]);
    let absent = git(&["rev-parse", "HEAD"]);
    assert_eq!(validation_script(repository.path(), &absent), Some(false));
    std::fs::create_dir(repository.path().join(".factory")).unwrap();
    std::fs::write(
        repository.path().join(wire::SCRIPT),
        "#!/bin/bash\nexit 0\n",
    )
    .unwrap();
    assert_eq!(
        validation_script(repository.path(), &absent),
        Some(false),
        "Uncommitted files are not Factory content"
    );
    git(&["add", "."]);
    git(&["commit", "-m", "Add validation"]);
    let present = git(&["rev-parse", "HEAD"]);
    assert_eq!(validation_script(repository.path(), &present), Some(true));
    assert_eq!(validation_script(repository.path(), &absent), Some(false));
    std::fs::remove_file(repository.path().join(wire::SCRIPT)).unwrap();
    assert_eq!(
        validation_script(repository.path(), &present),
        Some(true),
        "Read the committed script, not local deletions"
    );
    assert_eq!(validation_script(repository.path(), &"f".repeat(40)), None);
    assert_eq!(validation_script(repository.path(), "invalid"), None);
}
