//! Bound expensive snapshot construction independently of the database pool.
//! The worker, not the HTTP future, owns the permit: disconnecting a client
//! must not admit another build while the old blocking job is still running.
use std::{sync::Arc, time::Duration};
use tokio::sync::Semaphore;

#[derive(Clone)]
pub(crate) struct Gate(Arc<Semaphore>);

impl Default for Gate {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(1)))
    }
}

#[derive(Debug)]
pub(crate) enum Error {
    Busy,
    Worker,
}

impl Gate {
    pub(crate) async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Error> {
        let permit = tokio::time::timeout(
            Duration::from_secs(2),
            self.0.clone().acquire_owned(),
        ).await.map_err(|_| Error::Busy)?.map_err(|_| Error::Worker)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        }).await.map_err(|_| Error::Worker)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn disconnected_requests_do_not_release_a_running_workers_budget() {
        let gate = Gate::default();
        let (release, wait) = std::sync::mpsc::channel();
        let started = Arc::new(tokio::sync::Notify::new());
        let finished = Arc::new(tokio::sync::Notify::new());
        let request = {
            let (gate, started, finished) = (gate.clone(), started.clone(), finished.clone());
            tokio::spawn(async move {
                gate.run(move || {
                    started.notify_one();
                    wait.recv().unwrap();
                    finished.notify_one();
                }).await
            })
        };
        started.notified().await;
        request.abort();
        assert!(request.await.unwrap_err().is_cancelled());
        assert_eq!(gate.0.available_permits(), 0);
        release.send(()).unwrap();
        finished.notified().await;
        assert_eq!(gate.run(|| 42).await.ok(), Some(42));
    }

    #[tokio::test]
    async fn waiting_requests_time_out_without_starting_another_build() {
        let gate = Gate::default();
        let permit = gate.0.clone().acquire_owned().await.unwrap();
        assert!(matches!(gate.run(|| panic!("must not start")).await, Err(Error::Busy)));
        drop(permit);
        assert_eq!(gate.run(|| 7).await.ok(), Some(7));
    }

    #[tokio::test]
    async fn panicking_workers_release_the_budget() {
        let gate = Gate::default();
        assert!(matches!(gate.run(|| panic!("worker failed")).await, Err(Error::Worker)));
        assert_eq!(gate.run(|| 9).await.ok(), Some(9));
    }

    #[tokio::test]
    async fn stateless_retired_snapshots_never_acquire_database_or_worker_capacity() {
        for response in [crate::snapshot().await, crate::desktop_snapshot().await,
            crate::runner_snapshot().await] {
            assert_eq!(response.status(), axum::http::StatusCode::GONE);
            let body=axum::body::to_bytes(response.into_body(),4096).await.unwrap();
            let value:serde_json::Value=serde_json::from_slice(&body).unwrap();
            assert!(value["message"].as_str().unwrap().contains("/v1/desktop/view"));
        }
    }
}
