//! Coalesced recovery/catalog work, independent of the heartbeat response.
use crate::{store::StoreError, RunnerId};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
};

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
    pub fn submit(
        &self,
        runner: RunnerId,
        job: impl FnOnce() -> Result<(), StoreError> + Send + 'static,
    ) {
        let mut pending = self.0.lock().unwrap();
        if pending.jobs.insert(runner, Box::new(job)).is_none() {
            pending.order.push_back(runner);
        }
        if pending.running {
            return;
        }
        pending.running = true;
        drop(pending);
        let queue = self.clone();
        tokio::spawn(async move {
            loop {
                let next = {
                    let mut pending = queue.0.lock().unwrap();
                    match pending.order.pop_front() {
                        Some(runner) => Some((runner, pending.jobs.remove(&runner).unwrap())),
                        None => {
                            pending.running = false;
                            None
                        }
                    }
                };
                let Some((runner, job)) = next else {
                    break;
                };
                match tokio::task::spawn_blocking(job).await {
                    Ok(Ok(())) => {}
                    result => eprintln!(
                        "Runner background recovery {runner}: {result:?}; next heartbeat retries"
                    ),
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "../tests/unit/runner_background/tests.rs"]
mod tests;
