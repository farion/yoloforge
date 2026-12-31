#[tokio::test]
async fn stateless_sync_events_coalesce_and_survive_running_work() {
    use std::future::Future;
    let work = SyncWork::default();
    let project = ProjectId::new();
    work.enqueue([project, project]);
    assert_eq!(work.next().await, BTreeSet::from([project]));
    // The first batch is still being processed when new events arrive.
    work.enqueue([project, project]);
    assert_eq!(work.next().await, BTreeSet::from([project]));
    // Even arbitrarily elapsed time cannot manufacture another batch.
    let mut next = std::pin::pin!(work.next());
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(next.as_mut().poll(cx).is_pending()))
            .await
    );
    work.enqueue([project]);
    assert_eq!(next.await, BTreeSet::from([project]));
}
