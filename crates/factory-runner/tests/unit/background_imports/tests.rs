use super::*;

#[test]
fn historical_control_passes_are_not_foreground_polling() {
    assert_eq!(IDLE,Duration::from_secs(10));
    assert!(RETRY>=Duration::from_secs(30));
}

#[tokio::test]
async fn a_blocked_historical_import_does_not_gate_foreground_work_and_stops_cleanly() {
    let (stop,stopped)=oneshot::channel();
    let (entered,started)=oneshot::channel();
    let mut entered=Some(entered);
    let imports=tokio::spawn(run(stopped,move || {
        if let Some(entered)=entered.take() {entered.send(()).unwrap();}
        std::future::pending::<bool>()
    }));
    started.await.unwrap();
    // Foreground delivery is independent of the still-blocked import.
    let foreground=tokio::spawn(async {42});
    assert_eq!(tokio::time::timeout(Duration::from_secs(1),foreground).await.unwrap().unwrap(),42);
    drop(stop);
    tokio::time::timeout(Duration::from_secs(1),imports).await.unwrap().unwrap();
}

#[tokio::test]
async fn failed_imports_do_not_spin_or_block_shutdown_during_backoff() {
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    let calls=Arc::new(AtomicUsize::new(0));
    let count=calls.clone();
    let (stop,stopped)=oneshot::channel();
    let (entered,started)=oneshot::channel();
    let mut entered=Some(entered);
    let imports=tokio::spawn(run(stopped,move || {
        count.fetch_add(1,Ordering::SeqCst);
        if let Some(entered)=entered.take() {entered.send(()).unwrap();}
        std::future::ready(false)
    }));
    started.await.unwrap();
    tokio::task::yield_now().await;
    assert_eq!(calls.load(Ordering::SeqCst),1);
    assert!(RETRY > IDLE);
    drop(stop);
    tokio::time::timeout(Duration::from_secs(1),imports).await.unwrap().unwrap();
}
