#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn manual_retry_starts_a_fresh_session_without_waiting_for_archive_or_routing() {
    let s = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Retry routing".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let intent = s
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project.id,
            requested_session: None,
            prompt: "Implement this request".into(),
            images: vec![],
        }))
        .unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    route_new(&s, intent.id);
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let first = s.pending(runner).unwrap().pop().unwrap();
    complete(
        &s,
        &first,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: first.session_id(),
                message_id: agent_message_id(first.id),
                phase: AgentPhase::Failed,
                summary: format!("{SESSION_STOPPED_PREFIX}\nNo final response"),
            },
        },
    );
    let blocked = s.task_payload(intent.id).unwrap();
    let queued = s
        .retry_task(
            intent.id,
            RetryTask {
                request_id: RequestId::new(),
                expected_revision: blocked.revision,
                previous_command: first.id,
            },
        )
        .unwrap();
    assert_eq!(queued.status, TicketState::Backlog);
    assert_eq!(queued.id, intent.id);
    assert_eq!(queued.prompt, intent.prompt);
    assert!(queued.execution_command.is_none() && queued.requested_session.is_none());
    s.scheduler_tick().unwrap();
    assert!(s.pending(runner).unwrap().iter().all(|c| c
        .agent_spec
        .as_ref()
        .is_none_or(|a| a.role != "orchestrator")));
    assert!(s
        .pending(runner)
        .unwrap()
        .iter()
        .any(|c| c.kind == CommandKind::PrepareWorkspace && c.stream_id != first.stream_id));
}

#[test]
pub(super) fn stopped_intent_continues_the_same_session_once_then_allows_manual_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Continue stopped session".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let intent = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Finish the work".into(),
            description: "Keep existing work".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let first = s.pending(runner).unwrap().pop().unwrap();
    let stopped = |s: &Store, cmd: &RunnerCommand| {
        complete(
            s,
            cmd,
            CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: cmd.session_id(),
                    message_id: agent_message_id(cmd.id),
                    phase: AgentPhase::Failed,
                    summary: format!("{SESSION_STOPPED_PREFIX}\nNo final response"),
                },
            },
        );
    };
    stopped(&s, &first);
    s.scheduler_tick().unwrap();
    assert!(s.pending(runner).unwrap().is_empty());
    final_archive(&s, &first);
    drop(s);
    let s = Store::open_test(&path).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    let next = &pending[0];
    assert_eq!(next.session_id(), first.session_id());
    assert_eq!(next.workspace_spec, first.workspace_spec);
    assert_eq!(
        next.agent_spec
            .as_ref()
            .unwrap()
            .continuation
            .as_ref()
            .unwrap()
            .previous_command_id,
        first.id
    );
    assert_eq!(
        s.task_payload(intent.id).unwrap().execution_command,
        Some(next.id)
    );
    stopped(&s, next);
    final_archive(&s, next);
    s.scheduler_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    assert!(pending
        .iter()
        .all(|command| command.stream_id != first.stream_id));
    assert_eq!(
        s.task_payload(intent.id).unwrap().execution_command,
        Some(next.id)
    );
    assert_eq!(
        s.task_payload(intent.id).unwrap().status,
        TicketState::RecoveryQueued
    );
}

#[test]
pub(super) fn recovery_answer_restarts_diagnosis_but_does_not_authorize_a_retry() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open_test(&dir.path().join("db")).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Recovery question".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let ticket = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Finish the work".into(),
            description: "Keep existing work".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let failed = s.pending(runner).unwrap().pop().unwrap();
    complete(
        &s,
        &failed,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: failed.session_id(),
                message_id: agent_message_id(failed.id),
                phase: AgentPhase::Failed,
                summary: "The destination was not specified".into(),
            },
        },
    );
    final_archive(&s, &failed);
    s.scheduler_tick().unwrap();
    let diagnosis = s.pending(runner).unwrap().pop().unwrap();
    let diagnosis = if diagnosis.kind == CommandKind::PrepareWorkspace {
        prepare(&s, &diagnosis);
        s.scheduler_tick().unwrap();
        s.pending(runner).unwrap().pop().unwrap()
    } else {
        diagnosis
    };
    assert!(diagnosis.agent_spec.as_ref().unwrap().read_only);
    agent_reply(
        &s,
        &diagnosis,
        r#"{"action":"clarify","question":"Which destination is intended?"}"#,
    );
    s.scheduler_tick().unwrap();
    assert!(s.pending(runner).unwrap().is_empty());
    let [question]: [Question; 1] = s.snapshot().unwrap().questions.try_into().unwrap();
    assert_eq!(
        s.task_payload(ticket.id).unwrap().status,
        TicketState::RecoveryNeedsReply
    );
    s.answer_question(
        question.id,
        AnswerQuestion {
            request_id: RequestId::new(),
            legacy_revision: None,
            answer: serde_json::json!({"response":"Use the existing destination."}),
        },
    )
    .unwrap();
    s.scheduler_tick().unwrap();
    let reassessment = s.pending(runner).unwrap().pop().unwrap();
    let spec = reassessment.agent_spec.as_ref().unwrap();
    assert!(spec.read_only && spec.prompt.contains("Use the existing destination."));
    agent_reply(
        &s,
        &reassessment,
        r#"{"action":"continue","reason":"The user supplied the destination"}"#,
    );
    s.scheduler_tick().unwrap();
    assert!(s.pending(runner).unwrap().is_empty());
    assert_eq!(
        s.task_payload(ticket.id).unwrap().execution_command,
        Some(failed.id)
    );
}

#[test]
pub(super) fn legacy_checkout_block_resumes_review_after_restart_without_reimplementing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Existing project".into(),
            repository: "/source/project".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let ticket = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Existing change".into(),
            description: "Existing change".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let implementation = s.pending(runner).unwrap().pop().unwrap();
    factoryd::database::Connection::open_test(&path)
        .unwrap()
        .execute(
            "UPDATE command_agents SET defer_publication=false WHERE command_id=$1",
            [implementation.id.to_string()],
        )
        .unwrap();
    agent_reply(&s, &implementation, &format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: Lokale Änderungen überschneiden sich mit dem Ergebnis; die Übernahme bleibt vorbereitet, nichts wurde überschrieben.\n\nAgentenergebnis:\nExisting result"));
    final_archive(&s, &implementation);
    drop(s);

    let s = Store::open_test(&path).unwrap();
    let current = || {
        s.snapshot()
            .unwrap()
            .tickets
            .into_iter()
            .find(|t| t.id == ticket.id)
            .unwrap()
    };
    assert_eq!(current().status, TicketState::RecoveryQueued);
    assert!(!s
        .claim_publication_recovery(runner, implementation.id, RequestId::new())
        .unwrap());
    s.scheduler_tick().unwrap();
    assert_eq!(current().status, TicketState::ValidationQueued);
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    approve_review(&s, runner);
    let [publication]: [RunnerCommand; 1] = s.pending(runner).unwrap().try_into().unwrap();
    let agent = publication.agent_spec.as_ref().unwrap();
    assert_eq!(agent.role, MERGER_ROLE);
    assert_eq!(
        agent.prompt,
        format!("{DIRECT_MERGE_PREFIX}{}", implementation.id)
    );
    agent_reply(&s, &publication, PUBLICATION_CONFIRMED_PREFIX);
    assert_eq!(current().status, TicketState::TargetMainPending);
}

#[test]
pub(super) fn unchanged_implementation_requires_a_justified_approval_or_an_actionable_blocker() {
    for read_only in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open_test(&path).unwrap();
        let project = s
            .create_project(CreateProject {
                logo: None,
                key: None,
                request_id: RequestId::new(),
                name: "Validation".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        configure_models(&s);
        let (request, report) = if read_only {
            (
                "Analyze the Overview without editing it",
                "The Overview mixes the queue and execution statuses across six columns.",
            )
        } else {
            (
                "Reduce the Overview to four columns",
                "I would reduce the Overview to four columns. I did not change anything.",
            )
        };
        let intent = s
            .create_ticket(CreateTicket {
                request_id: RequestId::new(),
                project_id: project.id,
                title: request.into(),
                description: request.into(),
                acceptance_criteria: String::new(),
                priority: 1,
            })
            .unwrap();
        let runner = RunnerId::new();
        s.autostart_runner(runner).unwrap();
        s.scheduler_tick().unwrap();
        prepare(&s, &s.pending(runner).unwrap()[0]);
        s.scheduler_tick().unwrap();
        let implementation = s.pending(runner).unwrap().pop().unwrap();
        assert!(implementation
            .agent_spec
            .as_ref()
            .unwrap()
            .prompt
            .contains("call the question tool"));
        agent_reply(&s, &implementation, &format!("{PUBLICATION_PREPARED_PREFIX}\n{NO_GIT_CHANGES_MARKER}\n\nAgentenergebnis:\n{report}"));
        s.scheduler_tick().unwrap();
        prepare(&s, &s.pending(runner).unwrap()[0]);
        s.scheduler_tick().unwrap();
        let reviewer = s.pending(runner).unwrap().pop().unwrap();
        assert!(reviewer
            .agent_spec
            .as_ref()
            .unwrap()
            .prompt
            .contains("a proposal"));
        agent_reply(&s, &reviewer, r#"{"action":"approve"}"#);
        s.scheduler_tick().unwrap();
        let current = || {
            s.snapshot()
                .unwrap()
                .tickets
                .into_iter()
                .find(|t| t.id == intent.id)
                .unwrap()
        };
        assert_eq!(current().status, TicketState::ValidationQueued);
        assert!(
            s.pending(runner).unwrap().is_empty(),
            "No Merger without a justified approval"
        );
        factoryd::database::Connection::open_test(&path)
            .unwrap()
            .execute(
                "UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1 AND step='review'",
                [intent.id.to_string()],
            )
            .unwrap();
        s.scheduler_tick().unwrap();
        let reviewer = s.pending(runner).unwrap().pop().unwrap();
        if read_only {
            agent_reply(
                &s,
                &reviewer,
                r#"{"action":"approve","no_change_reason":"The report identifies how the six Overview columns mix queue and execution statuses; the request was analysis only."}"#,
            );
            s.scheduler_tick().unwrap();
            assert_eq!(current().status, TicketState::WaitingAcceptance);
            assert!(current().state_changed_unix_ms > 0);
            assert!(
                s.pending(runner).unwrap().is_empty(),
                "No publication or invented main receipt for a justified no-change result"
            );
        } else {
            agent_reply(
                &s,
                &reviewer,
                r#"{"action":"rework","problem":"The requested four-column Overview was not implemented.","evidence":"The Implementer explicitly reports that nothing was changed and only proposes the reduction.","followup":"Implement the requested four-column Overview instead of only describing a proposal."}"#,
            );
            s.scheduler_tick().unwrap();
            s.scheduler_tick().unwrap();
            assert!(matches!(
                current().status,
                TicketState::ReworkQueued
                    | TicketState::ImplementationStarting
                    | TicketState::InProgress
            ));
            assert!(s.desktop_snapshot().unwrap().intent_problems.is_empty());
        }
    }
}
