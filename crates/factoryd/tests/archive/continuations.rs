use super::*;

#[test]
pub(super) fn session_closure_prevents_continuation_and_preserves_archive_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open_test(&path).unwrap();
    let c = command(&store);
    let close = CloseSession {
        request_id: RequestId::new(),
        expected_stream_revision: store.snapshot().unwrap().streams[0].revision,
        reason: "Goal reached; retire this session".into(),
    };
    assert!(store.close_session(c.id, close).is_err());
    store
        .report_archive(
            c.runner_id,
            c.id,
            ReportArchive {
                ownership_epoch: 1,
                batch: ArchiveBatch {
                    session_id: c.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![json!({"id":"msg_provenance","text":"retained"})],
                },
            },
        )
        .unwrap();
    store
        .complete(
            c.runner_id,
            c.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                result: CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: c.session_id(),
                        message_id: agent_message_id(c.id),
                        phase: AgentPhase::Succeeded,
                        summary: "done".into(),
                    },
                },
            },
        )
        .unwrap();
    let close = CloseSession {
        request_id: RequestId::new(),
        expected_stream_revision: store.snapshot().unwrap().streams[0].revision,
        reason: "Goal reached; retire this session".into(),
    };
    let closure = store.close_session(c.id, close.clone()).unwrap();
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.close_session(c.id, close).unwrap(), closure);
    assert_eq!(store.session_closure(c.id).unwrap(), Some(closure));
    assert_eq!(
        store.archive(c.id, 0, None).unwrap().entries[0].message["text"],
        "retained"
    );
    let revision = store.snapshot().unwrap().streams[0].revision;
    assert!(store
        .continue_agent(
            c.stream_id,
            ContinueAgent {
                request_id: RequestId::new(),
                expected_revision: revision,
                previous_command_id: c.id,
                prompt: "too late".into()
            }
        )
        .is_err());
    let fresh = store
        .enqueue(
            c.stream_id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: revision,
                kind: CommandKind::RunAgent,
                prompt: Some("new session with project knowledge".into()),
            },
        )
        .unwrap();
    assert_ne!(fresh.session_id(), c.session_id());
}

#[test]
pub(super) fn continuation_keeps_root_session_and_rejects_stale_parent_or_missing_archive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open_test(&path).unwrap();
    let first = command(&store);
    let result = CommandResult {
        request_id: RequestId::new(),
        ownership_epoch: 1,
        result: CommandOutput::Agent {
            agent: AgentProgress {
                session_id: first.session_id(),
                message_id: agent_message_id(first.id),
                phase: AgentPhase::Succeeded,
                summary: "done".into(),
            },
        },
    };
    store.complete(first.runner_id, first.id, result).unwrap();
    let body = ContinueAgent {
        request_id: RequestId::new(),
        expected_revision: store.snapshot().unwrap().streams[0].revision,
        previous_command_id: first.id,
        prompt: "Use previous context".into(),
    };
    assert!(store.continue_agent(first.stream_id, body.clone()).is_err());
    store
        .report_archive(
            first.runner_id,
            first.id,
            ReportArchive {
                ownership_epoch: 1,
                batch: ArchiveBatch {
                    session_id: first.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![],
                },
            },
        )
        .unwrap();
    let follow = store.continue_agent(first.stream_id, body.clone()).unwrap();
    assert_eq!(follow.session_id(), first.session_id());
    assert_ne!(follow.id, first.id);
    assert_eq!(
        follow
            .agent_spec
            .as_ref()
            .unwrap()
            .continuation
            .as_ref()
            .unwrap()
            .previous_command_id,
        first.id
    );
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.continue_agent(first.stream_id, body).unwrap(), follow);
    let ack = AckCommand {
        request_id: RequestId::new(),
        ownership_epoch: 1,
    };
    assert!(store
        .acknowledge_supported(follow.runner_id, follow.id, ack.clone(), false)
        .is_err());
    store
        .acknowledge_supported(follow.runner_id, follow.id, ack.clone(), true)
        .unwrap();
    assert!(store
        .acknowledge_supported(follow.runner_id, follow.id, ack, false)
        .is_err());
    let progress = AgentProgress {
        session_id: first.session_id(),
        message_id: agent_message_id(follow.id),
        phase: AgentPhase::Running,
        summary: "follow-up".into(),
    };
    store
        .observe_agent(
            follow.runner_id,
            follow.id,
            ObserveAgent {
                ownership_epoch: 1,
                progress: progress.clone(),
            },
        )
        .unwrap();
    assert!(store
        .observe_agent(
            follow.runner_id,
            follow.id,
            ObserveAgent {
                ownership_epoch: 1,
                progress: AgentProgress {
                    session_id: agent_session_id(follow.id),
                    ..progress.clone()
                }
            }
        )
        .is_err());
    store
        .report_archive(
            follow.runner_id,
            follow.id,
            ReportArchive {
                ownership_epoch: 1,
                batch: ArchiveBatch {
                    session_id: first.session_id(),
                    revision: 1,
                    captured_unix_ms: 2,
                    final_scan_complete: true,
                    messages: vec![],
                },
            },
        )
        .unwrap();
    store
        .complete(
            follow.runner_id,
            follow.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                result: CommandOutput::Agent {
                    agent: AgentProgress {
                        phase: AgentPhase::Succeeded,
                        ..progress
                    },
                },
            },
        )
        .unwrap();
    let body = ContinueAgent {
        request_id: RequestId::new(),
        expected_revision: store.snapshot().unwrap().streams[0].revision,
        previous_command_id: first.id,
        prompt: "stale parent".into(),
    };
    assert!(store.continue_agent(first.stream_id, body.clone()).is_err());
    let third = store
        .continue_agent(
            first.stream_id,
            ContinueAgent {
                previous_command_id: follow.id,
                ..body
            },
        )
        .unwrap();
    assert_eq!(third.session_root(), first.id);
}
