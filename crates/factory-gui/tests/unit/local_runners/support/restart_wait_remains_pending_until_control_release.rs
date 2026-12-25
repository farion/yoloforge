#[tokio::test]
async fn restart_wait_remains_pending_until_control_release() {
    let root = tempfile::tempdir().unwrap();
    let journal = fs::File::create(root.path().join("runner.lock")).unwrap();
    let control = fs::File::create(root.path().join("runner-control.lock")).unwrap();
    control.lock().unwrap();
    // The old Runner has already dropped its journal, but is still departing.
    drop(journal);
    let waiting = wait_for_runner_release(root.path());
    tokio::pin!(waiting);
    tokio::select! {
        biased;
        result = &mut waiting => panic!("Replacement started before control release: {result:?}"),
        _ = std::future::ready(()) => {}
    }
    drop(control);
    waiting.await.unwrap();
}
