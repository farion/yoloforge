use super::*;
use std::sync::{atomic::AtomicUsize, Mutex};
use std::time::Duration;

#[tokio::test]
async fn stateless_failed_project_retries_only_missing_steps_without_blocking_healthy_projects() {
    let bad = ProjectId::new();
    let healthy = ProjectId::new();
    let stalled = ProjectId::new();
    let work = Arc::new(crate::sync_work::SyncWork::default());
    work.enqueue([bad, healthy, stalled]);
    let stopping = Arc::new(AtomicBool::new(false));
    let wakeup = Arc::new(tokio::sync::Notify::new());
    let resume = Arc::new(tokio::sync::Notify::new());
    let attempts = Arc::new(Mutex::new(Vec::new()));
    let calls = Arc::new(AtomicUsize::new(0));
    let (send, mut receive) = tokio::sync::mpsc::unbounded_channel();
    let worker = tokio::spawn(drive(
        {
            let work = work.clone();
            move || {
                let work = work.clone();
                async move { work.next().await }
            }
        },
        {
            let attempts = attempts.clone();
            let calls = calls.clone();
            let resume = resume.clone();
            move |id, done| {
                let attempts = attempts.clone();
                let calls = calls.clone();
                let resume = resume.clone();
                let send = send.clone();
                async move {
                    attempts.lock().unwrap().push((id, done));
                    if id == stalled {
                        resume.notified().await;
                    }
                    let result = if id == bad && calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        [false, true, true]
                    } else {
                        [true; 3]
                    };
                    send.send((id, result)).unwrap();
                    result
                }
            }
        },
        stopping.clone(),
        wakeup.clone(),
    ));
    let mut healthy_done = false;
    let mut recovered = false;
    tokio::time::timeout(Duration::from_secs(3), async {
        while !healthy_done || !recovered {
            let (id, done) = receive.recv().await.unwrap();
            healthy_done |= id == healthy;
            recovered |= id == bad && done == [true; 3];
        }
    })
    .await
    .unwrap();
    let attempts = attempts.lock().unwrap().clone();
    assert_eq!(attempts.iter().filter(|(id, _)| *id == healthy).count(), 1);
    assert_eq!(
        attempts
            .iter()
            .filter(|(id, _)| *id == bad)
            .map(|(_, done)| *done)
            .collect::<Vec<_>>(),
        vec![[false; 3], [false, true, true]]
    );
    stopping.store(true, Ordering::Relaxed);
    resume.notify_one();
    wakeup.notify_one();
    worker.await.unwrap();
}

#[tokio::test]
async fn stateless_event_during_running_sync_is_not_lost_and_project_never_runs_twice_concurrently()
{
    let id = ProjectId::new();
    let work = Arc::new(crate::sync_work::SyncWork::default());
    let stopping = Arc::new(AtomicBool::new(false));
    let wakeup = Arc::new(tokio::sync::Notify::new());
    let resume = Arc::new(tokio::sync::Notify::new());
    let (send, mut receive) = tokio::sync::mpsc::unbounded_channel();
    work.enqueue([id]);
    let worker = tokio::spawn(drive(
        {
            let work = work.clone();
            move || {
                let work = work.clone();
                async move { work.next().await }
            }
        },
        {
            let resume = resume.clone();
            move |id, _| {
                let resume = resume.clone();
                let send = send.clone();
                async move {
                    send.send(id).unwrap();
                    resume.notified().await;
                    [true; 3]
                }
            }
        },
        stopping.clone(),
        wakeup.clone(),
    ));
    assert_eq!(receive.recv().await, Some(id));
    work.enqueue([id]);
    assert!(
        tokio::time::timeout(Duration::from_millis(30), receive.recv())
            .await
            .is_err()
    );
    resume.notify_one();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), receive.recv())
            .await
            .unwrap(),
        Some(id)
    );
    stopping.store(true, Ordering::Relaxed);
    resume.notify_one();
    wakeup.notify_one();
    worker.await.unwrap();
}
