//! Historical imports are optional observation work, not runner maintenance.
//! They retain their durable cursors but never precede presence, answer delivery
//! or command recovery. One lane and a retry delay bound their request pressure.
use crate::{Args, archive, health::Health, input_purges, journal::Journal, statistics_source};
use factory_protocol::client::FactoryClient;
use factory_core::RegistrationId;
use std::{future::Future, time::Duration};
use tokio::sync::oneshot;

const IDLE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(30);

async fn run<F, Fut>(mut stopped: oneshot::Receiver<()>, mut work: F)
where F: FnMut() -> Fut, Fut: Future<Output = bool> {
    loop {
        let success=tokio::select! {
            biased;
            _ = &mut stopped => return,
            success = work() => success,
        };
        tokio::select! {
            biased;
            _ = &mut stopped => return,
            _ = tokio::time::sleep(if success {IDLE} else {RETRY}) => {},
        }
    }
}

/// Dropping the sender stops this lane, including an outstanding network read.
/// The lifecycle scope still owns and drains the blocking task.
pub(crate) fn start(client: FactoryClient, journal: Journal, args: Args,
    registration: RegistrationId, health: Health) -> oneshot::Sender<()> {
    let (stop,stopped)=oneshot::channel();
    crate::spawn_maintenance(move || {
        tokio::runtime::Handle::current().block_on(run(stopped, || async {
            let purge=input_purges::step(&client,&journal,&args,registration).await;
            let purge_ok=purge.is_ok();
            if let Err(error)=health.deferred("Original input cleanup",purge) {
                eprintln!("Original input cleanup deferred: {error:#}");
            }
            let statistics=statistics_source::step(&client,&journal,&args,registration).await;
            if let Err(error)=&statistics {
                eprintln!("Statistics source import deferred: {error:#}");
            }
            let archive=archive::backfill(&client,&journal,&args,registration).await;
            let success=purge_ok && statistics.is_ok() && archive.is_ok();
            if let Err(error)=health.deferred("Session archive import",archive) {
                // Lease recovery belongs to the heartbeat/command owner. An
                // optional historical read never tears down the live runner.
                eprintln!("Session archive import deferred: {error:#}");
            }
            success
        }));
    });
    stop
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
