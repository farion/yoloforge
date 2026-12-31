use super::*;
use std::{cell::Cell, time::Duration};

#[tokio::test]
async fn stateless_work_and_authorization_notifications_during_the_read_both_survive() {
    for secondary in [false, true] {
        let primary = Notify::new();
        let events = Notify::new();
        let calls = Cell::new(0);
        let result = tokio::time::timeout(
            Duration::from_millis(200),
            receive_with_events(
                &primary,
                Some(&events),
                Instant::now() + Duration::from_secs(60),
                || async {
                    calls.set(calls.get() + 1);
                    if calls.get() == 1 {
                        if secondary {
                            events.notify_waiters();
                        } else {
                            primary.notify_waiters();
                        }
                    }
                    Ok::<_, ()>(calls.get() > 1)
                },
                |ready, _| *ready,
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(result);
        assert_eq!(calls.get(), 2);
    }
}

#[tokio::test]
async fn stateless_two_notification_sources_do_not_add_an_idle_sampling_loop() {
    let primary = Notify::new();
    let events = Notify::new();
    let calls = Cell::new(0);
    let result = tokio::time::timeout(
        Duration::from_millis(20),
        receive_with_events(
            &primary,
            Some(&events),
            Instant::now() + Duration::from_secs(3600),
            || async {
                calls.set(calls.get() + 1);
                Ok::<_, ()>(false)
            },
            |ready, _| *ready,
        ),
    )
    .await;
    assert!(result.is_err());
    assert_eq!(
        calls.get(),
        1,
        "Only the initial durable read is allowed while idle"
    );
}
