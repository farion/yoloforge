// The real asynchronous storage worker remains active in GUI tests. Its data
// must never come from, or overwrite, the running developer's installation.
fn test_data_dir() -> Result<PathBuf> {
    static DIRECTORY: std::sync::LazyLock<tempfile::TempDir> = std::sync::LazyLock::new(|| {
        tempfile::tempdir().expect("isolated GUI test data directory")
    });
    Ok(DIRECTORY.path().to_path_buf())
}
