//! Coalesced recovery/catalog work, independent of the heartbeat response.
use crate::{store::StoreError, RunnerId};
use std::{collections::{BTreeMap, VecDeque}, sync::{Arc, Mutex}};

type Job = Box<dyn FnOnce() -> Result<(), StoreError> + Send>;

#[derive(Default)]
struct Pending {
    jobs: BTreeMap<RunnerId, Job>,
    order: VecDeque<RunnerId>,
    running: bool,
}

#[derive(Clone, Default)]
pub(super) struct Queue(Arc<Mutex<Pending>>);

impl Queue {
    pub fn submit(&self, runner: RunnerId, job: impl FnOnce() -> Result<(), StoreError> + Send + 'static) {
        let mut pending = self.0.lock().unwrap();
        if pending.jobs.insert(runner, Box::new(job)).is_none() {
            pending.order.push_back(runner);
        }
        if pending.running { return; }
        pending.running = true;
        drop(pending);
        let queue = self.clone();
        tokio::spawn(async move {
            loop {
                let next = {
                    let mut pending = queue.0.lock().unwrap();
                    match pending.order.pop_front() {
                        Some(runner) => Some((runner, pending.jobs.remove(&runner).unwrap())),
                        None => { pending.running = false; None }
                    }
                };
                let Some((runner, job)) = next else { break; };
                match tokio::task::spawn_blocking(job).await {
                    Ok(Ok(())) => {},
                    result => eprintln!("Runner background recovery {runner}: {result:?}; next heartbeat retries"),
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stateless_catalog_observations_are_not_replaced_by_recovery_heartbeats() {
        let recovery=Queue::default();
        let catalogs=Queue::default();
        let runner=RunnerId::new();
        let (started,ready)=tokio::sync::oneshot::channel();
        let (release,blocked)=std::sync::mpsc::channel();
        recovery.submit(runner,move || {
            started.send(()).unwrap();
            blocked.recv().unwrap();
            Ok(())
        });
        ready.await.unwrap();
        let (delivered,catalog)=tokio::sync::oneshot::channel();
        catalogs.submit(runner,move || {
            delivered.send(()).unwrap();
            Ok(())
        });
        recovery.submit(runner,||Ok(()));
        tokio::time::timeout(std::time::Duration::from_secs(2),catalog).await.unwrap().unwrap();
        release.send(()).unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stateless_slow_runner_recovery_coalesces_without_blocking_heartbeats() {
        let queue = Queue::default();
        let first = RunnerId::new();
        let second = RunnerId::new();
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        queue.submit(first, move || {
            started.send(()).unwrap();
            blocked.recv().unwrap();
            Err(StoreError::Internal)
        });
        ready.await.unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let (done, finished) = tokio::sync::oneshot::channel();
        for value in 1..=10 {
            let calls = calls.clone();
            queue.submit(second, move || {
                calls.store(value, Ordering::SeqCst);
                Ok(())
            });
        }
        // A later heartbeat replaces pending data, not its FIFO position.
        queue.submit(first, move || {
            done.send(()).unwrap();
            Ok(())
        });
        {
            let pending = queue.0.lock().unwrap();
            assert_eq!(pending.order, VecDeque::from([second, first]));
            assert_eq!(pending.jobs.len(), 2);
            assert!(pending.running);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        release.send(()).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), finished).await.unwrap().unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 10,
            "The failed recovery must not stop other runners; only the newest pending observation runs");
    }
}
