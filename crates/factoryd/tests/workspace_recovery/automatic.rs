#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn recovery_retries_once_durably_and_resumes_original_task() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let (s, tid, failed, evaluation) = fixture(&path);
    decision(
        &s,
        &evaluation,
        r#"{"action":"retry","reason":"A transient repository lock may have cleared"}"#,
    );
    drop(s);
    let s = Store::open_test(&path).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let snap = s.snapshot().unwrap();
    let attempts = snap
        .commands
        .iter()
        .filter(|c| c.stream_id == failed.stream_id && c.kind == CommandKind::PrepareWorkspace)
        .collect::<Vec<_>>();
    assert_eq!(attempts.len(), 2);
    let retry = attempts.into_iter().find(|c| c.id != failed.id).unwrap();
    assert_eq!(retry.workspace_spec, failed.workspace_spec);
    assert_eq!(
        snap.tickets
            .iter()
            .find(|t| t.id == tid)
            .unwrap()
            .execution_command,
        Some(retry.id)
    );
    prepared(&s, retry);
    s.scheduler_tick().unwrap();
    assert!(s
        .snapshot()
        .unwrap()
        .commands
        .iter()
        .any(|c| c.stream_id == failed.stream_id && c.kind == CommandKind::RunAgent));
}

#[test]
pub(super) fn return_to_draft_fences_the_session_until_the_original_runner_confirms_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let (s, id, failed, evaluation) = fixture(&path);
    let original = s.task_payload(id).unwrap();
    let retried = s
        .retry_task(
            id,
            RetryTask {
                request_id: RequestId::new(),
                expected_revision: original.revision,
                previous_command: failed.id,
            },
        )
        .unwrap();
    let prepare = s
        .pending(failed.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| Some(c.id) == retried.execution_command)
        .unwrap();
    prepared(&s, &prepare);
    decision(
        &s,
        &evaluation,
        r#"{"action":"escalate","reason":"Superseded"}"#,
    );
    s.scheduler_tick().unwrap();
    let worker = s
        .pending(failed.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| c.stream_id == failed.stream_id && c.kind == CommandKind::RunAgent)
        .unwrap();
    let followup = s
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            project_id: original.project_id,
            expected_revision: Revision(0),
            requested_session: Some(worker.session_root()),
            prompt: "Later work".into(),
            images: vec![],
        }))
        .unwrap();
    complete(
        &s,
        &worker,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: worker.session_id(),
                message_id: agent_message_id(worker.id),
                phase: AgentPhase::Failed,
                summary: "Work incomplete".into(),
            },
        },
    );
    let before = s.task_payload(id).unwrap();
    let request = ReturnIntentToDraft {
        request_id: RequestId::new(),
        expected_revision: before.revision,
        previous_command: worker.id,
    };
    assert!(
        s.return_intent_to_draft(id, request.clone()).is_err(),
        "No final archive"
    );
    s.report_archive(
        worker.runner_id,
        worker.id,
        ReportArchive {
            ownership_epoch: worker.ownership_epoch,
            batch: ArchiveBatch {
                session_id: worker.session_id(),
                revision: 1,
                captured_unix_ms: 1,
                final_scan_complete: true,
                messages: vec![],
            },
        },
    )
    .unwrap();
    let reset = s.return_intent_to_draft(id, request.clone()).unwrap();
    assert!(!s.task_payload(id).unwrap().draft);
    let later = s.task_payload(followup.id).unwrap();
    assert_eq!(later.requested_session, None);
    assert_eq!(later.session_prompt_request, None);
    assert_eq!(later.prompt, followup.prompt);
    assert_eq!(
        s.session_closure(worker.id).unwrap().unwrap().reason,
        DISCARDED_SESSION_REASON
    );
    assert!(s
        .prompt_session(
            worker.session_root(),
            PromptSession {
                request_id: RequestId::new(),
                prompt: "Must not reopen".into(),
                images: vec![],
                files: vec![],
            }
        )
        .is_err());
    assert!(s
        .confirm_draft_reset(RunnerId::new(), reset.request_id)
        .is_err());
    drop(s);
    let s = Store::open_test(&path).unwrap();
    assert_eq!(s.return_intent_to_draft(id, request).unwrap(), reset);
    assert_eq!(
        s.pending_draft_reset(worker.runner_id).unwrap(),
        Some(reset.clone())
    );
    let draft = s
        .confirm_draft_reset(worker.runner_id, reset.request_id)
        .unwrap();
    assert_eq!(
        s.confirm_draft_reset(worker.runner_id, reset.request_id)
            .unwrap(),
        draft
    );
    assert!(s.pending_draft_reset(worker.runner_id).unwrap().is_none());
    assert!(draft.draft);
    assert_eq!(draft.status, TicketState::Draft);
    assert_eq!(draft.execution_command, None);
    assert_eq!(draft.requested_session, None);
    assert_eq!(
        (&draft.prompt, &draft.images, &draft.files),
        (&before.prompt, &before.images, &before.files)
    );
    assert!(s
        .snapshot()
        .unwrap()
        .commands
        .iter()
        .any(|c| c.id == worker.id));
}

#[test]
pub(super) fn proposed_workspace_solution_waits_for_current_operator_approval() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let (s, tid, failed, evaluation) = fixture(&path);
    decision(
        &s,
        &evaluation,
        r#"{"action":"propose","reason":"Retry once after the operator confirms the network is back."}"#,
    );
    for _ in 0..3 {
        s.scheduler_tick().unwrap();
    }
    assert!(s.pending(failed.runner_id).unwrap().is_empty());
    let snapshot = s.desktop_snapshot().unwrap();
    assert_eq!(
        snapshot.intent_problems[0].solution,
        Some(IntentSolution::RetryWorkspace)
    );
    let ticket = s.task_payload(tid).unwrap();
    assert_eq!(ticket.status, TicketState::RecoveryQueued);
    let approval = AcceptIntentSolution {
        request_id: RequestId::new(),
        expected_revision: ticket.revision,
        previous_command: failed.id,
    };
    assert!(s
        .accept_intent_solution(
            tid,
            AcceptIntentSolution {
                request_id: RequestId::new(),
                expected_revision: Revision(ticket.revision.0 - 1),
                ..approval.clone()
            }
        )
        .is_err());
    assert!(s
        .accept_intent_solution(
            tid,
            AcceptIntentSolution {
                request_id: RequestId::new(),
                previous_command: evaluation.id,
                ..approval.clone()
            }
        )
        .is_err());
    assert!(s.pending(failed.runner_id).unwrap().is_empty());
    drop(s);
    let s = Store::open_test(&path).unwrap();
    let accepted = s.accept_intent_solution(tid, approval.clone()).unwrap();
    assert_ne!(accepted.execution_command, Some(failed.id));
    assert_eq!(
        s.accept_intent_solution(tid, approval.clone()).unwrap(),
        accepted
    );
    assert!(s
        .accept_intent_solution(
            tid,
            AcceptIntentSolution {
                request_id: RequestId::new(),
                ..approval
            }
        )
        .is_err());
    assert!(
        s.desktop_snapshot().unwrap().intent_problems.is_empty(),
        "Accepting the solution closes its active problem"
    );
    let pending = s.pending(failed.runner_id).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].workspace_spec, failed.workspace_spec);
    assert_eq!(pending[0].kind, CommandKind::PrepareWorkspace);
    prepared(&s, &pending[0]);
    s.scheduler_tick().unwrap();
    assert!(s
        .pending(failed.runner_id)
        .unwrap()
        .iter()
        .any(|c| c.kind == CommandKind::RunAgent && c.stream_id == failed.stream_id));
}

#[test]
pub(super) fn recovery_commissions_one_scoped_repair_and_does_not_recursively_repair_it() {
    let dir = tempfile::tempdir().unwrap();
    let (s, tid, _, evaluation) = fixture(&dir.path().join("db"));
    decision(
        &s,
        &evaluation,
        r#"{"action":"repair","reason":"The Git diagnostic is missing","prompt":"Find the failing Git step and preserve all existing work."}"#,
    );
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let snap = s.snapshot().unwrap();
    assert_eq!(snap.tickets.len(), 2);
    let repair = snap.tickets.iter().find(|t| t.id != tid).unwrap();
    assert_eq!(
        repair.intent_title.as_deref(),
        Some(repair.title.as_str()),
        "An internally named repair must not wait for an unrelated title-generation turn"
    );
    assert!(repair.prompt.as_ref().unwrap().contains("Never reset"));
    assert!(repair
        .prompt
        .as_ref()
        .unwrap()
        .contains("Do not implement the original intent"));
    assert!(snap
        .tickets
        .iter()
        .find(|t| t.id == tid)
        .unwrap()
        .routing_note
        .contains(&repair.key));
    // A repair must not spawn an unbounded chain of repair tasks.
    // Fresh repair intents start their own workspace without routing.
    for c in snap
        .commands
        .iter()
        .filter(|c| c.state == CommandState::Pending && c.kind == CommandKind::RunAgent)
    {
        decision(
            &s,
            c,
            r#"{"action":"new","reason":"Dedicated recovery worker"}"#,
        );
    }
    s.scheduler_tick().unwrap();
    let snap = s.snapshot().unwrap();
    let preparation = snap
        .commands
        .iter()
        .find(|c| c.state == CommandState::Pending && c.kind == CommandKind::PrepareWorkspace)
        .unwrap();
    complete(
        &s,
        preparation,
        CommandOutput::WorkspaceError {
            workspace_error: "Still blocked".into(),
        },
    );
    s.scheduler_tick().unwrap();
    assert_eq!(s.snapshot().unwrap().tickets.len(), 2);
    assert!(s
        .snapshot()
        .unwrap()
        .tickets
        .iter()
        .find(|t| t.id == repair.id)
        .unwrap()
        .routing_note
        .contains("Recovery-Grenze"));
}

#[test]
pub(super) fn changed_intent_discards_pending_recovery_decision() {
    let dir = tempfile::tempdir().unwrap();
    let (s, tid, failed, evaluation) = fixture(&dir.path().join("db"));
    let t = s
        .snapshot()
        .unwrap()
        .tickets
        .into_iter()
        .find(|t| t.id == tid)
        .unwrap();
    s.update_ticket(
        tid,
        UpdateTicket {
            request_id: RequestId::new(),
            expected_revision: t.revision,
            title: Some("Changed by user".into()),
            description: None,
            acceptance_criteria: None,
            priority: None,
            status: None,
        },
    )
    .unwrap();
    decision(&s, &evaluation, r#"{"action":"retry","reason":"Retry"}"#);
    s.scheduler_tick().unwrap();
    assert_eq!(
        s.snapshot()
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.stream_id == failed.stream_id)
            .count(),
        1
    );
}

#[test]
pub(super) fn approved_repair_does_not_retry_original_before_confirmed_target_main_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let (s, tid, failed, evaluation) = fixture(&dir.path().join("db"));
    decision(
        &s,
        &evaluation,
        r#"{"action":"repair","reason":"Investigate Git failure","prompt":"Diagnose and safely fix the preparation."}"#,
    );
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let snap = s.snapshot().unwrap();
    let repair = snap.tickets.iter().find(|t| t.id != tid).unwrap().id;
    let prepare = snap
        .commands
        .iter()
        .find(|c| c.state == CommandState::Pending && c.kind == CommandKind::PrepareWorkspace)
        .unwrap();
    prepared(&s, prepare);
    s.scheduler_tick().unwrap();
    let snap = s.snapshot().unwrap();
    let worker = snap
        .commands
        .iter()
        .find(|c| c.stream_id == prepare.stream_id && c.kind == CommandKind::RunAgent)
        .unwrap();
    decision(&s, worker, "Verified safe repair completed");
    s.scheduler_tick().unwrap();
    let reviewing = s.snapshot().unwrap();
    assert_eq!(
        reviewing
            .tickets
            .iter()
            .find(|t| t.id == repair)
            .unwrap()
            .status,
        TicketState::ValidationQueued
    );
    let reviewer = reviewing
        .commands
        .iter()
        .find(|c| {
            c.state == CommandState::Pending
                && c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer")
        })
        .unwrap();
    decision(&s, reviewer, r#"{"action":"approve"}"#);
    s.scheduler_tick().unwrap();
    let snap = s.snapshot().unwrap();
    assert!(
        !snap
            .tickets
            .iter()
            .find(|t| t.id == repair)
            .unwrap()
            .status
            .completed(),
        "Reviewer approval alone cannot confirm target-main delivery"
    );
    assert_eq!(
        snap.commands
            .iter()
            .filter(|c| c.stream_id == failed.stream_id && c.kind == CommandKind::PrepareWorkspace)
            .count(),
        1
    );
}

#[test]
pub(super) fn repeated_failures_stop_after_three_orchestrator_evaluations() {
    let dir = tempfile::tempdir().unwrap();
    let (s, tid, failed, mut evaluation) = fixture(&dir.path().join("db"));
    for attempt in 0..3 {
        decision(
            &s,
            &evaluation,
            r#"{"action":"retry","reason":"Bounded guarded retry"}"#,
        );
        s.scheduler_tick().unwrap();
        let snap = s.snapshot().unwrap();
        let retry = snap
            .commands
            .iter()
            .find(|c| c.stream_id == failed.stream_id && c.state == CommandState::Pending)
            .unwrap();
        complete(
            &s,
            retry,
            CommandOutput::WorkspaceError {
                workspace_error: "Still failing".into(),
            },
        );
        s.scheduler_tick().unwrap();
        if attempt < 2 {
            evaluation = s
                .snapshot()
                .unwrap()
                .commands
                .into_iter()
                .find(|c| {
                    c.state == CommandState::Pending
                        && c.agent_spec
                            .as_ref()
                            .is_some_and(|a| a.prompt.contains("recovery orchestrator"))
                })
                .unwrap();
        }
    }
    s.scheduler_tick().unwrap();
    let snap = s.snapshot().unwrap();
    assert_eq!(
        snap.commands
            .iter()
            .filter(|c| c.stream_id == failed.stream_id)
            .count(),
        4
    );
    assert!(snap
        .tickets
        .iter()
        .find(|t| t.id == tid)
        .unwrap()
        .routing_note
        .contains("Recovery-Grenze"));
}

#[test]
pub(super) fn invalid_model_decision_escalates_without_creating_work() {
    let dir = tempfile::tempdir().unwrap();
    let (s, _, failed, evaluation) = fixture(&dir.path().join("db"));
    decision(
        &s,
        &evaluation,
        r#"{"action":"retry","reason":"Retry","shell":"git reset --hard"}"#,
    );
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let snap = s.snapshot().unwrap();
    assert_eq!(snap.tickets.len(), 1);
    assert_eq!(
        snap.commands
            .iter()
            .filter(|c| c.stream_id == failed.stream_id)
            .count(),
        1
    );
}
