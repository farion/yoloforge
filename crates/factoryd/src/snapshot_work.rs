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
    async fn full_and_desktop_snapshots_share_capacity_but_health_does_not() {
        let app = crate::App {
            registry: Arc::default(),
            token_hash: None,
            boot_id: factory_core::BootId::new(),
            store: crate::Store::open_test(std::path::Path::new(":memory:")).unwrap(),
            stopping: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            mcp_probes: Default::default(),
            releases: Default::default(),
            snapshot_work: Default::default(),
        };
        let permit = app.snapshot_work.0.clone().acquire_owned().await.unwrap();
        let health = crate::access::health(axum::extract::State(app.clone())).await;
        assert_eq!(health.status(), axum::http::StatusCode::OK);
        let (full, desktop) = tokio::join!(
            crate::snapshot_response(app.clone(), false, false),
            crate::snapshot_response(app.clone(), true, false),
        );
        for response in [full, desktop] {
            assert_eq!(response.status(), axum::http::StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(response.headers()["retry-after"], "2");
        }
        drop(permit);
        assert_eq!(crate::snapshot_response(app.clone(), true, true).await.status(), axum::http::StatusCode::OK);
        assert_eq!(crate::snapshot_response(app, false, false).await.status(), axum::http::StatusCode::OK);
    }
}
