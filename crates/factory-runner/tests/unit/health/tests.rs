use super::*;
use anyhow::Context;

#[test]
fn all_blocked_statistics_sources_are_reported_and_only_recovered_sources_clear() {
    let health = Health::default();
    health.record(
        "OpenCode service",
        &Err::<(), _>(anyhow::anyhow!("Runtime unavailable")),
    );
    health.statistics_imports(&[
        ("ses_one".into(), "External path rejected".into()),
        ("ses_two".into(), "Legacy final page changed".into()),
    ]);
    assert_eq!(health.issues().len(), 3);
    health.statistics_imports(&[("ses_two".into(), "Legacy final page changed".into())]);
    assert_eq!(health.issues().len(), 2);
    assert!(!health
        .issues()
        .iter()
        .any(|issue| issue.operation.ends_with("ses_one")));
    assert!(health
        .issues()
        .iter()
        .any(|issue| issue.operation.ends_with("ses_two")));
    health.statistics_imports(&[]);
    assert_eq!(health.issues()[0].operation, "OpenCode service");
}

#[test]
fn runner_problems_are_logged_once_per_change_and_remain_in_diagnostics() {
    const CHILD: &str = "YOLOFORGE_TEST_HEALTH_LOG_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let health = Health::default();
        for _ in 0..3 {
            health.record(
                "Historical statistics source",
                &Err::<(), _>(anyhow::anyhow!("snapshot-missing-for-log-test")),
            );
            health
                .deferred(
                    "Intent worktree cleanup log-test",
                    Err(anyhow::anyhow!("cleanup-retry-for-log-test")),
                )
                .unwrap();
        }
        health.record("Unrelated operation", &Ok::<_, anyhow::Error>(()));
        assert_eq!(health.issues().len(), 2);
        assert!(health
            .issues()
            .iter()
            .any(|issue| issue.operation == "Historical statistics source"));
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "health::tests::runner_problems_are_logged_once_per_change_and_remain_in_diagnostics",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(output.status.success());
    let log = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        log.matches("Historical statistics source: snapshot-missing-for-log-test")
            .count(),
        1,
        "{log}"
    );
    assert_eq!(
        log.matches("Intent worktree cleanup log-test: cleanup-retry-for-log-test")
            .count(),
        1,
        "{log}"
    );
}

#[test]
fn worktree_cleanup_failures_survive_other_success_and_clear_only_when_retired_or_gone() {
    let health = Health::default();
    health
        .deferred(
            "Intent worktree cleanup first",
            Err(anyhow::anyhow!("Ignored user file: .env")),
        )
        .unwrap();
    health
        .deferred("Intent worktree cleanup second", Ok(()))
        .unwrap();
    health.retain_worktree_cleanups(&["first".into(), "second".into()]);
    assert_eq!(health.issues().len(), 1);
    health.retain_worktree_cleanups(&["second".into()]);
    assert!(health.issues().is_empty());
}

#[test]
fn rejected_transitions_are_concrete_errors_while_capacity_waits_retry_automatically() {
    use factory_protocol::{client::ClientError, ErrorCode};
    let health = Health::default();
    for (code, retrying) in [
        (ErrorCode::WorkBusy, true),
        (ErrorCode::WorkOwnershipChanged, true),
        (ErrorCode::WorkTransitionRejected, false),
    ] {
        health.command(
            "Command",
            &Err::<(), _>(
                ClientError::Http {
                    status: reqwest::StatusCode::CONFLICT,
                    code: Some(code),
                    current_revision: None,
                    detail: Some(
                        "/commands/id/observe: reconcile the current command state".into(),
                    ),
                }
                .into(),
            ),
        );
        let issue = health.issues().pop().unwrap();
        assert_eq!(issue.retrying, Some(retrying));
        assert!(issue.message.contains("/commands/id/observe"));
    }
}

#[test]
fn failed_delivery_does_not_block_dispatch_or_disappear_after_other_success() {
    let health = Health::default();
    health
        .deferred(
            "Result upload 123",
            Err(anyhow::anyhow!("Factory HTTP 500: database constraint")),
        )
        .unwrap();
    health.record("Command processing", &Ok::<_, anyhow::Error>(()));
    assert_eq!(
        health.issues()[0].message,
        "Factory HTTP 500: database constraint"
    );
    health.deferred("Result upload 123", Ok(())).unwrap();
    assert!(health.issues().is_empty());
}

#[test]
fn retries_never_become_faults_regardless_of_operation_message_or_attempt_count() {
    let health = Health::default();
    for _ in 0..100 {
        for operation in ["Command receive", "Command wait 123", "Command 123"] {
            health.command(
                operation,
                &Err::<(), _>(anyhow::anyhow!("Factory nicht erreichbar")),
            );
        }
        health
            .deferred(
                "New maintenance operation",
                Err(anyhow::anyhow!("Different error")),
            )
            .unwrap();
        assert!(health
            .issues()
            .iter()
            .all(|issue| issue.retrying == Some(true) && issue.automatically_retried()));
    }
    health.record(
        "Workspace storage",
        &Err::<(), _>(anyhow::anyhow!("Disk full")),
    );
    assert!(health
        .issues()
        .iter()
        .any(|issue| !issue.automatically_retried()));
    health.record("Workspace storage", &Ok::<_, anyhow::Error>(()));
    for operation in ["Command receive", "Command wait 123", "Command 123"] {
        health.command(operation, &Ok::<_, anyhow::Error>(()));
    }
    health
        .deferred("New maintenance operation", Ok(()))
        .unwrap();
    assert!(health.issues().is_empty());
}

#[test]
fn long_unicode_errors_are_valid_and_marked_as_truncated() {
    let health = Health::default();
    health.record(
        "Snapshot upload",
        &Err::<(), _>(anyhow::anyhow!("界".repeat(2000))),
    );
    let issue = health.issues().pop().unwrap();
    assert!(issue.valid());
    assert!(issue.message.ends_with('…'));
}

#[test]
fn another_command_cannot_clear_a_failed_command_and_conflicts_keep_their_reason() {
    let health = Health::default();
    health.command(
        "Command first",
        &Err::<(), _>(anyhow::anyhow!("Snapshot context is empty")),
    );
    health.command("Command second", &Ok::<_, anyhow::Error>(()));
    assert_eq!(health.issues()[0].operation, "Command first");
    let contention = factory_protocol::client::ClientError::Http {
        status: reqwest::StatusCode::CONFLICT,
        code: Some(factory_protocol::ErrorCode::WorkConflict),
        current_revision: None,
        detail: Some("/commands/second/observe: command is already succeeded".into()),
    };
    health.command("Command second", &Err::<(), _>(contention.into()));
    assert_eq!(health.issues().len(), 2);
    assert!(health
        .issues()
        .iter()
        .any(|issue| issue.message.contains("command is already succeeded")));
    health.command("Command second", &Ok::<_, anyhow::Error>(()));
    health.command("Command first", &Ok::<_, anyhow::Error>(()));
    assert!(health.issues().is_empty());
}

#[test]
fn registration_loss_is_not_swallowed() {
    let health = Health::default();
    let error = factory_protocol::client::ClientError::Http {
        status: reqwest::StatusCode::CONFLICT,
        code: Some(factory_protocol::ErrorCode::RegistrationExpired),
        current_revision: None,
        detail: None,
    };
    assert!(health.deferred("Result upload", Err(error.into())).is_err());
}

#[test]
fn missing_result_resource_does_not_restart_registration_or_cancel_project_sync() {
    let health = Health::default();
    let error = factory_protocol::client::ClientError::Http {
        status: reqwest::StatusCode::NOT_FOUND,
        code: Some(factory_protocol::ErrorCode::NotFound),
        current_revision: None,
        detail: None,
    };
    health
        .deferred("Result delivery", Err(error.into()))
        .unwrap();
    assert_eq!(health.issues().len(), 1);
    assert_eq!(health.issues()[0].operation, "Result delivery");
}

#[tokio::test]
async fn typed_registration_expiry_invalidates_the_lease_but_not_found_text_does_not() {
    use axum::{
        routing::{get, post},
        Json, Router,
    };
    use factory_core::{ProjectId, RegistrationId, RunnerId};
    use factory_protocol::{client::FactoryClient, project_sync, ApiError, ErrorCode};
    let failure = |status, code, message: &'static str| async move {
        (
            status,
            Json(ApiError {
                code,
                message: message.into(),
                request_id: factory_core::RequestId::new(),
                current_revision: None,
            }),
        )
    };
    let app = Router::new()
        .route(
            "/v1/runners/{runner}/project-sync",
            get(move || {
                failure(
                    reqwest::StatusCode::CONFLICT,
                    ErrorCode::RegistrationExpired,
                    "Runner must register",
                )
            }),
        )
        .route(
            "/v1/runners/{runner}/project-sync/{project}",
            post(move || {
                failure(
                    reqwest::StatusCode::NOT_FOUND,
                    ErrorCode::NotFound,
                    "Command not found",
                )
            }),
        )
        .route(
            "/v1/runners/{runner}/sync-events",
            get(|| async { reqwest::StatusCode::NOT_FOUND }),
        )
        .fallback(move || {
            failure(
                reqwest::StatusCode::NOT_FOUND,
                ErrorCode::NotFound,
                "Runner must register",
            )
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        &"t".repeat(32),
    )
    .unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let lease = client
        .sync_projects(runner, registration)
        .await
        .unwrap_err();
    assert!(super::super::heartbeat::registration_lost(&lease));
    let old_text = client
        .heartbeat(
            runner,
            &factory_protocol::Heartbeat {
                registration_id: registration,
                opencode: factory_core::OpenCodeStatus::NotConfigured,
                issues: Some(vec![]),
                claude_catalog: None,
                claude_usage: None,
                resources: None,
            },
        )
        .await
        .unwrap_err();
    assert!(
        !super::super::heartbeat::registration_lost(&old_text),
        "NotFound text must not be reinterpreted as RegistrationExpired"
    );
    let route = client
        .sync_event(None, Some((runner, registration)))
        .await
        .unwrap_err();
    assert!(!super::super::heartbeat::registration_lost(&route));
    let resource = client
        .sync_ack(
            runner,
            ProjectId::new(),
            &project_sync::Input {
                registration,
                source: String::new(),
                oid: String::new(),
                error: None,
            },
        )
        .await
        .unwrap_err();
    assert!(!super::super::heartbeat::registration_lost(&resource));
    Health::default()
        .deferred("Result delivery", Err(resource.into()))
        .unwrap();
    server.abort();
}

#[test]
fn bare_404_delivery_does_not_request_registration_renewal() {
    let health = Health::default();
    let error = factory_protocol::client::ClientError::Http {
        status: reqwest::StatusCode::NOT_FOUND,
        code: None,
        current_revision: None,
        detail: None,
    };
    assert!(!super::super::heartbeat::registration_lost(&error));
    health
        .deferred("Result delivery", Err(error.into()))
        .unwrap();
    assert_eq!(health.issues()[0].retrying, Some(true));
}

#[test]
fn first_delivery_failure_is_a_pending_delivery_not_a_broken_command() {
    let health = Health::default();
    let id = factory_core::CommandId::new();
    let operation = format!("Command {id}");
    let result: anyhow::Result<()> =
        Err(anyhow::anyhow!("Factory nicht erreichbar")).context(ResultDelivery(id));
    health.command(&operation, &result);
    health.command(&operation, &result); // Outer dispatcher observes the same completion.
    assert_eq!(health.issues().len(), 1);
    assert_eq!(
        health.issues()[0].operation,
        format!("Result delivery {id}")
    );
    health.record(
        "Command polling and maintenance",
        &Ok::<_, anyhow::Error>(()),
    );
    assert_eq!(health.issues().len(), 1);
    health
        .deferred(&format!("Result delivery {id}"), Ok(()))
        .unwrap();
    assert!(health.issues().is_empty());
}

#[test]
fn delivery_recovery_clears_its_command_failure_but_not_another_failure() {
    let health = Health::default();
    health.command(
        "Command 123",
        &Err::<(), _>(anyhow::anyhow!("Factory nicht erreichbar")),
    );
    health
        .deferred(
            "Result delivery 123",
            Err(anyhow::anyhow!("Factory nicht erreichbar")),
        )
        .unwrap();
    health.record(
        "Command polling and maintenance",
        &Ok::<_, anyhow::Error>(()),
    );
    assert_eq!(health.issues().len(), 2);
    health.command(
        "Command 456",
        &Err::<(), _>(anyhow::anyhow!("Workspace storage full")),
    );
    health.deferred("Result delivery 123", Ok(())).unwrap();
    assert_eq!(
        health.issues(),
        vec![RunnerIssue {
            operation: "Command 456".into(),
            message: "Workspace storage full".into(),
            retrying: Some(true),
        }]
    );
}

#[test]
fn delivery_completed_by_another_path_clears_its_error() {
    let health = Health::default();
    let id = factory_core::CommandId::new();
    health
        .deferred(
            &format!("Result delivery {id}"),
            Err(anyhow::anyhow!("HTTP 500")),
        )
        .unwrap();
    health.retain_deliveries(&[id]);
    assert_eq!(health.issues().len(), 1);
    health.retain_deliveries(&[]);
    assert!(health.issues().is_empty());
}
#[test]
fn heartbeat_reports_overflow_instead_of_claiming_exactly_64_failures() {
    let health = Health::default();
    for i in 0..70 {
        health.record(
            &format!("Operation {i}"),
            &Err::<(), _>(anyhow::anyhow!("HTTP 500")),
        );
    }
    let issues = health.issues();
    assert_eq!(issues.len(), 64);
    assert!(issues[63].message.starts_with("7 weitere"));
    assert!(!issues[63].automatically_retried());
    for i in 0..6 {
        health.record(&format!("Operation {i}"), &Ok(()));
    }
    assert!(health
        .issues()
        .iter()
        .all(|i| i.operation.starts_with("Operation ")));
}

#[test]
fn cleanup_reports_group_before_heartbeat_limit_and_clear_independently() {
    let health = Health::default();
    let error = anyhow::anyhow!("Ignorierte Dateien verschieben: .factory-data/");
    for i in 0..100 {
        health.cleanup_failure(
            &format!("Intent worktree cleanup {i}"),
            std::path::Path::new(&format!("/workspace/{i}")),
            &error,
        );
    }
    health.record("Upload", &Err::<(), _>(anyhow::anyhow!("HTTP 500")));
    let issues = health.issues();
    assert_eq!(issues.len(), 2);
    assert!(issues.iter().all(RunnerIssue::valid));
    let group = issues
        .iter()
        .find(|i| i.operation == "Intent-Bereinigung")
        .unwrap();
    assert_eq!(
        group
            .message
            .lines()
            .filter(|line| line.starts_with("/workspace/"))
            .count(),
        100
    );
    health.retain_worktree_cleanups(&["42".into()]);
    let issues = health.issues();
    assert!(issues
        .iter()
        .any(|i| i.message.ends_with("/workspace/42") && !i.message.contains("/workspace/43")));
    health
        .deferred("Intent worktree cleanup 42", Ok(()))
        .unwrap();
    assert_eq!(health.issues().len(), 1);
    assert_eq!(health.issues()[0].operation, "Upload");
}
