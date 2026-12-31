use super::*;
use factory_core::{BootId, RegistrationId};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;
use tokio::sync::mpsc;

mod durable;

fn registration() -> Registration {
    // Keep this fixture compatible with optional registration capabilities.
    serde_json::from_value(serde_json::json!({
        "boot_id": BootId::new(), "registration_id": RegistrationId::new(), "heartbeat_seconds": 10
    }))
    .unwrap()
}

struct Slot(Arc<AtomicUsize>);
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn completed_durable_work_is_not_restarted_by_heartbeats_or_disconnects() {
    let registration = registration();
    let (connection, status) = watch::channel(Some(registration.clone()));
    let (started, mut attempts) = mpsc::unbounded_channel();
    let task = spawn_durable(status, move |_| {
        let started = started.clone();
        async move {
            started.send(()).unwrap();
        }
    });
    attempts.recv().await.unwrap();
    for _ in 0..10 {
        connection.send_replace(Some(registration.clone()));
        tokio::task::yield_now().await;
    }
    assert!(attempts.try_recv().is_err());
    connection.send_replace(None);
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    connection.send_replace(Some(registration));
    assert!(
        attempts.recv().await.is_none(),
        "completed work is not duplicated on reconnect"
    );
    drop(task);
}

#[tokio::test]
async fn initially_offline_sync_waits_and_closed_registration_stops_it() {
    let (connection, status) = watch::channel(None);
    let calls = Arc::new(AtomicUsize::new(0));
    let (started, mut attempts) = mpsc::unbounded_channel();
    let task = spawn_durable(status, {
        let calls = calls.clone();
        move |_| {
            calls.fetch_add(1, Ordering::SeqCst);
            let started = started.clone();
            async move {
                started.send(()).unwrap();
            }
        }
    });
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    connection.send_replace(Some(registration()));
    tokio::time::timeout(Duration::from_secs(5), attempts.recv())
        .await
        .unwrap()
        .unwrap();
    drop(connection);
    tokio::time::timeout(Duration::from_secs(5), async {
        while !task.0.is_finished() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn offline_laptop_preserves_work_while_windows_and_integration_continue() {
    let (connection, status) = watch::channel(Some(registration()));
    let slots = Arc::new(AtomicUsize::new(0));
    let head = Arc::new(AtomicUsize::new(1));
    let (started, mut attempts) = mpsc::unbounded_channel();
    let task = spawn_durable(status, {
        let slots = slots.clone();
        let head = head.clone();
        move |mut connection| {
            let slot = Slot(slots.clone());
            slots.fetch_add(1, Ordering::SeqCst);
            let started = started.clone();
            async move {
                let _slot = slot;
                started.send(head.load(Ordering::SeqCst)).unwrap();
                while connection.changed().await.is_ok() {
                    if connection.borrow().is_some() {
                        started.send(head.load(Ordering::SeqCst)).unwrap();
                    }
                }
            }
        }
    });
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), attempts.recv())
            .await
            .unwrap(),
        Some(1)
    );
    connection.send_replace(None);
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        slots.load(Ordering::SeqCst),
        1,
        "offline does not cancel the transaction owner"
    );
    // Another online Runner and central integration have independent lanes.
    let (online, windows) = watch::channel(Some(registration()));
    let (integrated, mut commits) = mpsc::unbounded_channel();
    let windows_task = spawn_durable(windows, {
        let head = head.clone();
        move |_| {
            let next = head.fetch_add(1, Ordering::SeqCst) + 1;
            let integrated = integrated.clone();
            async move {
                integrated.send(next).unwrap();
            }
        }
    });
    assert!(
        tokio::time::timeout(Duration::from_secs(5), commits.recv())
            .await
            .unwrap()
            .unwrap()
            > 1
    );
    drop(windows_task);
    drop(online);
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert!(
        attempts.try_recv().is_err(),
        "No sync retries while offline"
    );
    let current = head.load(Ordering::SeqCst);
    connection.send_replace(Some(registration()));
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), attempts.recv())
            .await
            .unwrap(),
        Some(current)
    );
    drop(task);
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        slots.load(Ordering::SeqCst),
        0,
        "Maintenance exit must cancel its sync"
    );
}
