impl Worker {
    pub(super) fn idle_fixture() -> Self {
        let (requests, _) = mpsc::sync_channel(1);
        let (_, replies) = mpsc::sync_channel(1);
        Self { requests, replies, cancelled: Arc::new(AtomicBool::new(false)) }
    }
}
