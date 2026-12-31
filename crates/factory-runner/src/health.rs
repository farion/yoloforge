use factory_protocol::RunnerIssue;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

/// Shared by the work loop and its independent heartbeat. Success clears only
/// the same operation: unrelated successful work cannot hide a failed upload.
#[derive(Clone, Default)]
pub(crate) struct Health(Arc<State>);
struct State {
    issues: Mutex<BTreeMap<String, Failure>>,
    changed: tokio::sync::watch::Sender<u64>,
}
#[derive(PartialEq)]
struct Failure {
    message: String,
    retrying: bool,
    workspace: Option<String>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            issues: Default::default(),
            changed: tokio::sync::watch::channel(0).0,
        }
    }
}

/// Reporting starts only after the result has been persisted in the journal.
/// Keep its retry separate from execution failures, including the first attempt.
#[derive(Debug)]
pub(crate) struct ResultDelivery(pub factory_core::CommandId);

impl std::fmt::Display for ResultDelivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Result delivery {}", self.0)
    }
}
impl std::error::Error for ResultDelivery {}

impl Health {
    pub(crate) fn changed(&self) -> tokio::sync::watch::Receiver<u64> {
        self.0.changed.subscribe()
    }
    pub(crate) fn command<T>(&self, operation: &str, result: &anyhow::Result<T>) {
        if let Err(error) = result {
            if matches!(
                error.downcast_ref::<factory_protocol::client::ClientError>(),
                Some(factory_protocol::client::ClientError::Http {
                    code: Some(factory_protocol::ErrorCode::WorkTransitionRejected),
                    ..
                })
            ) {
                self.record_state(operation, result, false);
                return;
            }
            if let Some(delivery) = error.downcast_ref::<ResultDelivery>() {
                self.record_state(&delivery.to_string(), result, true);
                self.record(
                    &format!("Command {}", delivery.0),
                    &Ok::<_, anyhow::Error>(()),
                );
                return;
            }
        }
        // A 409 is not necessarily capacity contention: it can also fence an
        // obsolete owner or an invalid transition. Preserve its actual reason.
        // All callers retain journaled work and schedule the next attempt.
        // Command execution failures returned as completed outputs are separate.
        self.record_state(operation, result, true);
    }

    pub(crate) fn retain_deliveries(&self, pending: &[factory_core::CommandId]) {
        let mut issues = self.0.issues.lock().unwrap();
        let before = issues.len();
        issues.retain(|operation, _| {
            operation
                .strip_prefix("Result delivery ")
                .is_none_or(|id| pending.iter().any(|command| command.to_string() == id))
        });
        if issues.len() != before {
            self.0.changed.send_modify(|revision| *revision += 1);
        }
    }

    pub(crate) fn retain_worktree_cleanups(&self, pending: &[String]) {
        let mut issues = self.0.issues.lock().unwrap();
        let before = issues.len();
        issues.retain(|operation, _| {
            operation
                .strip_prefix("Intent worktree cleanup ")
                .is_none_or(|key| pending.iter().any(|candidate| candidate == key))
        });
        if issues.len() != before {
            self.0.changed.send_modify(|revision| *revision += 1);
        }
    }

    pub(crate) fn statistics_imports(&self, failures: &[(String, String)]) {
        let mut issues = self.0.issues.lock().unwrap();
        let before = issues.len();
        issues.retain(|operation, _| {
            operation
                .strip_prefix("Historical statistics source ")
                .is_none_or(|session| failures.iter().any(|(id, _)| id == session))
        });
        let changed = issues.len() != before;
        drop(issues);
        if changed {
            self.0.changed.send_modify(|revision| *revision += 1);
        }
        for (session, error) in failures {
            self.record(
                &format!("Historical statistics source {session}"),
                &Err::<(), _>(anyhow::anyhow!("{error}")),
            );
        }
    }

    pub(crate) fn issues(&self) -> Vec<RunnerIssue> {
        // Keep per-worktree lifetimes internally, but spend the heartbeat's
        // 64 slots on distinct actions rather than copies of the same error.
        let issues = self.0.issues.lock().unwrap();
        let mut groups = BTreeMap::<&str, Vec<&str>>::new();
        let mut output = Vec::new();
        for (operation, failure) in issues.iter() {
            if let Some(path) = &failure.workspace {
                groups.entry(&failure.message).or_default().push(path);
                continue;
            }
            output.push(RunnerIssue {
                operation: operation.clone(),
                message: failure.message.clone(),
                retrying: Some(failure.retrying),
            });
        }
        for (reason, paths) in groups {
            let header = format!("{reason}\nRunner prüft automatisch erneut.");
            let mut message = header.clone();
            for path in paths {
                if message.len() > header.len() && message.len() + 1 + path.len() > 4096 {
                    output.push(RunnerIssue {
                        operation: "Intent-Bereinigung".into(),
                        message,
                        retrying: Some(true),
                    });
                    message = header.clone();
                }
                message.push('\n');
                message.push_str(path);
            }
            output.push(RunnerIssue {
                operation: "Intent-Bereinigung".into(),
                message: bounded(message, 4096),
                retrying: Some(true),
            });
        }
        if output.len() > 64 {
            let remaining = output.len() - 63;
            let retrying = output[63..].iter().all(RunnerIssue::automatically_retried);
            output.truncate(63);
            output.push(RunnerIssue {
                operation:"Weitere Runner-Meldungen".into(),
                message:format!("{remaining} weitere Meldungen im Runner-Protokoll prüfen. Die Factory überträgt höchstens 64 Einträge je Runner."),
                retrying:Some(retrying),
            });
        }
        output
    }

    pub(crate) fn record<T>(&self, operation: &str, result: &anyhow::Result<T>) {
        self.record_state(operation, result, false);
    }

    fn record_state<T>(&self, operation: &str, result: &anyhow::Result<T>, retrying: bool) {
        self.update(operation, result, retrying, None);
    }

    pub(crate) fn cleanup_failure(
        &self,
        operation: &str,
        path: &std::path::Path,
        error: &anyhow::Error,
    ) {
        self.update(
            operation,
            &Err::<(), _>(anyhow::anyhow!("{error:#}")),
            true,
            Some(bounded(path.display().to_string(), 2048)),
        );
    }

    fn update<T>(
        &self,
        operation: &str,
        result: &anyhow::Result<T>,
        retrying: bool,
        workspace: Option<String>,
    ) {
        let mut issues = self.0.issues.lock().unwrap();
        let mut changed = false;
        if let Err(error) = result {
            let message = bounded(
                format!("{error:#}"),
                if workspace.is_some() { 2000 } else { 4096 },
            );
            let value = Failure {
                message,
                retrying,
                workspace,
            };
            if issues.get(operation) != Some(&value) {
                eprintln!(
                    "{operation}: {}{}{}",
                    value.message,
                    value
                        .workspace
                        .as_ref()
                        .map(|path| format!(" ({path})"))
                        .unwrap_or_default(),
                    if retrying {
                        "; automatic retry follows, other commands continue"
                    } else {
                        ""
                    }
                );
                issues.insert(operation.to_owned(), value);
                changed = true;
            }
        } else {
            changed |= issues.remove(operation).is_some();
            if let Some(id) = operation.strip_prefix("Result delivery ") {
                changed |= issues.remove(&format!("Command {id}")).is_some();
            }
        }
        drop(issues);
        if changed {
            self.0.changed.send_modify(|revision| *revision += 1);
        }
    }

    /// Keep a failed old delivery retryable without starving new commands.
    /// A lost registration still requires lease renewal by the outer loop.
    pub(crate) fn deferred(
        &self,
        operation: &str,
        result: anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.record_state(operation, &result, true);
        if let Err(error) = result {
            if error
                .downcast_ref()
                .is_some_and(super::heartbeat::registration_lost)
            {
                return Err(error);
            }
        }
        Ok(())
    }
}

pub(crate) fn bounded(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        let mut end = limit - "…".len();
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push('…');
    }
    text
}

#[cfg(test)]
#[path = "../tests/unit/health/tests.rs"]
mod tests;
