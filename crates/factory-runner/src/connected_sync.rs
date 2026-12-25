//! Connection-scoped background work. Dropping an attempt cancels HTTP transfers;
//! completed Git transactions and the execution journal remain untouched.
use factory_protocol::Registration;
use std::future::Future;
use tokio::sync::watch;

pub(crate) struct Task(crate::lifecycle::Task<()>);

impl Drop for Task {
    fn drop(&mut self) { self.0.abort(); }
}

pub(crate) fn spawn<F, W>(
    mut connection: watch::Receiver<Option<Registration>>, mut work: F,
) -> Task
where
    F: FnMut() -> W + Send + 'static,
    W: Future<Output = ()> + Send + 'static,
{
    Task(crate::lifecycle::spawn(async move {
        loop {
            if connection.wait_for(Option::is_some).await.is_err() { return; }
            // Work owns its event subscriptions. Completion/error does not
            // manufacture a retry: only a new connection starts another attempt.
            let completed = tokio::select! {
                biased;
                _ = async { connection.wait_for(Option::is_none).await.map(|_|()) } => false,
                () = work() => true,
            };
            if completed && connection.wait_for(Option::is_none).await.is_err() { return; }
            if connection.has_changed().is_err() { return; }
        }
    }))
}

#[cfg(test)]
#[path = "../tests/unit/connected_sync/tests.rs"]
mod tests;
