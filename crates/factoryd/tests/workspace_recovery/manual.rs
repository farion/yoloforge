use super::*;

#[test]
pub(super) fn failed_git_is_evaluated_and_requeued_with_the_same_plan_and_owner() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let (s, ticket, failed) = failed_git(&path);
    s.scheduler_tick().unwrap();
    let evaluation = s
        .pending(failed.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| {
            c.agent_spec
                .as_ref()
                .is_some_and(|a| a.prompt.contains("recovery orchestrator"))
        })
        .unwrap();
    assert!(evaluation
        .agent_spec
        .as_ref()
        .unwrap()
        .prompt
        .contains("pins existing commit/tag/destination"));
    decision(
        &s,
        &evaluation,
        r#"{"action":"retry","reason":"Runner will reconcile the pinned execution before retrying the push"}"#,
    );
    drop(s);
    let s = Store::open_test(&path).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let retry = s
        .pending(failed.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| c.kind == CommandKind::TargetGit)
        .unwrap();
    assert_ne!(retry.id, failed.id);
    let mut expected = failed.workspace_spec.clone();
    expected
        .as_mut()
        .unwrap()
        .target_git
        .as_mut()
        .unwrap()
        .resume = true;
    assert_eq!(retry.workspace_spec, expected);
    assert_eq!(retry.stream_id, failed.stream_id);
    assert_eq!(retry.ownership_epoch, failed.ownership_epoch);
    assert_eq!(
        s.snapshot()
            .unwrap()
            .tickets
            .iter()
            .find(|t| t.id == ticket.id)
            .unwrap()
            .execution_command,
        Some(retry.id)
    );
    let history = s.task_history(ticket.id, None).unwrap();
    assert!(
        history
            .entries
            .iter()
            .any(|e| e.message == "Push not confirmed"),
        "Keep failed attempt history"
    );
    assert!(history
        .entries
        .iter()
        .any(|e| e.message == "Intent erneut eingereiht"));
}

#[test]
pub(super) fn deleting_failed_intent_is_fenced_and_preserves_execution_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let (store, ticket, failed) = failed_git(&path);
    let body = DeleteFailedTask {
        request_id: RequestId::new(),
        expected_revision: ticket.revision,
        failed_command: failed.id,
    };
    assert!(store
        .delete_failed_task(
            ticket.id,
            DeleteFailedTask {
                request_id: RequestId::new(),
                expected_revision: Revision(ticket.revision.0 - 1),
                ..body.clone()
            }
        )
        .is_err());
    assert!(store
        .delete_failed_task(
            ticket.id,
            DeleteFailedTask {
                request_id: RequestId::new(),
                failed_command: CommandId::new(),
                ..body.clone()
            }
        )
        .is_err());
    assert_eq!(store.task_payload(ticket.id).unwrap().id, ticket.id);
    let deleted = store.delete_failed_task(ticket.id, body.clone()).unwrap();
    assert_eq!(deleted.status, TicketState::Cancelled);
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(
        store.delete_failed_task(ticket.id, body).unwrap().revision,
        deleted.revision
    );
    assert!(store.task_payload(ticket.id).is_err());
    assert!(!store
        .snapshot()
        .unwrap()
        .tickets
        .iter()
        .any(|t| t.id == ticket.id));
    assert_eq!(
        store.command_payload(failed.id).unwrap().state,
        CommandState::Failed
    );
    assert!(store
        .task_history(ticket.id, None)
        .unwrap()
        .entries
        .iter()
        .any(|e| e.message == "Push not confirmed"));
    assert!(store
        .retry_task(
            ticket.id,
            RetryTask {
                request_id: RequestId::new(),
                expected_revision: deleted.revision,
                previous_command: failed.id,
            }
        )
        .is_err());
}

#[test]
pub(super) fn manual_retry_is_durable_deduplicated_and_not_limited_by_automatic_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let (s, mut ticket, mut failed) = failed_git(&path);
    for _ in 0..4 {
        ticket = s.task_payload(ticket.id).unwrap();
        let body = RetryTask {
            request_id: RequestId::new(),
            expected_revision: ticket.revision,
            previous_command: failed.id,
        };
        let next = s.retry_task(ticket.id, body.clone()).unwrap();
        assert_eq!(next.id, ticket.id);
        assert_eq!(next.key, ticket.key);
        assert_eq!(next.prompt, ticket.prompt);
        assert_eq!(
            s.retry_task(ticket.id, body).unwrap().execution_command,
            next.execution_command
        );
        assert!(
            s.retry_task(
                ticket.id,
                RetryTask {
                    request_id: RequestId::new(),
                    expected_revision: ticket.revision,
                    previous_command: failed.id,
                }
            )
            .is_err(),
            "Stale/double clicks cannot duplicate execution"
        );
        failed = s
            .pending(failed.runner_id)
            .unwrap()
            .into_iter()
            .find(|c| Some(c.id) == next.execution_command)
            .unwrap();
        complete(
            &s,
            &failed,
            CommandOutput::TargetGit {
                git_succeeded: false,
                git_summary: "Still blocked".into(),
            },
        );
        ticket = next;
    }
    drop(s);
    let s = Store::open_test(&path).unwrap();
    assert_eq!(
        s.snapshot()
            .unwrap()
            .tickets
            .iter()
            .find(|t| t.id == ticket.id)
            .unwrap()
            .execution_command,
        ticket.execution_command
    );
    assert_eq!(
        s.snapshot()
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.kind == CommandKind::TargetGit)
            .count(),
        5
    );
}

#[test]
pub(super) fn manual_retry_cannot_duplicate_running_work_or_bypass_project_pause() {
    let dir = tempfile::tempdir().unwrap();
    let (s, ticket, failed) = failed_git(&dir.path().join("db"));
    let project = s.snapshot().unwrap().projects[0].clone();
    s.pause_project(
        project.id,
        PauseProject {
            request_id: RequestId::new(),
            expected_revision: project.revision,
            paused: true,
        },
    )
    .unwrap();
    let body = RetryTask {
        request_id: RequestId::new(),
        expected_revision: ticket.revision,
        previous_command: failed.id,
    };
    assert!(s.retry_task(ticket.id, body).is_err());
    assert!(s.pending(failed.runner_id).unwrap().is_empty());
    assert_eq!(
        s.snapshot()
            .unwrap()
            .tickets
            .iter()
            .find(|t| t.id == ticket.id)
            .unwrap()
            .execution_command,
        Some(failed.id)
    );
}

#[test]
pub(super) fn manual_retry_wins_over_an_already_pending_automatic_decision() {
    let dir = tempfile::tempdir().unwrap();
    let (s, ticket, failed) = failed_git(&dir.path().join("db"));
    s.scheduler_tick().unwrap();
    let evaluation = s.pending(failed.runner_id).unwrap().pop().unwrap();
    let ticket = s
        .snapshot()
        .unwrap()
        .tickets
        .into_iter()
        .find(|t| t.id == ticket.id)
        .unwrap();
    let requeued = s
        .retry_task(
            ticket.id,
            RetryTask {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                previous_command: failed.id,
            },
        )
        .unwrap();
    decision(
        &s,
        &evaluation,
        r#"{"action":"retry","reason":"Late model answer"}"#,
    );
    s.scheduler_tick().unwrap();
    assert_eq!(
        s.snapshot()
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.kind == CommandKind::TargetGit)
            .count(),
        2
    );
    assert_eq!(
        s.pending(failed.runner_id).unwrap()[0].id,
        requeued.execution_command.unwrap()
    );
}
