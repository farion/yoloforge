//! Ephemeral retry timing; Git and Factory jobs remain the durable source of truth.
use std::time::Duration;

pub struct Step {
    project: factory_core::ProjectId,
    operation: &'static str,
    started: std::time::Instant,
}

impl Step {
    pub fn new(project: factory_core::ProjectId, operation: &'static str) -> Self {
        Self {
            project,
            operation,
            started: std::time::Instant::now(),
        }
    }
}

impl Drop for Step {
    fn drop(&mut self) {
        eprintln!(
            "Sync {} {}: {} ms",
            self.project,
            self.operation,
            self.started.elapsed().as_millis()
        );
    }
}

#[derive(Default)]
pub struct Retry {
    failures: usize,
}

impl Retry {
    pub fn reset(&mut self) {
        self.failures = 0;
    }

    pub fn next_delay(&mut self) -> Duration {
        let salt = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos();
        self.delay(salt)
    }

    fn delay(&mut self, salt: u32) -> Duration {
        let seconds = [1, 2, 5, 10, 30, 60][self.failures.min(5)];
        self.failures = self.failures.saturating_add(1);
        // ±10%, capped at 60 seconds, without synchronizing reconnecting peers.
        let millis = seconds * 1000;
        Duration::from_millis(
            (millis - millis / 10 + u64::from(salt) % (millis / 5 + 1)).min(60_000),
        )
    }
}

#[cfg(test)]
#[path = "../tests/unit/sync_retry.rs"]
mod tests;
