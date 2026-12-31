use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[test]
fn healthy_process_checks_are_ten_seconds_apart_without_slowing_failure_backoff() {
    let timing = Timing::default();
    assert_eq!(timing.poll, Duration::from_secs(10));
    assert_eq!(
        Backoff::new(timing).failed(Duration::ZERO),
        Duration::from_secs(1)
    );
}

#[test]
fn repeated_short_lived_successors_do_not_reset_the_restart_budget() {
    let timing = Timing::default();
    let mut backoff = Backoff::new(timing);
    let delays: Vec<_> = (0..10)
        .map(|_| backoff.failed(Duration::from_secs(1)).as_secs())
        .collect();
    assert_eq!(delays, [1, 2, 4, 8, 16, 32, 60, 60, 60, 60]);
    assert_eq!(backoff.failed(timing.stable), timing.minimum);
}

struct Fake {
    state: Arc<AtomicUsize>,
    owners: Arc<AtomicUsize>,
}
impl Process for Fake {
    fn poll(&mut self) -> Result<Option<String>> {
        match self.state.load(Ordering::SeqCst) {
            0 => Ok(None),
            1 => Ok(Some("simulated crash".into())),
            _ => anyhow::bail!("process inspection denied"),
        }
    }
}
impl Drop for Fake {
    fn drop(&mut self) {
        assert_eq!(self.owners.fetch_sub(1, Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn process_recovery_keeps_single_owner_and_never_replaces_on_observation_error() {
    let timing = Timing {
        poll: Duration::from_millis(1),
        minimum: Duration::from_millis(2),
        maximum: Duration::from_millis(8),
        stable: Duration::from_secs(120),
    };
    let state = Arc::new(AtomicUsize::new(0));
    let owners = Arc::new(AtomicUsize::new(0));
    let starts = Arc::new(AtomicUsize::new(0));
    let health = Health::default();
    let (ready, mut receiver) = watch::channel(false);
    let task = {
        let (state, owners, starts) = (state.clone(), owners.clone(), starts.clone());
        let health = health.clone();
        tokio::spawn(supervise(
            move || {
                let (state, owners, starts) = (state.clone(), owners.clone(), starts.clone());
                async move {
                    assert_eq!(owners.fetch_add(1, Ordering::SeqCst), 0);
                    starts.fetch_add(1, Ordering::SeqCst);
                    state.store(0, Ordering::SeqCst);
                    Ok(Fake { state, owners })
                }
            },
            health,
            ready,
            timing,
        ))
    };
    tokio::time::timeout(Duration::from_secs(2), async {
        receiver.wait_for(|ready| *ready).await.unwrap();
        // A permissions/procfs observation failure must not kill healthy sessions.
        state.store(2, Ordering::SeqCst);
        while health.issues().is_empty() {
            tokio::task::yield_now().await;
        }
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        assert!(*receiver.borrow());
        for attempt in 2..=4 {
            state.store(1, Ordering::SeqCst);
            receiver.wait_for(|ready| !*ready).await.unwrap();
            receiver.wait_for(|ready| *ready).await.unwrap();
            assert_eq!(starts.load(Ordering::SeqCst), attempt);
            assert_eq!(owners.load(Ordering::SeqCst), 1);
        }
    })
    .await
    .unwrap();
    task.abort();
    let _ = task.await;
    assert_eq!(owners.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn launch_failure_remains_visible_and_recovers_without_runner_exit() {
    let timing = Timing {
        poll: Duration::from_millis(1),
        minimum: Duration::from_millis(1),
        maximum: Duration::from_millis(2),
        stable: Duration::from_secs(120),
    };
    let health = Health::default();
    let (ready, mut receiver) = watch::channel(false);
    let owners = Arc::new(AtomicUsize::new(0));
    let mut attempts = 0;
    let task = tokio::spawn(supervise(
        move || {
            attempts += 1;
            let owners = owners.clone();
            async move {
                if attempts < 3 {
                    anyhow::bail!("fixed port occupied");
                }
                owners.fetch_add(1, Ordering::SeqCst);
                Ok(Fake {
                    state: Arc::new(AtomicUsize::new(0)),
                    owners,
                })
            }
        },
        health.clone(),
        ready,
        timing,
    ));
    tokio::time::timeout(Duration::from_secs(2), async {
        while health
            .issues()
            .iter()
            .all(|issue| !issue.message.contains("fixed port occupied"))
        {
            tokio::task::yield_now().await;
        }
        assert!(!*receiver.borrow());
        receiver.wait_for(|ready| *ready).await.unwrap();
        assert!(health.issues().is_empty());
    })
    .await
    .unwrap();
    task.abort();
    let _ = task.await;
}
