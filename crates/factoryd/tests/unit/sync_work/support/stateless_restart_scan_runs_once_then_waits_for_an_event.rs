#[tokio::test]
async fn stateless_restart_scan_runs_once_then_waits_for_an_event() {
    use std::future::Future;
    let projects = BTreeSet::from([ProjectId::new(), ProjectId::new()]);
    for _restart in 0..2 {
        let work = SyncWork::default();
        // The Store's startup scan seeds every project, not just the first page.
        work.enqueue(projects.clone());
        assert_eq!(work.next().await, projects);
        let mut idle = std::pin::pin!(work.next());
        for _ in 0..100 {
            assert!(
                std::future::poll_fn(|cx| std::task::Poll::Ready(
                    idle.as_mut().poll(cx).is_pending()
                ))
                .await
            );
        }
    }
}
