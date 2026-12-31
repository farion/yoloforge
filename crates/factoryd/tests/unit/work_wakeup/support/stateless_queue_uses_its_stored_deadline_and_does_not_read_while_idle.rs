#[tokio::test]
async fn stateless_queue_uses_its_stored_deadline_and_does_not_read_while_idle() {
    let channel = Notify::new();
    let calls = std::cell::Cell::new(0);
    let due = Instant::now() + std::time::Duration::from_millis(20);
    let result = tokio::time::timeout(
        std::time::Duration::from_millis(200),
        receive_scheduled(
            &channel,
            Instant::now() + std::time::Duration::from_secs(20),
            || async {
                calls.set(calls.get() + 1);
                let ready = Instant::now() >= due;
                Ok::<_, ()>((ready, (!ready).then_some(due)))
            },
            |ready, _| *ready,
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(result);
    assert_eq!(
        calls.get(),
        2,
        "Only the initial read and the actual job deadline may read the queue"
    );
}
