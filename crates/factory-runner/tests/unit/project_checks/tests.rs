use super::*;

#[tokio::test]
async fn validation_output_batches_preserve_all_text_without_one_request_per_line() {
    let (sender, mut receiver) = mpsc::channel(128);
    let expected = (0..100)
        .map(|i| format!("Zeile {i}: äöü\n"))
        .collect::<Vec<_>>();
    for line in &expected {
        sender.send(line.as_bytes().to_vec()).await.unwrap();
    }
    drop(sender);
    let first = receiver.recv().await.unwrap();
    assert_eq!(output_batch(&mut receiver, first).await, expected.concat());
    assert!(receiver.recv().await.is_none());
}

#[tokio::test]
async fn validation_output_batches_stay_within_the_existing_wire_limit() {
    let (sender, mut receiver) = mpsc::channel(16);
    let raw = vec![0xff; 8192];
    for _ in 0..8 {
        sender.send(raw.clone()).await.unwrap();
    }
    drop(sender);
    let mut output = String::new();
    while let Some(first) = receiver.recv().await {
        let batch = output_batch(&mut receiver, first).await;
        assert!(batch.len() <= 64 * 1024);
        output.push_str(&batch);
    }
    assert_eq!(output, String::from_utf8_lossy(&raw).repeat(8));
}

#[tokio::test]
async fn validation_bash_uses_relative_script_and_preserves_failures() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("checkout with spaces");
    std::fs::create_dir_all(root.join(".factory")).unwrap();
    for code in [0, 7] {
        std::fs::write(
            root.join(wire::SCRIPT),
            format!("printf 'validation fixture\\n'\nprintf 'diagnostic\\n' >&2\nexit {code}\n"),
        )
        .unwrap();
        let mut command = validation_command(&root);
        assert_eq!(
            command.as_std().get_args().collect::<Vec<_>>(),
            vec![
                std::ffi::OsStr::new("--"),
                std::ffi::OsStr::new(wire::SCRIPT)
            ]
        );
        assert_eq!(command.as_std().get_current_dir(), Some(root.as_path()));
        let output = command.output().await.unwrap();
        assert_eq!(
            output.status.code(),
            Some(code),
            "Bash stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("validation fixture"));
        assert!(String::from_utf8_lossy(&output.stderr).contains("diagnostic"));
    }
}

#[test]
fn lease_and_reporting_failures_request_an_automatic_retry_not_code_repair() {
    let error = anyhow::Error::new(ValidationInterrupted("Factory unavailable".into()))
        .context("Cannot publish validation output");
    let update = execution_error(42, &error);
    assert_eq!(update.offset, 42);
    assert_eq!(update.state(), Ok("interrupted"));
    assert_eq!(update.exit_code, None);
    assert!(!update.script_error);
    assert!(update.log.contains("Factory unavailable"));
    let setup = execution_error(
        0,
        &anyhow::anyhow!("Missing ordinary tracked .factory/validate.sh"),
    );
    assert_eq!(setup.state(), Ok("script_error"));
    assert_eq!(setup.exit_code, Some(2));
}
#[test]
fn validation_workspace_is_an_exact_isolated_commit_and_preserves_checkout_edits() {
    let directory = tempfile::tempdir().unwrap();
    let repo = directory.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    let git = |args: &[&str]| crate::workspace::git(&repo, args).unwrap();
    git(&["init", "--quiet"]);
    git(&["config", "user.name", "Test"]);
    git(&["config", "user.email", "test@example.com"]);
    std::fs::write(repo.join("value"), "committed").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "fixture"]);
    let oid = git(&["rev-parse", "HEAD"]);
    std::fs::write(repo.join("value"), "uncommitted").unwrap();
    let before = git(&["worktree", "list", "--porcelain"]);
    let checkout = prepare(&repo, &oid, directory.path()).unwrap();
    let source = checkout.directory.path().join("source");
    assert!(source.join(".git").is_file());
    let common = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
    assert_eq!(
        crate::workspace::git(&source, &common).unwrap(),
        git(&common)
    );
    assert!(
        !source.join(".git/hooks").exists(),
        "Validation must not copy Git templates"
    );
    assert_eq!(
        std::fs::read_to_string(source.join("value")).unwrap(),
        "committed"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("value")).unwrap(),
        "uncommitted"
    );
    drop(checkout);
    assert_eq!(git(&["worktree", "list", "--porcelain"]), before);
}

#[test]
fn validation_releases_partial_checkout_before_storage_retry() {
    let fallback = tempfile::tempdir().unwrap();
    let first = std::cell::OnceCell::new();
    let directory = validation_directory(fallback.path(), |directory| {
        let source = directory.path().join("source");
        if first.set(source.clone()).is_ok() {
            std::fs::create_dir(source)?;
            return Err(std::io::Error::from(std::io::ErrorKind::StorageFull).into());
        }
        assert!(!first.get().unwrap().parent().unwrap().exists());
        assert!(source.starts_with(fallback.path()));
        std::fs::create_dir(source)?;
        Ok(directory)
    })
    .unwrap();
    assert!(directory.path().join("source").is_dir());
}
