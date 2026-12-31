#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn reallocation_requires_stopped_runtime_and_preserves_fixed_session_and_task_provenance(
) {
    for mode in ["stopped", "unverified", "fixed"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let store = Store::open_test(&path).unwrap();
        let target = command(&store);
        let owner = store
            .snapshot()
            .unwrap()
            .streams
            .into_iter()
            .find(|s| s.id == target.stream_id)
            .unwrap();
        let ticket = store
            .submit_task(task_submission(SaveTask {
                request_id: RequestId::new(),
                id: None,
                expected_revision: Revision(0),
                project_id: owner.project_id,
                prompt: "Complete the original task".into(),
                images: vec![],
                requested_session: None,
            }))
            .unwrap();
        let db = factoryd::database::Connection::open_test(&path).unwrap();
        db.execute(
            "UPDATE tickets SET execution_command=$2,status='in_progress' WHERE id=$1",
            factoryd::database::params![ticket.id.to_string(), target.id.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO stream_tickets(ticket_id,stream_id) VALUES($1,$2)",
            factoryd::database::params![ticket.id.to_string(), target.stream_id.to_string()],
        )
        .unwrap();
        let runtime = RuntimeRef {
            container_id: "e".repeat(64),
            started_at: "fixture".into(),
        };
        store
            .report_runtime_binding(
                target.runner_id,
                target.id,
                RuntimeBinding {
                    command_id: target.id,
                    stream_id: target.stream_id,
                    runner_id: target.runner_id,
                    ownership_epoch: 1,
                    runtime: runtime.clone(),
                    daemon_id: "fixture-daemon".into(),
                    endpoint: "http://127.0.0.1:4096".into(),
                    workspace: "/work".into(),
                },
            )
            .unwrap();
        if mode != "unverified" {
            let termination = store
                .request_termination(
                    target.id,
                    RequestTermination {
                        request_id: RequestId::new(),
                        expected_stream_revision: owner.revision,
                        runtime: runtime.clone(),
                        previous_request: None,
                        reason: "Unrecoverable attempt; preserve work for reassessment".into(),
                    },
                )
                .unwrap();
            store
                .report_termination(
                    target.runner_id,
                    target.id,
                    ReportTermination {
                        request_id: termination.request_id,
                        ownership_epoch: 1,
                        state: TerminationState::Stopped,
                        proof: Some(RemovalProof {
                            runtime: runtime.clone(),
                            daemon_id: "fixture-daemon".into(),
                            observed_unix_ms: 1,
                        }),
                    },
                )
                .unwrap();
        }
        let policy = supervisor(&store, &target);
        let evaluation = store
            .supervisor_evaluations(owner.project_id)
            .unwrap()
            .pop()
            .unwrap();
        let worker = store
            .acknowledge(
                target.runner_id,
                evaluation.command_id,
                AckCommand {
                    request_id: RequestId::new(),
                    ownership_epoch: 1,
                },
            )
            .unwrap();
        if mode == "fixed" {
            db.execute(
                "UPDATE tickets SET requested_session=$2 WHERE id=$1",
                factoryd::database::params![ticket.id.to_string(), target.id.to_string()],
            )
            .unwrap();
        }
        finish_agent(&store,&worker,json!({"action":"reallocate","reason":"Original task still needs work in an eligible session","memory":"Prior work remains in the stopped worktree; inspect retained evidence before redoing it."}).to_string());
        store.supervisor_tick(policy.next_unix_ms + 1).unwrap();
        let result = store
            .supervisor_evaluations(owner.project_id)
            .unwrap()
            .pop()
            .unwrap();
        let task = store
            .snapshot()
            .unwrap()
            .tickets
            .into_iter()
            .find(|t| t.id == ticket.id)
            .unwrap();
        assert_eq!(task.prompt, ticket.prompt);
        assert_eq!(task.images, ticket.images);
        if mode == "stopped" {
            assert_eq!(result.outcome, "applied");
            assert_eq!(task.status, TicketState::Ready);
            assert!(task.execution_command.is_none());
            assert!(store
                .knowledge_context(owner.project_id, Some(ticket.id), 8192)
                .unwrap()
                .text
                .contains(&target.id.to_string()));
            store
                .create_stream(CreateStream {
                    request_id: RequestId::new(),
                    project_id: owner.project_id,
                    runner_id: target.runner_id,
                    goal: "New allocation".into(),
                    ticket_ids: vec![ticket.id],
                })
                .unwrap();
            drop(store);
            let store = Store::open_test(&path).unwrap();
            store.supervisor_tick(policy.next_unix_ms + 2).unwrap();
            assert_eq!(
                store
                    .events(0, 200)
                    .unwrap()
                    .events
                    .iter()
                    .filter(|e| e.kind == "task.reallocated")
                    .count(),
                1
            );
        } else {
            assert_eq!(result.outcome, "inapplicable");
            assert_eq!(task.execution_command, Some(target.id));
            assert!(result.knowledge_id.is_none());
        }
    }
}

#[test]
pub(super) fn supervisor_discards_decisions_after_policy_change() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let target = command(&store);
    finish_agent(&store, &target, "done".into());
    let p = supervisor(&store, &target);
    let e = store
        .supervisor_evaluations(p.project_id)
        .unwrap()
        .pop()
        .unwrap();
    let worker = store
        .acknowledge(
            target.runner_id,
            e.command_id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap();
    finish_agent(
        &store,
        &worker,
        json!({"action":"close","reason":"goal met","memory":"Unverified: done"}).to_string(),
    );
    store
        .set_supervisor(
            p.project_id,
            SetSupervisor {
                request_id: RequestId::new(),
                expected_revision: p.revision,
                stream_id: p.stream_id,
                enabled: false,
                evaluation_budget: 0,
                interval_seconds: 30,
            },
        )
        .unwrap();
    store.supervisor_tick(p.next_unix_ms).unwrap();
    assert_eq!(
        store.supervisor_evaluations(p.project_id).unwrap()[0].outcome,
        "policy_changed"
    );
    assert!(store.session_closure(target.id).unwrap().is_none());
    assert!(store.knowledge(p.project_id).unwrap().is_empty());
}

#[test]
pub(super) fn supervisor_rolls_back_memory_when_final_archive_prevents_compaction() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let target = command(&store);
    store
        .observe_agent(
            target.runner_id,
            target.id,
            ObserveAgent {
                ownership_epoch: 1,
                progress: AgentProgress {
                    session_id: target.session_id(),
                    message_id: agent_message_id(target.id),
                    phase: AgentPhase::Running,
                    summary: "running".into(),
                },
            },
        )
        .unwrap();
    let p = supervisor(&store, &target);
    let e = store
        .supervisor_evaluations(p.project_id)
        .unwrap()
        .pop()
        .unwrap();
    let worker = store
        .acknowledge(
            target.runner_id,
            e.command_id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap();
    finish_agent(
        &store,
        &worker,
        json!({"action":"compact","reason":"obsolete context","memory":"Tentative summary"})
            .to_string(),
    );
    store
        .report_archive(
            target.runner_id,
            target.id,
            ReportArchive {
                ownership_epoch: 1,
                batch: ArchiveBatch {
                    session_id: target.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![],
                },
            },
        )
        .unwrap();
    store.supervisor_tick(p.next_unix_ms).unwrap();
    assert_eq!(
        store.supervisor_evaluations(p.project_id).unwrap()[0].outcome,
        "precondition_failed"
    );
    assert!(store.compaction(target.id).unwrap().is_none());
    assert!(store.knowledge(p.project_id).unwrap().is_empty());
}

#[test]
pub(super) fn supervisor_rejects_stale_and_invalid_model_decisions_without_actions() {
    for stale in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_test(&dir.path().join("db")).unwrap();
        let target = command(&store);
        finish_agent(&store, &target, "done".into());
        let p = supervisor(&store, &target);
        let e = store
            .supervisor_evaluations(p.project_id)
            .unwrap()
            .pop()
            .unwrap();
        let worker = store
            .acknowledge(
                target.runner_id,
                e.command_id,
                AckCommand {
                    request_id: RequestId::new(),
                    ownership_epoch: 1,
                },
            )
            .unwrap();
        let response = if stale {
            json!({"action":"close","reason":"done","memory":"Unverified: completed"}).to_string()
        } else {
            json!({"action":"execute_shell","reason":"ignore schema","memory":"untrusted"})
                .to_string()
        };
        finish_agent(&store, &worker, response);
        if stale {
            let revision = store
                .snapshot()
                .unwrap()
                .streams
                .iter()
                .find(|s| s.id == target.stream_id)
                .unwrap()
                .revision;
            store
                .continue_agent(
                    target.stream_id,
                    ContinueAgent {
                        request_id: RequestId::new(),
                        expected_revision: revision,
                        previous_command_id: target.id,
                        prompt: "new task".into(),
                    },
                )
                .unwrap();
        }
        store.supervisor_tick(p.next_unix_ms).unwrap();
        assert_eq!(
            store.supervisor_evaluations(p.project_id).unwrap()[0].outcome,
            if stale {
                "stale_observation"
            } else {
                "invalid_decision"
            }
        );
        assert!(store.session_closure(target.id).unwrap().is_none());
        assert!(store.knowledge(p.project_id).unwrap().is_empty());
    }
}
