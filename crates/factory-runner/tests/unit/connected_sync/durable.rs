use super::*;

#[tokio::test]
async fn durable_sync_keeps_inflight_work_and_quiet_state_through_disconnect() {
    let (connection, status) = watch::channel(Some(registration()));
    let (started, mut attempts) = mpsc::unbounded_channel();
    let (finish, finished) = tokio::sync::oneshot::channel();
    let slots = Arc::new(AtomicUsize::new(0));
    let task = spawn_durable(status, {
        let slots = slots.clone();
        move |mut connection| async move {
            slots.fetch_add(1, Ordering::SeqCst);
            let _slot = Slot(slots);
            started.send("started").unwrap();
            connection.wait_for(Option::is_none).await.unwrap();
            started.send("offline").unwrap();
            connection.wait_for(Option::is_some).await.unwrap();
            finished.await.unwrap();
            started.send("completed").unwrap();
        }
    });
    assert_eq!(attempts.recv().await, Some("started"));
    connection.send_replace(None);
    assert_eq!(attempts.recv().await, Some("offline"));
    assert_eq!(
        slots.load(Ordering::SeqCst),
        1,
        "network loss does not cancel Git work"
    );
    connection.send_replace(Some(registration()));
    finish.send(()).unwrap();
    assert_eq!(attempts.recv().await, Some("completed"));
    drop(task);
}
