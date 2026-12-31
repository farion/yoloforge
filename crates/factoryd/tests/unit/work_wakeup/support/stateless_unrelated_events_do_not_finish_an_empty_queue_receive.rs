#[tokio::test]
async fn stateless_unrelated_events_do_not_finish_an_empty_queue_receive() {
    let channel = Notify::new();
    let calls = std::cell::Cell::new(0);
    let receive = receive_with_events(
        &channel,
        None,
        Instant::now() + std::time::Duration::from_secs(20),
        || async {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                channel.notify_waiters();
            }
            Ok::<_, ()>(Vec::<u8>::new())
        },
        |work, _| !work.is_empty(),
    );
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), receive)
            .await
            .is_err()
    );
    assert_eq!(calls.get(), 2);
}
