//! Historical imports are optional observation work, not runner maintenance.
//! They retain their durable cursors but never precede presence, answer delivery
//! or command recovery. One lane and a retry delay bound their request pressure.
use crate::{Args, archive, health::Health, input_purges, journal::Journal, statistics_source};
use factory_protocol::client::FactoryClient;
use factory_core::RegistrationId;
use std::{future::Future, time::Duration};
use tokio::sync::oneshot;

// Historical statistics/transcript reconciliation is not foreground execution.
// Empty/settled sources do not justify a five-second network scan.
const IDLE: Duration = Duration::from_secs(10);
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
#[path = "../tests/unit/background_imports/tests.rs"]
mod tests;
