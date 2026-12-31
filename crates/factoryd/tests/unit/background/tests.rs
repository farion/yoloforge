use super::*;
use tokio::sync::Notify;

#[test]
fn stateless_background_deadlines_keep_due_snapshot_and_earliest_future() {
    let project = ProjectId::new();
    let item = |at| {
        (
            Work {
                project,
                snapshot: format!("snapshot-{at}"),
            },
            at,
        )
    };
    assert_eq!(due_work(vec![], 10).1, None);
    let (due, deadline) = due_work(vec![item(11), item(12)], 10);
    assert!(due.is_empty());
    assert_eq!(deadline, Some(11));
    let (due, deadline) = due_work(vec![item(10), item(12)], 10);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].snapshot, "snapshot-10");
    assert_eq!(deadline, Some(12));
}

#[tokio::test]
async fn stateless_empty_background_queue_waits_without_a_poll_timeout() {
    let channel = Notify::new();
    let idle = wait_for_change(channel.notified(), None);
    assert!(tokio::time::timeout(Duration::from_millis(20), idle)
        .await
        .is_err());
    channel.notify_one();
    tokio::time::timeout(
        Duration::from_millis(20),
        wait_for_change(channel.notified(), None),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn stateless_background_deadlines_and_changes_both_resume_work() {
    let channel = Notify::new();
    wait_for_change(channel.notified(), Some(crate::unix_ms().saturating_sub(1))).await;
    // A notification arriving between the durable read and awaiting is retained.
    let changed = channel.notified();
    channel.notify_one();
    tokio::time::timeout(
        Duration::from_millis(20),
        wait_for_change(changed, Some(crate::unix_ms() + 60_000)),
    )
    .await
    .unwrap();
}

#[test]
fn stateless_background_project_failures_are_isolated_but_global_cursors_remain_serial() {
    let rows = vec![
        Work {
            project: ProjectId::new(),
            snapshot: "first".into(),
        },
        Work {
            project: ProjectId::new(),
            snapshot: "second".into(),
        },
    ];
    for kind in [
        "scheduler",
        "orchestration",
        "supervisor",
        "purges",
        "tokens",
    ] {
        let groups = work_groups(kind, rows.clone());
        assert_eq!(groups.len(), 2, "{kind}");
        for (group, row) in groups.iter().zip(&rows) {
            assert_eq!(group.len(), 1);
            assert_eq!(group[0].snapshot, row.snapshot);
            assert_eq!(group[0].project, row.project);
        }
    }
    for kind in ["statistics", "decisions", "capacity", "desktop"] {
        assert!(KINDS.contains(&kind));
        assert_eq!(parallelism(kind), 1);
        let groups = work_groups(kind, rows.clone());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
    }
}

#[test]
fn stateless_failed_work_retries_without_consulting_normal_deadlines() {
    assert_eq!(
        next_deadline(true, 1234, || panic!("failed work must retry")).unwrap(),
        Some(2234)
    );
    for due in [None, Some(0), Some(8900)] {
        assert_eq!(next_deadline(false, 1234, || Ok(due)).unwrap(), due);
    }
    assert!(matches!(
        next_deadline(false, 1234, || Err(StoreError::Internal)),
        Err(StoreError::Internal)
    ));
}

#[tokio::test]
async fn stateless_background_notifications_are_scoped_and_reconnect_resumes_all_consumers() {
    use futures_util::FutureExt;
    let wakes = crate::work_wakeup::Wakeups::default();
    let capacity = wakes.background("capacity");
    let scheduler = wakes.background("scheduler");
    let capacity_changed = capacity.notified();
    let scheduler_changed = scheduler.notified();
    tokio::pin!(capacity_changed, scheduler_changed);
    capacity_changed.as_mut().enable();
    scheduler_changed.as_mut().enable();
    wakes.events.notify_waiters();
    assert!(capacity_changed.as_mut().now_or_never().is_none());
    assert!(scheduler_changed.as_mut().now_or_never().is_none());
    wakes.background("capacity").notify_one();
    assert!(capacity_changed.now_or_never().is_some());
    assert!(scheduler_changed.as_mut().now_or_never().is_none());
    wakes.background_all();
    assert!(scheduler_changed.now_or_never().is_some());
}

#[test]
fn stateless_late_snapshot_is_not_acknowledged_with_earlier_project_work() {
    let project = ProjectId::new();
    let row = |snapshot: &str, at| {
        (
            Work {
                project,
                snapshot: snapshot.into(),
            },
            at,
        )
    };
    let (due, deadline) = due_work(vec![row("committed", 9), row("late", 11)], 10);
    assert_eq!(deadline, Some(11));
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].snapshot, "committed");
    assert_eq!(due[0].project, project);
}
