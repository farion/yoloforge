impl Worker {
    pub(super) fn idle_fixture() -> Self {
        let (requests, _) = mpsc::sync_channel(1);
        let (_, replies) = mpsc::sync_channel(1);
        Self { requests, replies, cancelled: Arc::new(AtomicBool::new(false)) }
    }
}

#[test]
fn image_viewer_missing_runtime_identifies_the_failed_tool() {
    let dir = tempfile::tempdir().unwrap();
    let mut missing = Command::new(dir.path().join("missing-vipsheader"));
    let error = run(&mut missing, dir.path(), &AtomicBool::new(false)).unwrap_err().to_string();
    assert!(error.contains("libvips") && error.contains("missing-vipsheader"), "{error}");
}
