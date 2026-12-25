use std::{collections::BTreeMap, sync::{Arc, Mutex}};
use factory_protocol::RunnerIssue;

/// Shared by the work loop and its independent heartbeat. Success clears only
/// the same operation: unrelated successful work cannot hide a failed upload.
#[derive(Clone, Default)]
pub(crate) struct Health(Arc<Mutex<BTreeMap<String, (String, bool)>>>);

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
    pub(crate) fn command<T>(&self, operation: &str, result: &anyhow::Result<T>) {
        if let Err(error) = result {
            if matches!(error.downcast_ref::<factory_protocol::client::ClientError>(),
                Some(factory_protocol::client::ClientError::Http {
                    code:Some(factory_protocol::ErrorCode::WorkTransitionRejected),..
                })) {
                self.record_state(operation,result,false);
                return;
            }
            if let Some(delivery) = error.downcast_ref::<ResultDelivery>() {
                self.record_state(&delivery.to_string(), result, true);
                self.record(&format!("Command {}", delivery.0), &Ok::<_, anyhow::Error>(()));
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
        self.0.lock().unwrap().retain(|operation, _| {
            operation.strip_prefix("Result delivery ").is_none_or(|id|
                pending.iter().any(|command| command.to_string() == id))
        });
    }

    pub(crate) fn retain_worktree_cleanups(&self, pending: &[String]) {
        self.0.lock().unwrap().retain(|operation,_|
            operation.strip_prefix("Intent worktree cleanup ").is_none_or(|key|
                pending.iter().any(|candidate|candidate==key)));
    }

    pub(crate) fn issues(&self) -> Vec<RunnerIssue> {
        self.0.lock().unwrap().iter().take(64).map(|(operation, (message, retrying))| RunnerIssue {
            operation: operation.clone(), message: message.clone(), retrying: Some(*retrying),
        }).collect()
    }

    pub(crate) fn record<T>(&self, operation: &str, result: &anyhow::Result<T>) {
        self.record_state(operation, result, false);
    }

    fn record_state<T>(&self, operation: &str, result: &anyhow::Result<T>, retrying: bool) {
        let mut issues = self.0.lock().unwrap();
        if let Err(error) = result {
            // Bound UTF-8 bytes, not characters, to match the protocol limit.
            let message = format!("{error:#}");
            let truncated = message.len() > 4096;
            let mut end = message.len().min(if truncated { 4093 } else { 4096 });
            while !message.is_char_boundary(end) { end -= 1; }
            let message = if truncated { format!("{}…", &message[..end]) } else { message };
            issues.insert(operation.to_owned(), (message, retrying));
        } else {
            issues.remove(operation);
            if let Some(id) = operation.strip_prefix("Result delivery ") {
                issues.remove(&format!("Command {id}"));
            }
        }
    }

    /// Keep a failed old delivery retryable without starving new commands.
    /// A lost registration still requires lease renewal by the outer loop.
    pub(crate) fn deferred(&self, operation: &str, result: anyhow::Result<()>) -> anyhow::Result<()> {
        self.record_state(operation, &result, true);
        if let Err(error) = result {
            if error.downcast_ref().is_some_and(super::heartbeat::registration_lost) {
                return Err(error);
            }
            eprintln!("{operation}; automatic retry follows, other commands continue: {error:#}");
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/health/tests.rs"]
mod tests;
