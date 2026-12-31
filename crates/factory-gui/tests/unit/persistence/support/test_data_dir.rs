// Opt in only on the startup test's thread; other App fixtures use defaults.
thread_local! {
    static STARTUP_DIR: std::cell::OnceCell<tempfile::TempDir> = const { std::cell::OnceCell::new() };
}

pub(crate) fn use_default_test_settings() -> bool {
    STARTUP_DIR.with(|dir| dir.get().is_none())
}

// The real asynchronous storage worker remains active in GUI tests. Its data
// must never come from, or overwrite, the running developer's installation.
fn test_data_dir() -> Result<PathBuf> {
    static DIRECTORY: std::sync::LazyLock<tempfile::TempDir> =
        std::sync::LazyLock::new(|| tempfile::tempdir().expect("isolated GUI test data directory"));
    Ok(STARTUP_DIR.with(|dir| dir.get().unwrap_or_else(|| &DIRECTORY).path().to_path_buf()))
}
