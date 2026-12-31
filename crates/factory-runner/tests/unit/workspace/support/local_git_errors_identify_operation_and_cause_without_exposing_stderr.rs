#[test]
fn local_git_errors_identify_operation_and_cause_without_exposing_stderr() {
    for (diagnostic, reason) in [
        (
            "fatal: cannot open secret-token: Filename too long",
            "path length limit",
        ),
        (
            "fatal: '$GIT_DIR' too big secret-token",
            "path length limit",
        ),
        ("fatal: bad object secret-token", "object or revision"),
        (
            "fatal: Needed a single revision",
            "revision missing or ambiguous",
        ),
        (
            "fatal: not a git repository: secret-token",
            "not a Git repository",
        ),
        (
            "fatal: secret-token: No space left on device",
            "no space left on device",
        ),
        (
            "fatal: ambiguous argument 'secret-token': unknown revision",
            "object or revision",
        ),
        (
            "fatal: detected dubious ownership secret-token",
            "ownership rejected",
        ),
        ("fatal: secret-token: Permission denied", "access denied"),
        (
            "fatal: Unable to create 'secret-token/index.lock': File exists.",
            "locked",
        ),
        ("fatal: secret-token", "local Git command failed"),
    ] {
        let message = local_git_failure_message(
            Path::new("/workspace"),
            &["bundle", "create"],
            Some(128),
            diagnostic.as_bytes(),
        );
        assert!(message.contains("Git bundle failed (exit 128)"));
        assert!(message.contains(reason), "{message}");
        assert!(message.contains("/workspace"));
        assert!(!message.contains("secret-token"));
    }
}
