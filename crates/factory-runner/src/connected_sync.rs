//! Connection-aware background work. Durable synchronization keeps its in-flight
//! transactions across disconnects; maintenance shutdown still owns its lifetime.
use factory_protocol::Registration;
use std::future::Future;
use tokio::sync::watch;

pub(crate) struct Task(crate::lifecycle::Task<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Connectivity is an input to the durable worker, not a cancellation boundary.
/// Only maintenance shutdown drops the task. In-flight Git/ref transactions and
/// pending status acknowledgements survive heartbeat disconnects.
pub(crate) fn spawn_durable<F, W>(
    mut connection: watch::Receiver<Option<Registration>>,
    work: F,
) -> Task
where
    F: FnOnce(watch::Receiver<Option<Registration>>) -> W + Send + 'static,
    W: Future<Output = ()> + Send + 'static,
{
    Task(crate::lifecycle::spawn(async move {
        if connection.wait_for(Option::is_some).await.is_ok() {
            work(connection).await;
        }
    }))
}

#[cfg(test)]
#[path = "../tests/unit/connected_sync/tests.rs"]
mod tests;
