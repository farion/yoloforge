use super::*;
use std::{cell::Cell, time::Duration};

#[tokio::test]
async fn stateless_inbox_authorization_reuses_unchanged_work_and_keeps_real_inputs_live() {
    let queues = Wakeups::default();
    let runner = RunnerId::new();
    let work = queues.channel(runner);
    let auth = queues.background("auth");
    let reads = Cell::new(0);
    let authorizations = Cell::new(0);
    let cache = RevisionRead::<bool>::default();
    let receive = receive_scheduled_with_events(
        &work,
        Some(&auth),
        Instant::now() + Duration::from_secs(60),
        |_| async {
            authorizations.set(authorizations.get() + 1);
            let revision = queues.revision(runner);
            let value = cache.read(revision, || {
                reads.set(reads.get() + 1);
                Ok::<_, ()>(revision > 0)
            })?;
            Ok::<_, ()>((value, None))
        },
        |ready, _| *ready,
    );
    tokio::pin!(receive);
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut receive)
            .await
            .is_err()
    );
    queues.events.notify_waiters();
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut receive)
            .await
            .is_err()
    );
    assert_eq!(authorizations.get(), 1);
    auth.notify_waiters();
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut receive)
            .await
            .is_err()
    );
    assert_eq!(authorizations.get(), 2);
    assert_eq!(reads.get(), 1);
    queues.wake(runner);
    assert!(tokio::time::timeout(Duration::from_millis(100), receive)
        .await
        .unwrap()
        .unwrap());
    assert_eq!(reads.get(), 2);
}

#[tokio::test]
async fn stateless_factory_execution_resumes_on_work_or_cleanup_during_read_but_not_public_events()
{
    use futures_util::FutureExt;
    for cleanup_first in [true, false] {
        let wakes = Wakeups::default();
        let runner = crate::store::factory_merger::actor();
        let work = wakes.channel(runner);
        let cleanup = wakes.background("queue:session");
        let reads = Cell::new(0);
        let receive = receive_with_events(
            &work,
            Some(&cleanup),
            Instant::now() + Duration::from_secs(60),
            || async {
                reads.set(reads.get() + 1);
                Ok::<_, ()>(reads.get())
            },
            |count, _| *count > 1,
        );
        tokio::pin!(receive);
        assert!(receive.as_mut().now_or_never().is_none());
        wakes.events.notify_waiters();
        assert!(receive.as_mut().now_or_never().is_none());
        assert_eq!(reads.get(), 1);
        if cleanup_first {
            wakes.background("queue:session").notify_one();
        } else {
            wakes.wake(runner);
        }
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), receive)
                .await
                .unwrap()
                .unwrap(),
            2
        );
    }
}

#[tokio::test]
async fn stateless_queue_work_arriving_during_cached_authorization_is_not_lost() {
    let channel = Notify::new();
    let access = Notify::new();
    let initial = Cell::new(true);
    let result = receive_scheduled_with_events(
        &channel,
        Some(&access),
        Instant::now() + Duration::from_secs(60),
        |cause| {
            let (channel, access, initial) = (&channel, &access, &initial);
            async move {
                if initial.replace(false) {
                    access.notify_waiters();
                }
                if cause == ReadCause::Access {
                    channel.notify_waiters();
                }
                Ok::<_, ()>((cause == ReadCause::Work, None))
            }
        },
        |ready, _| *ready,
    );
    assert!(tokio::time::timeout(Duration::from_millis(100), result)
        .await
        .unwrap()
        .unwrap());
}

#[tokio::test]
async fn stateless_queue_access_changes_revalidate_without_becoming_new_work() {
    let queues = Wakeups::default();
    let channel = queues.background("queue:runtime");
    let access = queues.background("auth");
    let reads = Cell::new(0);
    let checks = Cell::new(0);
    let receive = receive_scheduled_with_events(
        &channel,
        Some(&access),
        Instant::now() + Duration::from_secs(60),
        |cause| {
            let (reads, checks) = (&reads, &checks);
            async move {
                checks.set(checks.get() + 1);
                if cause != ReadCause::Access {
                    reads.set(reads.get() + 1);
                }
                Ok::<_, ()>((reads.get() > 1, None))
            }
        },
        |ready, _| *ready,
    );
    tokio::pin!(receive);
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut receive)
            .await
            .is_err()
    );
    queues.events.notify_waiters();
    queues.background("queue:release").notify_waiters();
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut receive)
            .await
            .is_err()
    );
    assert_eq!(reads.get(), 1);
    access.notify_waiters();
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut receive)
            .await
            .is_err()
    );
    assert_eq!(reads.get(), 1);
    assert_eq!(checks.get(), 2);
    channel.notify_waiters();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut receive)
            .await
            .unwrap()
            .unwrap()
    );
    assert_eq!(reads.get(), 2);
}

#[tokio::test]
async fn stateless_display_updates_do_not_resume_maintenance_or_revalidate_credentials() {
    use futures_util::FutureExt;
    let wakes = Wakeups::default();
    let runner = RunnerId::new();
    let work = wakes.channel(runner);
    for key in [
        "auth",
        "orchestration",
        "queue:session",
        "queue:runtime",
        "queue:release",
        "queue:input-purge",
    ] {
        let channel = wakes.background(key);
        let changed = channel.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        wakes.events.notify_waiters();
        wakes.background("desktop").notify_one();
        assert!(changed.as_mut().now_or_never().is_none(), "{key}");
        wakes.background(key).notify_one();
        assert!(changed.now_or_never().is_some(), "{key}");
    }
    assert_eq!(wakes.revision(runner), 0);
    assert!(work.notified().now_or_never().is_none());
}
