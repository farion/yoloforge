use super::*;

#[test]
pub(super) fn cleanup_after_success_preserves_result_archive_and_unlocks_checkpoint_only_after_proof(
) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let target = command(&store);
    let binding = RuntimeBinding {
        command_id: target.id,
        stream_id: target.stream_id,
        runner_id: target.runner_id,
        ownership_epoch: 1,
        runtime: RuntimeRef {
            container_id: "a".repeat(64),
            started_at: "2026-11-21T00:00:00Z".into(),
        },
        daemon_id: "test-engine".into(),
        endpoint: "http://127.0.0.1:4096".into(),
        workspace: "/work".into(),
    };
    store
        .report_runtime_binding(target.runner_id, target.id, binding.clone())
        .unwrap();
    finish_agent(&store, &target, "Done, tests passed".into());
    let original = store
        .snapshot()
        .unwrap()
        .commands
        .iter()
        .find(|c| c.id == target.id)
        .unwrap()
        .result
        .clone();
    let revision = || {
        store
            .snapshot()
            .unwrap()
            .streams
            .iter()
            .find(|s| s.id == target.stream_id)
            .unwrap()
            .revision
    };
    let t = store
        .request_termination(
            target.id,
            RequestTermination {
                request_id: RequestId::new(),
                expected_stream_revision: revision(),
                runtime: binding.runtime.clone(),
                previous_request: None,
                reason: "Release completed runtime for checkpoint".into(),
            },
        )
        .unwrap();
    assert!(!t.archive_may_be_incomplete);
    assert_eq!(
        store
            .terminal_cleanup_commands(target.runner_id)
            .unwrap()
            .len(),
        1
    );
    assert!(store
        .enqueue(
            target.stream_id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: revision(),
                kind: CommandKind::Checkpoint,
                prompt: None
            }
        )
        .is_err());
    let report = ReportTermination {
        request_id: t.request_id,
        ownership_epoch: 1,
        state: TerminationState::Stopped,
        proof: Some(RemovalProof {
            runtime: binding.runtime,
            daemon_id: binding.daemon_id,
            observed_unix_ms: 2000,
        }),
    };
    let stopped = store
        .report_termination(target.runner_id, target.id, report.clone())
        .unwrap();
    assert_eq!(
        store
            .report_termination(target.runner_id, target.id, report)
            .unwrap(),
        stopped
    );
    assert_eq!(stopped.result, original);
    assert!(!stopped.archive_may_be_incomplete);
    assert!(store
        .terminal_cleanup_commands(target.runner_id)
        .unwrap()
        .is_empty());
    assert!(
        store
            .archive(target.id, 0, None)
            .unwrap()
            .status
            .unwrap()
            .final_scan_complete
    );
    assert!(store
        .continue_agent(
            target.stream_id,
            ContinueAgent {
                request_id: RequestId::new(),
                expected_revision: revision(),
                previous_command_id: target.id,
                prompt: "Must not reuse removed runtime".into()
            }
        )
        .is_err());
    assert!(store
        .enqueue(
            target.stream_id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: revision(),
                kind: CommandKind::Checkpoint,
                prompt: None
            }
        )
        .is_ok());
}

pub(super) fn supervisor(store: &Store, target: &RunnerCommand) -> SupervisorPolicy {
    let snapshot = store.snapshot().unwrap();
    let project = snapshot
        .streams
        .iter()
        .find(|s| s.id == target.stream_id)
        .unwrap()
        .project_id;
    let stream = store
        .create_stream(CreateStream {
            request_id: RequestId::new(),
            project_id: project,
            runner_id: target.runner_id,
            goal: "Session supervisor".into(),
            ticket_ids: vec![],
        })
        .unwrap();
    let p = store
        .set_supervisor(
            project,
            SetSupervisor {
                request_id: RequestId::new(),
                expected_revision: Revision(0),
                stream_id: stream.id,
                enabled: true,
                evaluation_budget: 2,
                interval_seconds: 30,
            },
        )
        .unwrap();
    store.supervisor_tick(p.next_unix_ms).unwrap();
    let prepare = store
        .pending(target.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| c.stream_id == stream.id)
        .unwrap();
    assert_eq!(prepare.kind, CommandKind::PrepareWorkspace);
    store
        .acknowledge(
            target.runner_id,
            prepare.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap();
    store
        .complete(
            target.runner_id,
            prepare.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                result: CommandOutput::Workspace {
                    workspace: Workspace {
                        path: "/supervisor".into(),
                        branch: stream.branch,
                        base_commit: "b".repeat(40),
                    },
                },
            },
        )
        .unwrap();
    store.supervisor_tick(p.next_unix_ms).unwrap();
    p
}
