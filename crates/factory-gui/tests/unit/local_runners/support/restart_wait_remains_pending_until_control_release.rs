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

#[tokio::test]
async fn slow_shutdown_resumes_persisted_restart_after_catalog_yield() {
    let root = tempfile::tempdir().unwrap();
    let control = fs::File::create(root.path().join("runner-control.lock")).unwrap();
    control.lock().unwrap();
    let error = wait_for_runner_release(root.path()).await.unwrap_err();
    assert!(error.root_cause().is::<RestoreDeferred>());
    assert!(
        matches!(action_outcome(Err(error), "https://factory.example", false, true),
        Outcome::RetryRestore { server } if server == "https://factory.example")
    );
    let resume = await_runner_unlock(root.path());
    tokio::pin!(resume);
    tokio::select! {
        biased;
        result = &mut resume => panic!("Still draining: {result:?}"),
        _ = std::future::ready(()) => {}
    }
    drop(control);
    resume.await.unwrap();
}
