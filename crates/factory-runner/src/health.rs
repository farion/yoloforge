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
mod tests {
    use super::*;
    use anyhow::Context;
    #[test]
    fn worktree_cleanup_failures_survive_other_success_and_clear_only_when_retired_or_gone() {
        let health=Health::default();
        health.deferred("Intent worktree cleanup first",Err(anyhow::anyhow!("Ignored user file: .env"))).unwrap();
        health.deferred("Intent worktree cleanup second",Ok(())).unwrap();
        health.retain_worktree_cleanups(&["first".into(),"second".into()]);
        assert_eq!(health.issues().len(),1);
        health.retain_worktree_cleanups(&["second".into()]);
        assert!(health.issues().is_empty());
    }

    #[test]
    fn rejected_transitions_are_concrete_errors_while_capacity_waits_retry_automatically() {
        use factory_protocol::{client::ClientError,ErrorCode};
        let health=Health::default();
        for (code,retrying) in [(ErrorCode::WorkBusy,true),(ErrorCode::WorkOwnershipChanged,true),
            (ErrorCode::WorkTransitionRejected,false)] {
            health.command("Command", &Err::<(),_>(ClientError::Http {
                status:reqwest::StatusCode::CONFLICT,code:Some(code),current_revision:None,
                detail:Some("/commands/id/observe: reconcile the current command state".into()),
            }.into()));
            let issue=health.issues().pop().unwrap();
            assert_eq!(issue.retrying,Some(retrying));
            assert!(issue.message.contains("/commands/id/observe"));
        }
    }

    #[test]
    fn failed_delivery_does_not_block_dispatch_or_disappear_after_other_success() {
        let health = Health::default();
        health.deferred("Result upload 123", Err(anyhow::anyhow!("Factory HTTP 500: database constraint"))).unwrap();
        health.record("Command processing", &Ok::<_, anyhow::Error>(()));
        assert_eq!(health.issues()[0].message, "Factory HTTP 500: database constraint");
        health.deferred("Result upload 123", Ok(())).unwrap();
        assert!(health.issues().is_empty());
    }

    #[test]
    fn retries_never_become_faults_regardless_of_operation_message_or_attempt_count() {
        let health = Health::default();
        for _ in 0..100 {
            for operation in ["Command receive", "Command wait 123", "Command 123"] {
                health.command(operation, &Err::<(), _>(anyhow::anyhow!("Factory nicht erreichbar")));
            }
            health.deferred("New maintenance operation", Err(anyhow::anyhow!("Different error"))).unwrap();
            assert!(health.issues().iter().all(|issue| issue.retrying == Some(true)
                && issue.automatically_retried()));
        }
        health.record("Workspace storage", &Err::<(), _>(anyhow::anyhow!("Disk full")));
        assert!(health.issues().iter().any(|issue| !issue.automatically_retried()));
        health.record("Workspace storage", &Ok::<_, anyhow::Error>(()));
        for operation in ["Command receive", "Command wait 123", "Command 123"] {
            health.command(operation, &Ok::<_, anyhow::Error>(()));
        }
        health.deferred("New maintenance operation", Ok(())).unwrap();
        assert!(health.issues().is_empty());
    }

    #[test]
    fn long_unicode_errors_are_valid_and_marked_as_truncated() {
        let health = Health::default();
        health.record("Snapshot upload", &Err::<(), _>(anyhow::anyhow!("界".repeat(2000))));
        let issue = health.issues().pop().unwrap();
        assert!(issue.valid());
        assert!(issue.message.ends_with('…'));
    }

    #[test]
    fn another_command_cannot_clear_a_failed_command_and_conflicts_keep_their_reason() {
        let health = Health::default();
        health.command("Command first", &Err::<(), _>(anyhow::anyhow!("Snapshot context is empty")));
        health.command("Command second", &Ok::<_, anyhow::Error>(()));
        assert_eq!(health.issues()[0].operation, "Command first");
        let contention = factory_protocol::client::ClientError::Http {
            status: reqwest::StatusCode::CONFLICT,
            code: Some(factory_protocol::ErrorCode::WorkConflict), current_revision: None,
            detail: Some("/commands/second/observe: command is already succeeded".into()),
        };
        health.command("Command second", &Err::<(), _>(contention.into()));
        assert_eq!(health.issues().len(), 2);
        assert!(health.issues().iter().any(|issue| issue.message.contains("command is already succeeded")));
        health.command("Command second", &Ok::<_, anyhow::Error>(()));
        health.command("Command first", &Ok::<_, anyhow::Error>(()));
        assert!(health.issues().is_empty());
    }

    #[test]
    fn registration_loss_is_not_swallowed() {
        let health = Health::default();
        let error = factory_protocol::client::ClientError::Http {
            status: reqwest::StatusCode::CONFLICT,
            code: Some(factory_protocol::ErrorCode::RegistrationExpired), current_revision: None,
            detail: None,
        };
        assert!(health.deferred("Result upload", Err(error.into())).is_err());
    }

    #[test]
    fn missing_result_resource_does_not_restart_registration_or_cancel_project_sync() {
        let health = Health::default();
        let error = factory_protocol::client::ClientError::Http {
            status: reqwest::StatusCode::NOT_FOUND,
            code: Some(factory_protocol::ErrorCode::NotFound), current_revision: None,
            detail: None,
        };
        health.deferred("Result delivery", Err(error.into())).unwrap();
        assert_eq!(health.issues().len(), 1);
        assert_eq!(health.issues()[0].operation, "Result delivery");
    }

    #[tokio::test]
    async fn legacy_factory_404s_preserve_the_lease_except_when_the_runner_must_register() {
        use axum::{routing::{get, post}, Json, Router};
        use factory_core::{ProjectId, RegistrationId, RunnerId};
        use factory_protocol::{client::FactoryClient, ApiError, ErrorCode, project_sync};
        let missing = |message: &'static str| async move {
            (reqwest::StatusCode::NOT_FOUND, Json(ApiError {
                code: ErrorCode::NotFound, message: message.into(),
                request_id: factory_core::RequestId::new(), current_revision: None,
            }))
        };
        let app = Router::new()
            .route("/v1/runners/{runner}/project-sync", get(move || missing("Runner must register")))
            .route("/v1/runners/{runner}/project-sync/{project}", post(move || missing("Command not found")))
            .route("/v1/runners/{runner}/sync-events", get(|| async { reqwest::StatusCode::NOT_FOUND }))
            .fallback(move || missing("Route not found"));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = FactoryClient::new(&format!("http://{}", listener.local_addr().unwrap()), &"t".repeat(32)).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
        let runner = RunnerId::new();
        let registration = RegistrationId::new();
        let lease = client.sync_projects(runner, registration).await.unwrap_err();
        assert!(super::super::heartbeat::registration_lost(&lease));
        let route = client.sync_event(None, Some((runner, registration))).await.unwrap_err();
        assert!(!super::super::heartbeat::registration_lost(&route));
        let resource = client.sync_ack(runner, ProjectId::new(), &project_sync::Input {
            registration, source: String::new(), oid: String::new(), error: None,
        }).await.unwrap_err();
        assert!(!super::super::heartbeat::registration_lost(&resource));
        Health::default().deferred("Result delivery", Err(resource.into())).unwrap();
        server.abort();
    }

    #[test]
    fn bare_404_delivery_does_not_request_registration_renewal() {
        let health = Health::default();
        let error = factory_protocol::client::ClientError::Http {
            status: reqwest::StatusCode::NOT_FOUND, code: None, current_revision: None,
            detail: None,
        };
        assert!(!super::super::heartbeat::registration_lost(&error));
        health.deferred("Result delivery", Err(error.into())).unwrap();
        assert_eq!(health.issues()[0].retrying, Some(true));
    }

    #[test]
    fn first_delivery_failure_is_a_pending_delivery_not_a_broken_command() {
        let health = Health::default();
        let id = factory_core::CommandId::new();
        let operation = format!("Command {id}");
        let result: anyhow::Result<()> = Err(anyhow::anyhow!("Factory nicht erreichbar"))
            .context(ResultDelivery(id));
        health.command(&operation, &result);
        health.command(&operation, &result); // Outer dispatcher observes the same completion.
        assert_eq!(health.issues().len(), 1);
        assert_eq!(health.issues()[0].operation, format!("Result delivery {id}"));
        health.record("Command polling and maintenance", &Ok::<_, anyhow::Error>(()));
        assert_eq!(health.issues().len(), 1);
        health.deferred(&format!("Result delivery {id}"), Ok(())).unwrap();
        assert!(health.issues().is_empty());
    }

    #[test]
    fn delivery_recovery_clears_its_command_failure_but_not_another_failure() {
        let health = Health::default();
        health.command("Command 123", &Err::<(), _>(anyhow::anyhow!("Factory nicht erreichbar")));
        health.deferred("Result delivery 123", Err(anyhow::anyhow!("Factory nicht erreichbar"))).unwrap();
        health.record("Command polling and maintenance", &Ok::<_, anyhow::Error>(()));
        assert_eq!(health.issues().len(), 2);
        health.command("Command 456", &Err::<(), _>(anyhow::anyhow!("Workspace storage full")));
        health.deferred("Result delivery 123", Ok(())).unwrap();
        assert_eq!(health.issues(), vec![RunnerIssue {
            operation: "Command 456".into(), message: "Workspace storage full".into(), retrying: Some(true),
        }]);
    }

    #[test]
    fn delivery_completed_by_another_path_clears_its_error() {
        let health = Health::default();
        let id = factory_core::CommandId::new();
        health.deferred(&format!("Result delivery {id}"), Err(anyhow::anyhow!("HTTP 500"))).unwrap();
        health.retain_deliveries(&[id]);
        assert_eq!(health.issues().len(), 1);
        health.retain_deliveries(&[]);
        assert!(health.issues().is_empty());
    }
}
