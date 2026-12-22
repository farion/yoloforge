//! One process owner, independent of registration, dispatch and session lanes.
//! Only confirmed process death authorizes replacement; HTTP/MCP/read failures
//! never restart a shared server or cancel another session.
use crate::{health::Health, managed_opencode::ManagedChild, Args};
use anyhow::Result;
use std::{future::Future, time::Duration};
use tokio::{sync::watch, task::JoinHandle, time::Instant};

const OPERATION: &str = "Managed OpenCode";

pub(crate) struct Supervisor {
    ready: watch::Receiver<bool>,
    task: JoinHandle<()>,
}

impl Supervisor {
    pub fn spawn(args: &Args, health: &Health) -> Option<Self> {
        let settings = args.managed_opencode.clone()?;
        let registration = args.opencode_registration.clone().expect("managed registration configured");
        let (ready, receiver) = watch::channel(false);
        let (server, local, health) = (args.server.clone(), args.allows_local_models(), health.clone());
        let no_intents=args.no_intents;
        // Explicit replacement applies only to initial adoption, never to a
        // healthy successor after a failed launch.
        let replace = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(args.replace_managed_opencode));
        let task = tokio::spawn(async move {
            supervise(|| {
                let (settings, registration, server) = (settings.clone(), registration.clone(), server.clone());
                let replace = replace.clone();
                async move {
                    use std::sync::atomic::Ordering;
                    let child = crate::managed_opencode::start(&settings, &registration, &server,
                        local, replace.load(Ordering::Relaxed), no_intents).await?;
                    replace.store(false, Ordering::Relaxed);
                    Ok(child)
                }
            }, health, ready, Timing::default()).await;
        });
        Some(Self { ready: receiver, task })
    }

    pub fn ready(&self) -> bool { !self.task.is_finished() && *self.ready.borrow() }
}

impl Drop for Supervisor {
    fn drop(&mut self) { self.task.abort(); }
}

trait Process {
    fn poll(&mut self) -> Result<Option<String>>;
}

impl Process for ManagedChild {
    fn poll(&mut self) -> Result<Option<String>> { Ok(self.try_wait()?) }
}

#[derive(Clone, Copy)]
struct Timing {
    poll: Duration,
    minimum: Duration,
    maximum: Duration,
    stable: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self { poll: Duration::from_millis(250), minimum: Duration::from_secs(1),
            maximum: Duration::from_secs(60), stable: Duration::from_secs(120) }
    }
}

struct Backoff { delay: Duration, timing: Timing }

impl Backoff {
    fn new(timing: Timing) -> Self { Self { delay: timing.minimum, timing } }
    fn failed(&mut self, uptime: Duration) -> Duration {
        if uptime >= self.timing.stable { self.delay = self.timing.minimum; }
        let delay = self.delay;
        self.delay = self.delay.saturating_mul(2).min(self.timing.maximum);
        delay
    }
}

async fn supervise<C: Process, F: FnMut() -> Fut, Fut: Future<Output = Result<C>>>(
    mut launch: F, health: Health, ready: watch::Sender<bool>, timing: Timing,
) {
    let mut backoff = Backoff::new(timing);
    let mut previous = String::new();
    loop {
        eprintln!("Factory OpenCode event=recovery_start");
        health.command(OPERATION, &Err::<(), _>(anyhow::anyhow!(
            "OpenCode startet; gespeicherte Sessions werden nativ wieder angebunden{previous}")));
        let mut uptime = Duration::ZERO;
        let failure = match launch().await {
            Ok(mut child) => {
                let started = Instant::now();
                ready.send_replace(true);
                health.command(OPERATION, &Ok::<_, anyhow::Error>(()));
                eprintln!("Factory OpenCode event=ready native_recovery=reconciled");
                loop {
                    tokio::time::sleep(timing.poll).await;
                    match child.poll() {
                        Ok(None) => health.command(OPERATION, &Ok::<_, anyhow::Error>(())),
                        Ok(Some(status)) => {
                            uptime = started.elapsed();
                            break format!("OpenCode-Prozess beendet ({status})");
                        }
                        Err(error) => {
                            // An unreadable process identity is not evidence of
                            // death. Retain the owner; never spawn alongside it.
                            health.command(OPERATION, &Err::<(), _>(anyhow::anyhow!(
                                "OpenCode-Prozessüberwachung fehlgeschlagen: {error:#}")));
                        }
                    }
                }
            }
            Err(error) => format!("OpenCode-Start fehlgeschlagen: {error:#}"),
        };
        ready.send_replace(false);
        let delay = backoff.failed(uptime);
        eprintln!("Factory OpenCode event=recovery_wait delay_ms={} reason={failure}", delay.as_millis());
        health.command(OPERATION, &Err::<(), _>(anyhow::anyhow!(
            "{failure}. Automatischer Neustart nach {} s; Sessions, Fragen und Arbeitsstände bleiben erhalten.",
            delay.as_secs())));
        previous = format!(". Letzter Fehler: {failure}");
        tokio::time::sleep(delay).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

    #[test]
    fn repeated_short_lived_successors_do_not_reset_the_restart_budget() {
        let timing = Timing::default();
        let mut backoff = Backoff::new(timing);
        let delays: Vec<_> = (0..10).map(|_| backoff.failed(Duration::from_secs(1)).as_secs()).collect();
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
        fn drop(&mut self) { assert_eq!(self.owners.fetch_sub(1, Ordering::SeqCst), 1); }
    }

    #[tokio::test]
    async fn process_recovery_keeps_single_owner_and_never_replaces_on_observation_error() {
        let timing = Timing { poll: Duration::from_millis(1), minimum: Duration::from_millis(2),
            maximum: Duration::from_millis(8), stable: Duration::from_secs(120) };
        let state = Arc::new(AtomicUsize::new(0));
        let owners = Arc::new(AtomicUsize::new(0));
        let starts = Arc::new(AtomicUsize::new(0));
        let health = Health::default();
        let (ready, mut receiver) = watch::channel(false);
        let task = {
            let (state, owners, starts) = (state.clone(), owners.clone(), starts.clone());
            let health = health.clone();
            tokio::spawn(supervise(move || {
                let (state, owners, starts) = (state.clone(), owners.clone(), starts.clone());
                async move {
                    assert_eq!(owners.fetch_add(1, Ordering::SeqCst), 0);
                    starts.fetch_add(1, Ordering::SeqCst);
                    state.store(0, Ordering::SeqCst);
                    Ok(Fake { state, owners })
                }
            }, health, ready, timing))
        };
        tokio::time::timeout(Duration::from_secs(2), async {
            receiver.wait_for(|ready| *ready).await.unwrap();
            // A permissions/procfs observation failure must not kill healthy sessions.
            state.store(2, Ordering::SeqCst);
            while health.issues().is_empty() { tokio::task::yield_now().await; }
            assert_eq!(starts.load(Ordering::SeqCst), 1);
            assert!(*receiver.borrow());
            for attempt in 2..=4 {
                state.store(1, Ordering::SeqCst);
                receiver.wait_for(|ready| !*ready).await.unwrap();
                receiver.wait_for(|ready| *ready).await.unwrap();
                assert_eq!(starts.load(Ordering::SeqCst), attempt);
                assert_eq!(owners.load(Ordering::SeqCst), 1);
            }
        }).await.unwrap();
        task.abort();
        let _ = task.await;
        assert_eq!(owners.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn launch_failure_remains_visible_and_recovers_without_runner_exit() {
        let timing = Timing { poll: Duration::from_millis(1), minimum: Duration::from_millis(1),
            maximum: Duration::from_millis(2), stable: Duration::from_secs(120) };
        let health = Health::default();
        let (ready, mut receiver) = watch::channel(false);
        let owners = Arc::new(AtomicUsize::new(0));
        let mut attempts = 0;
        let task = tokio::spawn(supervise(move || {
            attempts += 1;
            let owners = owners.clone();
            async move {
                if attempts < 3 { anyhow::bail!("fixed port occupied"); }
                owners.fetch_add(1, Ordering::SeqCst);
                Ok(Fake { state: Arc::new(AtomicUsize::new(0)), owners })
            }
        }, health.clone(), ready, timing));
        tokio::time::timeout(Duration::from_secs(2), async {
            while health.issues().iter().all(|issue| !issue.message.contains("fixed port occupied")) {
                tokio::task::yield_now().await;
            }
            assert!(!*receiver.borrow());
            receiver.wait_for(|ready| *ready).await.unwrap();
            assert!(health.issues().is_empty());
        }).await.unwrap();
        task.abort();
        let _ = task.await;
    }
}
