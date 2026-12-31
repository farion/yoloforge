use super::*;
use std::{cell::Cell, time::Duration};

#[test]
fn stateless_interrupt_revisions_are_independent_of_commands_and_other_runners() {
    let wakes = Wakeups::default();
    let runner = RunnerId::new();
    let other = RunnerId::new();
    let channel = wakes.interrupts.channel(runner);
    wakes.wake(runner);
    wakes.wake_all();
    wakes.interrupts.wake(other);
    assert_eq!(wakes.interrupts.revision(runner), 0);
    drop(channel);
    wakes.interrupts.wake(runner);
    assert_eq!(wakes.interrupts.revision(runner), 1);
    let _next = wakes.interrupts.channel(runner);
    assert_eq!(wakes.interrupts.revision(runner), 1);
    wakes.interrupts.wake_all();
    assert_eq!(
        wakes.interrupts.revision(runner),
        2,
        "DB reconnect reconciles interrupt inboxes"
    );
}

#[tokio::test]
async fn stateless_interrupt_receive_does_not_read_on_heartbeats_commands_or_general_events() {
    let wakes = Wakeups::default();
    let runner = RunnerId::new();
    let channel = wakes.interrupts.channel(runner);
    let cached = RevisionRead::<Vec<u8>>::default();
    let reads = Cell::new(0);
    let ready = Cell::new(false);
    let checks = Cell::new(0);
    let receive = receive_with_events(
        &channel,
        Some(&wakes.events),
        Instant::now() + Duration::from_secs(60),
        || async {
            checks.set(checks.get() + 1);
            cached.read(wakes.interrupts.revision(runner), || {
                reads.set(reads.get() + 1);
                Ok::<_, ()>(if ready.get() { vec![7] } else { vec![] })
            })
        },
        |ids, _| !ids.is_empty(),
    );
    tokio::pin!(receive);
    for _ in 0..3 {
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut receive)
                .await
                .is_err()
        );
        wakes.wake(runner);
        wakes.wake_all();
        wakes.events.notify_waiters();
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut receive)
            .await
            .is_err()
    );
    assert!(
        checks.get() > 1,
        "General events still revalidate authorization"
    );
    assert_eq!(
        reads.get(),
        1,
        "Only the initial inbox read is allowed without an interrupt"
    );
    ready.set(true);
    wakes.interrupts.wake(runner);
    assert_eq!(
        tokio::time::timeout(Duration::from_millis(100), &mut receive)
            .await
            .unwrap()
            .unwrap(),
        vec![7]
    );
    assert_eq!(reads.get(), 2);
}

#[tokio::test]
async fn stateless_interrupt_arriving_during_the_read_is_not_lost() {
    let wakes = Wakeups::default();
    let runner = RunnerId::new();
    let channel = wakes.interrupts.channel(runner);
    let cached = RevisionRead::<Vec<u8>>::default();
    let reads = Cell::new(0);
    let result = receive_with_events(
        &channel,
        Some(&wakes.events),
        Instant::now() + Duration::from_secs(60),
        || async {
            cached.read(wakes.interrupts.revision(runner), || {
                reads.set(reads.get() + 1);
                if reads.get() == 1 {
                    wakes.interrupts.wake(runner);
                    Ok::<_, ()>(vec![])
                } else {
                    Ok(vec![7])
                }
            })
        },
        |ids, _| !ids.is_empty(),
    );
    assert_eq!(
        tokio::time::timeout(Duration::from_millis(100), result)
            .await
            .unwrap()
            .unwrap(),
        vec![7]
    );
    assert_eq!(reads.get(), 2);
}

#[test]
fn stateless_failed_interrupt_reads_are_retried_and_successful_reads_are_cached() {
    let cached = RevisionRead::<Vec<u8>>::default();
    assert!(cached
        .read(1, || Err::<Vec<u8>, _>("connection lost"))
        .is_err());
    assert_eq!(cached.read(1, || Ok::<_, ()>(vec![7])).unwrap(), vec![7]);
    assert_eq!(
        cached
            .read::<()>(1, || panic!("No repeated SQL for unchanged revision"))
            .unwrap(),
        vec![7]
    );
}

#[tokio::test]
async fn stateless_interrupt_notification_only_resumes_the_target_runner_until_reconnect() {
    use futures_util::FutureExt;
    let wakes = Wakeups::default();
    let id = RunnerId::new();
    let target = wakes.interrupts.channel(id);
    let other = wakes.interrupts.channel(RunnerId::new());
    let a = target.notified();
    let b = other.notified();
    tokio::pin!(a, b);
    a.as_mut().enable();
    b.as_mut().enable();
    wakes.interrupts.wake(id);
    assert!(a.now_or_never().is_some());
    assert!(b.as_mut().now_or_never().is_none());
    wakes.interrupts.wake_all();
    assert!(b.now_or_never().is_some());
}

#[tokio::test]
async fn stateless_factory_interrupts_survive_idle_receivers_and_concurrent_wakes() {
    use futures_util::FutureExt;
    let wakes = Wakeups::default();
    let actor = crate::store::factory_merger::actor();
    let channel = wakes.interrupts.channel(actor);
    let receive = receive_with_events(
        &channel,
        None,
        Instant::now() + Duration::from_secs(60),
        || async { Ok::<_, ()>(wakes.interrupts.revision(actor)) },
        |revision, _| *revision != 0,
    );
    tokio::pin!(receive);
    assert!(receive.as_mut().now_or_never().is_none());
    wakes.wake(actor);
    wakes.interrupts.wake(RunnerId::new());
    assert!(receive.as_mut().now_or_never().is_none());
    wakes.interrupts.wake(actor);
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), receive)
            .await
            .unwrap()
            .unwrap(),
        1
    );
}
