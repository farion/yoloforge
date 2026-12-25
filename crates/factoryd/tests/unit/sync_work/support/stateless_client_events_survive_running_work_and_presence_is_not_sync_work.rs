#[tokio::test]
async fn stateless_client_events_survive_running_work_and_presence_is_not_sync_work() {
    use std::future::Future;
    let work=SyncWork::default();
    let mut events=work.subscribe();
    let before=*events.borrow_and_update();
    work.desktop_connected(RequestId::new());
    assert!(!events.has_changed().unwrap());
    // Queue bookkeeping and checkout reports do not ask clients to recalculate.
    work.enqueue([ProjectId::new()]);
    let _=work.next().await;
    assert!(!events.has_changed().unwrap());
    // Commits during a client's processing coalesce, but remain observable.
    work.signal();
    work.signal();
    events.changed().await.unwrap();
    assert_ne!(*events.borrow_and_update(),before);
    assert!(!events.has_changed().unwrap());
    let mut idle=std::pin::pin!(work.next());
    assert!(std::future::poll_fn(|cx|std::task::Poll::Ready(idle.as_mut().poll(cx).is_pending())).await);
}
