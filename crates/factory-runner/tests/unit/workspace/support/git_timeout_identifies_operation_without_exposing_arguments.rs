#[test]
fn git_timeout_identifies_operation_without_exposing_arguments() {
    let message = git_timeout_message(
        Path::new("/workspace"),
        &[
            "-c",
            "http.extraHeader=Authorization: secret",
            "fetch",
            "https://secret@host/repo",
        ],
        Duration::from_secs(60),
    );
    assert!(message.contains("Git fetch timed out after 60s in /workspace"));
    assert!(!message.contains("secret"));
}
