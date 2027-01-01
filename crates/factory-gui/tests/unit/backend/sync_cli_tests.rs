use super::*;
use factory_protocol::sync_cli::Page;
use std::sync::{Arc, Mutex};

#[tokio::test]
async fn incremental_reader_retries_same_cursor_and_delivers_before_next_read() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let recorded = calls.clone();
    let (tx, mut rx) = tokio::sync::mpsc::channel(2);
    let task = tokio::spawn(read(
        move |cursor| {
            let mut calls = recorded.lock().unwrap();
            calls.push(cursor);
            let result = match calls.len() {
                1 => Err("connection reset".into()),
                count => Ok(Page {
                    cursor: if count == 2 { 42 } else { count as u64 },
                    lines: vec![],
                    truncated: count == 3,
                }),
            };
            std::future::ready(result)
        },
        tx,
        || {},
        19,
    ));
    assert_eq!(rx.recv().await.unwrap().unwrap_err(), "connection reset");
    assert_eq!(*calls.lock().unwrap(), vec![19]);
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
            .cursor,
        42
    );
    assert_eq!(*calls.lock().unwrap(), vec![19, 19]);
    let rewound = rx.recv().await.unwrap().unwrap();
    assert_eq!(rewound.cursor, 3);
    assert!(rewound.truncated);
    assert_eq!(*calls.lock().unwrap(), vec![19, 19, 42]);
    assert_eq!(rx.recv().await.unwrap().unwrap().cursor, 4);
    assert_eq!(*calls.lock().unwrap(), vec![19, 19, 42, 3]);
    drop(AbortTask(task));
}

#[tokio::test]
async fn closing_cli_cancels_even_an_inflight_output_read() {
    struct Dropped(Option<tokio::sync::oneshot::Sender<()>>);
    impl Drop for Dropped {
        fn drop(&mut self) {
            let _ = self.0.take().unwrap().send(());
        }
    }
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (dropped_tx, dropped_rx) = tokio::sync::oneshot::channel();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    let mut started = Some(started_tx);
    let mut dropped = Some(dropped_tx);
    let task = tokio::spawn(read(
        move |_| {
            let started = started.take().unwrap();
            let dropped = Dropped(dropped.take());
            async move {
                let _guard = dropped;
                let _ = started.send(());
                std::future::pending().await
            }
        },
        tx,
        || {},
        41,
    ));
    let reader = CliRead {
        rx,
        _task: AbortTask(task),
    };
    started_rx.await.unwrap();
    drop(reader);
    tokio::time::timeout(Duration::from_secs(1), dropped_rx)
        .await
        .unwrap()
        .unwrap();
}
