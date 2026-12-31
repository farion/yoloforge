#[cfg(unix)]
#[test]
fn hanging_git_and_helpers_are_stopped_at_the_command_deadline() {
    let repository = tempfile::tempdir().unwrap();
    let started = Instant::now();
    let error = git_with_timeout(
        repository.path(),
        &["-c", "alias.factory-hang=!sleep 30", "factory-hang"],
        &[],
        Duration::from_millis(100),
    )
    .unwrap_err();
    assert!(error.to_string().contains("timed out"));
    assert!(started.elapsed() < Duration::from_secs(3));
}
