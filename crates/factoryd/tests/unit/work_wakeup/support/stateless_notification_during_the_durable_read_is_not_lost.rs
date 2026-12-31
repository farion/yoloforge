#[tokio::test]
async fn stateless_notification_during_the_durable_read_is_not_lost() {
    let channel = Notify::new();
    let reads = std::cell::Cell::new(0);
    let result = tokio::time::timeout(
        std::time::Duration::from_millis(50),
        receive_with_events(
            &channel,
            None,
            Instant::now() + std::time::Duration::from_secs(20),
            || async {
                reads.set(reads.get() + 1);
                if reads.get() == 1 {
                    channel.notify_waiters();
                }
                Ok::<_, ()>(reads.get())
            },
            |_, woken| woken,
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(result, 2);
}
