#[test]
fn git_large_output_preserves_complete_blobs_and_keeps_statistics_bounded() {
    let directory = tempfile::tempdir().unwrap();
    let repository = directory.path();
    git(repository, &["init"]).unwrap();
    let content = format!("{}\nlast line\n", "large blob\n".repeat(900_000));
    assert!(content.len() > 8 * 1024 * 1024);
    let object = git_input(
        repository,
        &["hash-object", "-w", "--stdin"],
        content.as_bytes(),
    )
    .unwrap();
    assert_eq!(git_blob(repository, &object).unwrap(), content);
    let error = statistics_blob(repository, &object)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Git cat-file output exceeds inspection limit of 8388608 bytes"),
        "{error}"
    );
    assert!(error.contains(&repository.display().to_string()), "{error}");
    assert!(
        !error.contains("large blob"),
        "Do not expose blob contents in diagnostics"
    );
}
