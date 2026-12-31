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
        let registration = args
            .opencode_registration
            .clone()
            .expect("managed registration configured");
        let (ready, receiver) = watch::channel(false);
        let (server, local, health) = (
            args.server.clone(),
            args.allows_local_models(),
            health.clone(),
        );
        let no_intents = args.no_intents;
        // Explicit replacement applies only to initial adoption, never to a
        // healthy successor after a failed launch.
        let replace = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
            args.replace_managed_opencode,
        ));
        let task = tokio::spawn(async move {
            supervise(
                || {
                    let (settings, registration, server) =
                        (settings.clone(), registration.clone(), server.clone());
                    let replace = replace.clone();
                    async move {
                        use std::sync::atomic::Ordering;
                        let child = crate::managed_opencode::start(
                            &settings,
                            &registration,
                            &server,
                            local,
                            replace.load(Ordering::Relaxed),
                            no_intents,
                        )
                        .await?;
                        replace.store(false, Ordering::Relaxed);
                        Ok(child)
                    }
                },
                health,
                ready,
                Timing::default(),
            )
            .await;
        });
        Some(Self {
            ready: receiver,
            task,
        })
    }

    pub fn ready(&self) -> bool {
        !self.task.is_finished() && *self.ready.borrow()
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.task.abort();
    }
}

trait Process {
    fn poll(&mut self) -> Result<Option<String>>;
}

impl Process for ManagedChild {
    fn poll(&mut self) -> Result<Option<String>> {
        Ok(self.try_wait()?)
    }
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
        Self {
            poll: Duration::from_secs(10),
            minimum: Duration::from_secs(1),
            maximum: Duration::from_secs(60),
            stable: Duration::from_secs(120),
        }
    }
}

struct Backoff {
    delay: Duration,
    timing: Timing,
}

impl Backoff {
    fn new(timing: Timing) -> Self {
        Self {
            delay: timing.minimum,
            timing,
        }
    }
    fn failed(&mut self, uptime: Duration) -> Duration {
        if uptime >= self.timing.stable {
            self.delay = self.timing.minimum;
        }
        let delay = self.delay;
        self.delay = self.delay.saturating_mul(2).min(self.timing.maximum);
        delay
    }
}

async fn supervise<C: Process, F: FnMut() -> Fut, Fut: Future<Output = Result<C>>>(
    mut launch: F,
    health: Health,
    ready: watch::Sender<bool>,
    timing: Timing,
) {
    let mut backoff = Backoff::new(timing);
    let mut previous = String::new();
    loop {
        eprintln!("Factory OpenCode event=recovery_start");
        health.command(
            OPERATION,
            &Err::<(), _>(anyhow::anyhow!(
                "OpenCode startet; gespeicherte Sessions werden nativ wieder angebunden{previous}"
            )),
        );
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
                            health.command(
                                OPERATION,
                                &Err::<(), _>(anyhow::anyhow!(
                                    "OpenCode-Prozessüberwachung fehlgeschlagen: {error:#}"
                                )),
                            );
                        }
                    }
                }
            }
            Err(error) => format!("OpenCode-Start fehlgeschlagen: {error:#}"),
        };
        ready.send_replace(false);
        let delay = backoff.failed(uptime);
        eprintln!(
            "Factory OpenCode event=recovery_wait delay_ms={} reason={failure}",
            delay.as_millis()
        );
        health.command(OPERATION, &Err::<(), _>(anyhow::anyhow!(
            "{failure}. Automatischer Neustart nach {} s; Sessions, Fragen und Arbeitsstände bleiben erhalten.",
            delay.as_secs())));
        previous = format!(". Letzter Fehler: {failure}");
        tokio::time::sleep(delay).await;
    }
}

#[cfg(test)]
#[path = "../tests/unit/opencode_supervisor/tests.rs"]
mod tests;
