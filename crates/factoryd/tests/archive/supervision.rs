#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn pending_followup_fences_an_already_running_supervisor_close_decision() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let target = command(&store);
    store
        .complete(
            target.runner_id,
            target.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                result: CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: target.session_id(),
                        message_id: agent_message_id(target.id),
                        phase: AgentPhase::Succeeded,
                        summary: "done".into(),
                    },
                },
            },
        )
        .unwrap();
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
    let policy = supervisor(&store, &target);
    let eval = store
        .pending(target.runner_id)
        .unwrap()
        .into_iter()
        .find(|c| c.stream_id == policy.stream_id && c.kind == CommandKind::RunAgent)
        .unwrap();
    store
        .acknowledge(
            target.runner_id,
            eval.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap();
    store
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: policy.project_id,
            prompt: "Continue this work".into(),
            images: vec![],
            requested_session: Some(target.id),
        }))
        .unwrap();
    store.complete(target.runner_id,eval.id,CommandResult{request_id:RequestId::new(),ownership_epoch:1,result:CommandOutput::Agent{agent:AgentProgress{session_id:eval.session_id(),message_id:agent_message_id(eval.id),phase:AgentPhase::Succeeded,summary:r#"{"action":"close","reason":"Goal complete","memory":"The previous task completed"}"#.into()}}}).unwrap();
    store.supervisor_tick(policy.next_unix_ms).unwrap();
    assert_eq!(
        store.supervisor_evaluations(policy.project_id).unwrap()[0].outcome,
        "pending_work_preserves_session"
    );
    assert!(store.session_closure(target.id).unwrap().is_none());
}

#[test]
pub(super) fn autonomous_supervisor_applies_once_with_memory_and_durable_budget() {
    for action in ["compact", "close", "terminate"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let store = Store::open_test(&path).unwrap();
        let target = command(&store);
        let image =
            PromptImage::from_bytes("evidence.png".into(), b"\x89PNG\r\n\x1a\nfixture").unwrap();
        {
            use sha2::{Digest, Sha256};
            let decoded = b"\x89PNG\r\n\x1a\nfixture".to_vec();
            let blob_digest = format!("{:x}", Sha256::digest(&decoded));
            let enc_hash = format!("{:x}", Sha256::digest(image.data.as_bytes()));
            let conn = factoryd::database::Connection::open_test(&path).unwrap();
            conn.execute(
                "INSERT INTO input_blobs(digest,content) VALUES($1,$2) ON CONFLICT DO NOTHING",
                factoryd::database::params![blob_digest, decoded],
            )
            .unwrap();
            conn.execute("INSERT INTO command_attachments(command_id,kind,position,name,mime,blob_digest,encoded_sha256)
                VALUES($1,'image',0,$2,$3,$4,$5)",
                factoryd::database::params![target.id.to_string(), image.name, image.mime, blob_digest, enc_hash]).unwrap();
        }
        if matches!(action, "terminate" | "close") {
            store
                .report_runtime_binding(
                    target.runner_id,
                    target.id,
                    RuntimeBinding {
                        command_id: target.id,
                        stream_id: target.stream_id,
                        runner_id: target.runner_id,
                        ownership_epoch: 1,
                        runtime: RuntimeRef {
                            container_id: "a".repeat(64),
                            started_at: "2026-11-21T00:00:00Z".into(),
                        },
                        daemon_id: "original-engine".into(),
                        endpoint: "http://127.0.0.1:4096".into(),
                        workspace: "/work/target".into(),
                    },
                )
                .unwrap();
        }
        if action == "close" {
            finish_agent(&store, &target, "Goal reached and tests passed".into());
        } else {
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
        }
        let policy = supervisor(&store, &target);
        let evaluation = store
            .supervisor_evaluations(policy.project_id)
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
        assert!(worker.agent_spec.as_ref().unwrap().read_only);
        assert_eq!(worker.agent_spec.as_ref().unwrap().images, vec![image]);
        finish_agent(&store,&worker,json!({"action":action,"reason":"Context and goal assessed","memory":"Unverified observation: tests reported passing; retain the source archive."}).to_string());
        drop(store);
        let store = Store::open_test(&path).unwrap();
        store.supervisor_tick(policy.next_unix_ms).unwrap();
        store.supervisor_tick(policy.next_unix_ms).unwrap();
        let evaluations = store.supervisor_evaluations(policy.project_id).unwrap();
        assert_eq!(evaluations.len(), 1);
        let applied = &evaluations[0];
        assert!(applied.resolved);
        assert_eq!(applied.outcome, "applied");
        assert!(applied.knowledge_id.is_some());
        assert_eq!(store.knowledge(policy.project_id).unwrap().len(), 1);
        assert_eq!(
            store
                .supervisor_policy(policy.project_id)
                .unwrap()
                .unwrap()
                .remaining_evaluations,
            1
        );
        if action == "terminate" {
            let t = store.termination(target.id).unwrap().unwrap();
            assert_eq!(t.request_id, applied.action_request_id.unwrap());
            assert_eq!(t.state, TerminationState::Requested);
            assert_eq!(t.binding.unwrap().runtime, applied.runtime.clone().unwrap());
            // Autonomous request is not evidence of process termination.
            assert_eq!(
                store
                    .snapshot()
                    .unwrap()
                    .commands
                    .iter()
                    .find(|c| c.id == target.id)
                    .unwrap()
                    .state,
                CommandState::Accepted
            );
        } else if action == "compact" {
            assert_eq!(
                store.compaction(target.id).unwrap().unwrap().request_id,
                applied.action_request_id.unwrap()
            );
        } else {
            assert_eq!(
                store
                    .session_closure(target.id)
                    .unwrap()
                    .unwrap()
                    .request_id,
                applied.action_request_id.unwrap()
            );
            let cleanup = store.termination(target.id).unwrap().unwrap();
            assert_eq!(cleanup.request_id, applied.action_request_id.unwrap());
            assert!(!cleanup.archive_may_be_incomplete);
        }
        let revision = store
            .snapshot()
            .unwrap()
            .streams
            .iter()
            .find(|s| s.id == policy.stream_id)
            .unwrap()
            .revision;
        assert!(store
            .enqueue(
                policy.stream_id,
                EnqueueCommand {
                    request_id: RequestId::new(),
                    expected_revision: revision,
                    kind: CommandKind::RunAgent,
                    prompt: Some("do normal work".into())
                }
            )
            .is_err());
    }
}

#[test]
pub(super) fn supervisor_followup_is_once_in_same_session_and_yields_to_budget_and_interview() {
    for mode in ["continue", "conflict", "budget", "interview"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let store = Store::open_test(&path).unwrap();
        let mut target = command(&store);
        if mode == "interview" {
            target.agent_spec.as_mut().unwrap().prompt = "Grill me before implementing".into();
            factoryd::database::Connection::open_test(&path)
                .unwrap()
                .execute(
                    "UPDATE command_agents SET prompt_utf8=$1 WHERE command_id=$2",
                    factoryd::database::params![
                        b"Grill me before implementing".to_vec(),
                        target.id.to_string()
                    ],
                )
                .unwrap();
        }
        finish_agent(
            &store,
            &target,
            if mode == "conflict" {
                format!("{PUBLICATION_CONFLICT_PREFIX}\nresult.txt overlaps with another result")
            } else {
                "Implementation present but requested tests were not run".into()
            },
        );
        let policy = supervisor(&store, &target);
        let evaluation = store
            .supervisor_evaluations(policy.project_id)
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
        if mode == "budget" {
            store
                .set_token_budget(
                    policy.project_id,
                    SetTokenBudget {
                        request_id: RequestId::new(),
                        expected_revision: Revision(0),
                        limits: TokenLimits {
                            work: Some(0),
                            orchestration: None,
                            memory: None,
                        },
                    },
                )
                .unwrap();
        }
        finish_agent(&store,&worker,json!({"action":"continue","reason":"Requested tests are missing","memory":"Tests are still unverified","followup":"Run the originally requested tests and fix failures."}).to_string());
        store.supervisor_tick(policy.next_unix_ms + 1).unwrap();
        let resolved = store
            .supervisor_evaluations(policy.project_id)
            .unwrap()
            .pop()
            .unwrap();
        if matches!(mode, "continue" | "conflict") {
            assert_eq!(resolved.outcome, "applied");
            let id = resolved.followup_command_id.unwrap();
            let next = store
                .pending(target.runner_id)
                .unwrap()
                .into_iter()
                .find(|c| c.id == id)
                .unwrap();
            assert_eq!(next.session_id(), target.session_id());
            assert_eq!(next.stream_id, target.stream_id);
            assert_eq!(
                next.agent_spec
                    .as_ref()
                    .unwrap()
                    .continuation
                    .as_ref()
                    .unwrap()
                    .previous_command_id,
                target.id
            );
            assert!(!next.agent_spec.as_ref().unwrap().read_only);
            assert!(resolved.knowledge_id.is_some());
            drop(store);
            let store = Store::open_test(&path).unwrap();
            store.supervisor_tick(policy.next_unix_ms + 2).unwrap();
            assert_eq!(
                store
                    .snapshot()
                    .unwrap()
                    .commands
                    .iter()
                    .filter(|c| c.agent_spec.as_ref().is_some_and(|s| s
                        .continuation
                        .as_ref()
                        .is_some_and(|v| v.previous_command_id == target.id)))
                    .count(),
                1
            );
        } else {
            assert_eq!(
                resolved.outcome,
                if mode == "budget" {
                    "precondition_failed"
                } else {
                    "human_interview_preserves_session"
                }
            );
            assert!(resolved.followup_command_id.is_none() && resolved.knowledge_id.is_none());
        }
    }
}

#[test]
pub(super) fn supervisor_cannot_close_a_session_with_an_unpublished_parallel_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let target = command(&store);
    finish_agent(
        &store,
        &target,
        format!("{PUBLICATION_CONFLICT_PREFIX}\nresult.txt needs resolution"),
    );
    let policy = supervisor(&store, &target);
    let evaluation = store
        .supervisor_evaluations(policy.project_id)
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
    assert!(worker
        .agent_spec
        .as_ref()
        .unwrap()
        .prompt
        .contains("do not close"));
    finish_agent(&store,&worker,json!({"action":"close","reason":"Model overlooked the conflict","memory":"Claimed complete"}).to_string());
    store.supervisor_tick(policy.next_unix_ms + 1).unwrap();
    let result = store
        .supervisor_evaluations(policy.project_id)
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(result.outcome, "publication_conflict_preserves_session");
    assert!(result.knowledge_id.is_none());
    assert!(store.session_closure(target.id).unwrap().is_none());
}
