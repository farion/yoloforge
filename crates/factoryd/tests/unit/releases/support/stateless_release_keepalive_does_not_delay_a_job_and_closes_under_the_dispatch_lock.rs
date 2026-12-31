#[tokio::test]
async fn stateless_release_keepalive_does_not_delay_a_job_and_closes_under_the_dispatch_lock() {
    assert!(
        LISTEN_SECONDS >= 10 && LISTEN_SECONDS < 15,
        "Readiness must refresh within release admission's 15-second window"
    );
    assert_eq!(release_wait_seconds(0), 3);
    assert_eq!(release_wait_seconds(20), LISTEN_SECONDS);
    assert_eq!(release_wait_seconds(u8::MAX), LISTEN_SECONDS);
    let (send, receive) = oneshot::channel();
    send.send(42).unwrap();
    let result = tokio::time::timeout(
        Duration::from_millis(100),
        receive_release(
            receive,
            async { panic!("A queued release must not wait for the timeout lock") },
            Duration::from_secs(LISTEN_SECONDS),
            std::future::pending(),
        ),
    )
    .await
    .unwrap();
    assert_eq!(result, Some(42));
    let (_send, receive) = oneshot::channel::<u8>();
    let closed = std::cell::Cell::new(false);
    assert_eq!(
        receive_release(
            receive,
            async { closed.set(true) },
            Duration::from_millis(1),
            std::future::pending()
        )
        .await,
        None
    );
    assert!(closed.get());
    let (_send, receive) = oneshot::channel::<u8>();
    let (wake, mut changed) = tokio::sync::watch::channel(0);
    wake.send_replace(1);
    assert_eq!(
        tokio::time::timeout(
            Duration::from_millis(100),
            receive_release(
                receive,
                async {},
                Duration::from_secs(LISTEN_SECONDS),
                async {
                    changed.changed().await.unwrap();
                }
            )
        )
        .await
        .unwrap(),
        None,
        "A changed synchronized head must refresh observations without waiting for the keepalive"
    );
}
