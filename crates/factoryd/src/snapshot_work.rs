//! Bound concurrent view construction, including encoding after the DB lease ends.
//! The worker, not the HTTP future, owns the permit: disconnecting a client
//! must not admit another build while the old blocking job is still running.
use std::{sync::Arc, time::Duration};
use tokio::sync::Semaphore;

#[derive(Clone)]
pub(crate) struct Gate(Arc<Semaphore>);

#[derive(Debug)]
pub(crate) enum Error {
    Busy,
    Worker,
}

impl Gate {
    pub(crate) fn new(reader_capacity: usize) -> Self {
        Self(Arc::new(Semaphore::new(reader_capacity)))
    }

    pub(crate) async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Error> {
        let permit = tokio::time::timeout(Duration::from_secs(2), self.0.clone().acquire_owned())
            .await
            .map_err(|_| Error::Busy)?
            .map_err(|_| Error::Worker)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
        .map_err(|_| Error::Worker)
    }
}

#[cfg(test)]
#[path = "../tests/unit/snapshot_work/tests.rs"]
mod tests;
