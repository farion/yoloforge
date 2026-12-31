use super::*;

#[test]
pub(super) fn orchestrator_continues_a_failed_intent_once_without_replaying_its_prompt() {
    check_agent_recovery(false);
}

#[test]
pub(super) fn proposed_agent_solution_continues_the_same_session_only_after_approval() {
    check_agent_recovery(true);
}

pub(super) fn check_agent_recovery(needs_approval: bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let (s, tid, failed, old_evaluation) = fixture(&path);
    let ticket = s.task_payload(tid).unwrap();
    let retry = s
        .retry_task(
            tid,
            RetryTask {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                previous_command: failed.id,
            },
        )
        .unwrap();
    let prepare = s
        .pending(failed.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| Some(c.id) == retry.execution_command)
        .unwrap();
    prepared(&s, &prepare);
    decision(
        &s,
        &old_evaluation,
        r#"{"action":"escalate","reason":"Superseded"}"#,
    );
    s.scheduler_tick().unwrap();
    let worker = s
        .pending(failed.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| c.stream_id == failed.stream_id && c.kind == CommandKind::RunAgent)
        .unwrap();
    let fail = |s: &Store, c: &RunnerCommand| {
        complete(
            s,
            c,
            CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: c.session_id(),
                    message_id: agent_message_id(c.id),
                    phase: AgentPhase::Failed,
                    summary: "Local validation stopped after a tool error".into(),
                },
            },
        )
    };
    let archive = |s: &Store, c: &RunnerCommand| {
        s.report_archive(
            c.runner_id,
            c.id,
            ReportArchive {
                ownership_epoch: c.ownership_epoch,
                batch: ArchiveBatch {
                    session_id: c.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![],
                },
            },
        )
        .unwrap();
    };
    fail(&s, &worker);
    s.scheduler_tick().unwrap();
    assert!(s.pending(worker.runner_id).unwrap().is_empty());
    archive(&s, &worker);
    s.scheduler_tick().unwrap();
    let evaluation = s.pending(worker.runner_id).unwrap().pop().unwrap();
    let spec = evaluation.agent_spec.as_ref().unwrap();
    assert!(spec.read_only);
    assert!(spec
        .prompt
        .contains("Local validation stopped after a tool error"));
    decision(
        &s,
        &evaluation,
        if needs_approval {
            r#"{"action":"propose","reason":"Only local validation remains, but it is expensive"}"#
        } else {
            r#"{"action":"continue","reason":"Only local validation remains"}"#
        },
    );
    drop(s);
    let s = Store::open_test(&path).unwrap();
    for _ in 0..3 {
        s.scheduler_tick().unwrap();
    }
    if needs_approval {
        assert!(s.pending(worker.runner_id).unwrap().is_empty());
        assert_eq!(
            s.desktop_snapshot().unwrap().intent_problems[0].solution,
            Some(IntentSolution::ContinueSession)
        );
        let ticket = s.task_payload(tid).unwrap();
        s.accept_intent_solution(
            tid,
            AcceptIntentSolution {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                previous_command: worker.id,
            },
        )
        .unwrap();
        assert!(s.desktop_snapshot().unwrap().intent_problems.is_empty());
    }
    let pending = s.pending(worker.runner_id).unwrap();
    assert_eq!(pending.len(), 1);
    let continued = &pending[0];
    assert!(is_intent_recovery(continued));
    assert_eq!(continued.session_id(), worker.session_id());
    assert_eq!(continued.workspace_spec, worker.workspace_spec);
    let spec = continued.agent_spec.as_ref().unwrap();
    assert_eq!(
        spec.continuation.as_ref().unwrap().previous_command_id,
        worker.id
    );
    assert!(spec.images.is_empty() && spec.files.is_empty());
    assert_eq!(
        s.task_payload(tid).unwrap().execution_command,
        Some(continued.id)
    );
    fail(&s, continued);
    archive(&s, continued);
    for _ in 0..3 {
        s.scheduler_tick().unwrap();
    }
    assert!(s.pending(worker.runner_id).unwrap().is_empty());
    let ticket = s.task_payload(tid).unwrap();
    assert_eq!(ticket.status, TicketState::RecoveryQueued);
    assert!(ticket.routing_note.contains("kein weiterer Versuch"));
    let problems = s.desktop_snapshot().unwrap().intent_problems;
    assert_eq!(problems.len(), 1);
    assert_eq!(
        (problems[0].ticket_id, problems[0].command_id),
        (tid, continued.id)
    );
    s.retry_task(
        tid,
        RetryTask {
            request_id: RequestId::new(),
            expected_revision: ticket.revision,
            previous_command: continued.id,
        },
    )
    .unwrap();
    assert!(s.desktop_snapshot().unwrap().intent_problems.is_empty());
}

#[test]
pub(super) fn manual_retry_supports_failed_workspace_and_ordinary_worker_commands() {
    let dir = tempfile::tempdir().unwrap();
    let (s, tid, failed, _) = fixture(&dir.path().join("db"));
    let ticket = s
        .snapshot()
        .unwrap()
        .tickets
        .into_iter()
        .find(|t| t.id == tid)
        .unwrap();
    let requeued = s
        .retry_task(
            tid,
            RetryTask {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                previous_command: failed.id,
            },
        )
        .unwrap();
    let prepare = s
        .pending(failed.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| Some(c.id) == requeued.execution_command)
        .unwrap();
    assert_eq!(prepare.kind, CommandKind::PrepareWorkspace);
    prepared(&s, &prepare);
    s.scheduler_tick().unwrap();
    let worker = s
        .pending(failed.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| c.stream_id == failed.stream_id && c.kind == CommandKind::RunAgent)
        .unwrap();
    complete(
        &s,
        &worker,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: worker.session_id(),
                message_id: agent_message_id(worker.id),
                phase: AgentPhase::Failed,
                summary: "A tool failed".into(),
            },
        },
    );
    let ticket = s
        .snapshot()
        .unwrap()
        .tickets
        .into_iter()
        .find(|t| t.id == tid)
        .unwrap();
    let requeued = s
        .retry_task(
            tid,
            RetryTask {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                previous_command: worker.id,
            },
        )
        .unwrap();
    let retry = s
        .pending(worker.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| Some(c.id) == requeued.execution_command)
        .unwrap();
    assert_eq!(retry.kind, CommandKind::RunAgent);
    assert_eq!(retry.stream_id, worker.stream_id);
    assert!(retry
        .agent_spec
        .unwrap()
        .prompt
        .contains("Inspect existing work first"));
}

#[tokio::test]
pub(super) async fn retry_endpoint_requires_authentication_and_replays_the_same_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let (s, ticket, failed) = failed_git(&dir.path().join("db"));
    let token = "retry-test-only-0123456789abcdef0123456789";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = factoryd::router(token, s.clone());
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let body = RetryTask {
        request_id: RequestId::new(),
        expected_revision: ticket.revision,
        previous_command: failed.id,
    };
    let response = reqwest::Client::new()
        .post(format!("{url}/v1/tasks/{}/retry", ticket.id))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);
    let client = factory_protocol::client::FactoryClient::new(&url, token).unwrap();
    let next = client.retry_task(ticket.id, &body).await.unwrap();
    assert_ne!(next.execution_command, ticket.execution_command);
    assert_eq!(
        client
            .retry_task(ticket.id, &body)
            .await
            .unwrap()
            .execution_command,
        next.execution_command
    );
    assert_eq!(
        s.snapshot()
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.kind == CommandKind::TargetGit)
            .count(),
        2
    );
    server.abort();
}
