use factory_core::*;
use factory_protocol::{directs::*, models::SubmitTaskWithModel, *};
use factoryd::store::Store;

#[test]
fn postgres_prompt_schema_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    drop(Store::open_test(&path).unwrap());
    Store::open_test(&path).unwrap().snapshot().unwrap();
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    let version: u32 = db
        .query_row("SELECT version FROM factory_schema", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, factoryd::store::SCHEMA_VERSION);
    for table in [
        "deferred_manual_turns",
        "session_prompt_queue",
        "session_prompt_queue_seals",
        "session_model_overrides",
        "session_mcp_overrides",
        "session_optional_mcps",
    ] {
        db.prepare(&format!("SELECT * FROM {table}")).unwrap();
    }
}

#[test]
fn direct_turn_is_durable_and_follow_up_leaves_session_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open_test(&path).unwrap();
    let runner = RunnerId::new();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            key: None,
            logo: None,
            name: "Direct test".into(),
            repository: "/tmp/direct-project".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    store
        .update_profile(
            project.id,
            UpdateProfile {
                request_id: RequestId::new(),
                expected_revision: project.revision,
                profile: ExecutionProfile {
                    provider_id: "provider".into(),
                    model_id: "model".into(),
                    ..Default::default()
                },
            },
        )
        .unwrap();
    let create = CreateDirect {
        request_id: RequestId::new(),
        project_id: project.id,
    };
    let direct = store.create_direct(create.clone()).unwrap();
    assert_eq!(store.create_direct(create).unwrap().id, direct.id);
    assert!(store.pending(runner).unwrap().is_empty());
    let first = PromptDirect {
        request_id: RequestId::new(),
        prompt: "What should we build?".into(),
        selection: Some(DirectSelection {
            reasoning: Default::default(),
            runner_id: runner,
            model: None,
            optional_mcps: None,
        }),
        images: vec![],
        files: vec![],
    };
    let prepare = store
        .prompt_direct(direct.id, first.clone())
        .unwrap()
        .current_command_id
        .unwrap();
    assert!(store
        .delete_direct(
            direct.id,
            DeleteDirect {
                request_id: RequestId::new(),
                only_if_empty: false
            }
        )
        .is_err());
    assert_eq!(
        store
            .prompt_direct(direct.id, first.clone())
            .unwrap()
            .current_command_id,
        Some(prepare)
    );
    assert!(
        store
            .prompt_direct(
                direct.id,
                PromptDirect {
                    request_id: RequestId::new(),
                    ..first
                }
            )
            .is_err(),
        "A follow-up cannot change the Direct's pinned settings"
    );
    let archive = |archived| SetDirectArchived {
        request_id: RequestId::new(),
        archived,
    };
    drop(store);
    let store = Store::open_test(&path).unwrap();
    let command = store.pending(runner).unwrap().pop().unwrap();
    assert_eq!(command.id, prepare);
    let ack = || AckCommand {
        request_id: RequestId::new(),
        ownership_epoch: command.ownership_epoch,
    };
    store.acknowledge(runner, prepare, ack()).unwrap();
    store
        .complete(
            runner,
            prepare,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: command.ownership_epoch,
                result: CommandOutput::Workspace {
                    workspace: Workspace {
                        path: "/tmp/direct-workspace".into(),
                        branch: command.workspace_spec.unwrap().branch,
                        base_commit: "a".repeat(40),
                    },
                },
            },
        )
        .unwrap();
    let agent = store
        .pending(runner)
        .unwrap()
        .pop()
        .expect("Preparation should dispatch the first turn");
    assert_eq!(agent.agent_spec.as_ref().unwrap().role, ROLE);
    assert!(!agent.agent_spec.as_ref().unwrap().read_only);
    assert_eq!(
        agent.agent_spec.as_ref().unwrap().prompt,
        "What should we build?"
    );
    let state = store.list_directs(project.id).unwrap().pop().unwrap();
    assert_eq!(state.root_command_id, Some(agent.id));
    assert_eq!(state.state, DirectState::Open);
    let options = store.session_options(agent.id).unwrap();
    assert_eq!(options.model.model_id, "model");
    assert!(options.optional_mcps.is_empty());
    assert!(store
        .set_session_options(
            agent.id,
            SetSessionOptions {
                request_id: RequestId::new(),
                change: SessionOptionChange::OptionalMcps(vec![])
            },
            &[runner]
        )
        .unwrap());
    assert!(store.snapshot().unwrap().tickets.is_empty());
    assert_eq!(
        store
            .set_direct_archived(direct.id, archive(false))
            .unwrap()
            .state,
        DirectState::Open
    );
    store.acknowledge(runner, agent.id, ack()).unwrap();
    let running = AgentProgress {
        session_id: agent.session_id(),
        message_id: agent_message_id(agent.id),
        phase: AgentPhase::Running,
        summary: "OpenCode execution active".into(),
    };
    store
        .observe_agent(
            runner,
            agent.id,
            ObserveAgent {
                ownership_epoch: agent.ownership_epoch,
                progress: running,
            },
        )
        .unwrap();
    assert!(store
        .set_session_options(
            agent.id,
            SetSessionOptions {
                request_id: RequestId::new(),
                change: SessionOptionChange::OptionalMcps(vec![])
            },
            &[runner]
        )
        .unwrap());
    assert_eq!(store.pending(runner).unwrap()[0].id, agent.id);
    let followup = |prompt: &str| PromptSession {
        request_id: RequestId::new(),
        prompt: prompt.into(),
        images: vec![],
        files: vec![],
    };
    let one = followup("First queued direction");
    let two = followup("Second queued direction");
    assert!(store
        .queue_session_prompt(agent.id, one.clone(), &[])
        .is_err());
    let receipt = store
        .queue_session_prompt(agent.id, one.clone(), &[runner])
        .unwrap();
    assert_eq!(receipt.command_id, agent.id);
    assert_eq!(
        store
            .queue_session_prompt(agent.id, one.clone(), &[runner])
            .unwrap()
            .request_id,
        one.request_id
    );
    store
        .queue_session_prompt(agent.id, two.clone(), &[runner])
        .unwrap();
    let steer = SteerSessionPrompt {
        request_id: RequestId::new(),
        command_id: agent.id,
        prompt_request_id: two.request_id,
    };
    assert!(store
        .steer_session_prompt(CommandId::new(), steer.clone(), &[runner])
        .is_err());
    assert!(store
        .steer_session_prompt(agent.id, steer.clone(), &[])
        .is_err());
    assert_eq!(
        store
            .steer_session_prompt(agent.id, steer.clone(), &[runner])
            .unwrap()
            .prompt_request_id,
        two.request_id
    );
    assert!(
        store
            .steer_session_prompt(agent.id, steer.clone(), &[runner])
            .is_ok(),
        "A lost Factory receipt can be retried"
    );
    assert_eq!(
        store.pending(runner).unwrap().len(),
        1,
        "Follow-ups use the running command"
    );
    drop(store);
    let store = Store::open_test(&path).unwrap();
    let poll = |after, seal| SessionPromptQueuePoll {
        ownership_epoch: agent.ownership_epoch,
        after,
        seal,
    };
    let steering = |after, settled| SessionPromptSteeringPoll {
        ownership_epoch: agent.ownership_epoch,
        after,
        settled,
    };
    let complete = || CommandResult {
        request_id: RequestId::new(),
        ownership_epoch: agent.ownership_epoch,
        result: CommandOutput::Agent {
            agent: AgentProgress {
                session_id: agent.session_id(),
                message_id: agent_message_id(agent.id),
                phase: AgentPhase::Succeeded,
                summary: format!("{PUBLICATION_PREPARED_PREFIX}\n{NO_GIT_CHANGES_MARKER}"),
            },
        },
    };
    assert!(matches!(
        store.complete(runner, agent.id, complete()),
        Err(factoryd::store::StoreError::WorkConflict)
    ));
    assert!(store
        .poll_session_prompt_queue(runner, agent.id, poll(1000, true))
        .is_err());
    let first = store
        .poll_session_prompt_queue(runner, agent.id, poll(0, false))
        .unwrap()
        .unwrap();
    assert_eq!(first.input.request_id, one.request_id);
    assert_eq!(
        store
            .poll_session_prompt_steering(runner, agent.id, steering(first.sequence, None))
            .unwrap(),
        None,
        "Only change the delivery of a prompt after it has reached OpenCode"
    );
    let second = store
        .poll_session_prompt_queue(runner, agent.id, poll(first.sequence, true))
        .unwrap()
        .unwrap();
    assert_eq!(
        second.input.request_id, two.request_id,
        "A seal cannot overtake pending delivery"
    );
    assert!(store
        .poll_session_prompt_steering(RunnerId::new(), agent.id, steering(second.sequence, None))
        .is_err());
    assert_eq!(
        store
            .poll_session_prompt_steering(runner, agent.id, steering(second.sequence, None))
            .unwrap(),
        Some(two.request_id)
    );
    assert_eq!(
        store
            .poll_session_prompt_steering(
                runner,
                agent.id,
                steering(second.sequence, Some(two.request_id))
            )
            .unwrap(),
        None
    );
    let third = followup("Arrived just before finalization");
    store
        .queue_session_prompt(agent.id, third.clone(), &[runner])
        .unwrap();
    let third_in_queue = store
        .poll_session_prompt_queue(runner, agent.id, poll(second.sequence, true))
        .unwrap()
        .unwrap();
    assert_eq!(third_in_queue.input.request_id, third.request_id);
    assert!(store
        .poll_session_prompt_queue(
            RunnerId::new(),
            agent.id,
            poll(third_in_queue.sequence, true)
        )
        .is_err());
    assert!(store
        .poll_session_prompt_queue(runner, agent.id, poll(third_in_queue.sequence, true))
        .unwrap()
        .is_none());
    assert!(store
        .queue_session_prompt(agent.id, followup("Too late"), &[runner])
        .is_err());
    assert!(store
        .steer_session_prompt(
            agent.id,
            SteerSessionPrompt {
                request_id: RequestId::new(),
                prompt_request_id: third.request_id,
                ..steer
            },
            &[runner]
        )
        .is_err());
    let proposal = |id: &str| ExternalQuestion {
        kind: QuestionKind::Permission,
        external_id: id.into(),
        payload: serde_json::json!({
            "id": id, "sessionID": agent.session_id(), "action": PROPOSE_FINISH, "resources": ["intent_without_changes"],
            "metadata": {"direct_intent":{"title":"Implement feature","prompt":"Use the agreed interface.","enqueue":false}}
        }),
    };
    let questions = QuestionSnapshot {
        family: false,
        ownership_epoch: agent.ownership_epoch,
        questions: vec![proposal("per_draft")],
    };
    let observe = || {
        store
            .sync_questions(runner, agent.id, questions.clone())
            .unwrap()
    };
    let proposed = observe();
    assert_eq!(proposed[0].state, QuestionState::AnswerQueued);
    observe();
    assert_eq!(
        store.list_directs(project.id).unwrap()[0].state,
        DirectState::Open
    );
    assert!(store.snapshot().unwrap().tickets.is_empty());
    assert!(store.set_direct_archived(direct.id, archive(true)).is_err());
    let finish = FinishDirect {
        request_id: RequestId::new(),
        action: DirectFinishAction::Discard,
        source: Some(agent.id),
    };
    assert!(!store.direct_finish_preview(direct.id).unwrap().ready);
    assert!(store.finish_direct(direct.id, finish.clone()).is_err());
    assert!(store.pending_direct_discard(runner).unwrap().is_none());
    {
        use factory_protocol::subagents::*;
        use sha2::{Digest, Sha256};
        let session_id = "ses_attachment_test".to_owned();
        let child = Subagent {
            session_id: session_id.clone(),
            parent_session_id: agent.session_id(),
            title: "Child".into(),
            complete: false,
            status: None,
            started_unix_ms: None,
            ended_unix_ms: None,
        };
        let uri = "file:///workspace/child.txt";
        let message = serde_json::json!({"id":"msg_file", "sessionID":session_id,"parts":[{"type":"file","uri":uri,"mime":"text/plain"}]});
        let scan = |messages, message_count, verify_only| SubagentScanPage {
            ownership_epoch: agent.ownership_epoch,
            child: child.clone(),
            messages,
            message_count,
            verify_only,
        };
        let missing = store
            .scan_subagent(runner, agent.id, scan(vec![message.clone()], None, false))
            .unwrap();
        assert_eq!(missing.len(), 1);
        store
            .scan_subagent(runner, agent.id, scan(vec![], Some(1), false))
            .unwrap();
        assert!(store
            .scan_subagent(runner, agent.id, scan(vec![], Some(1), true))
            .is_err());
        let bytes = b"durably captured subagent attachment";
        let sha256 = format!("{:x}", Sha256::digest(bytes));
        let chunk = ArchiveBlobChunk::new(
            ArchiveBlob {
                sha256,
                bytes: bytes.len() as u64,
                uri: uri.into(),
                name: "child.txt".into(),
                mime: "text/plain".into(),
                message_id: "msg_file".into(),
                source_revision: 1,
                captured_unix_ms: 1,
            },
            0,
            bytes,
        );
        for _ in 0..2 {
            assert!(
                store
                    .report_subagent_asset(
                        runner,
                        agent.id,
                        SubagentAssetChunk {
                            ownership_epoch: agent.ownership_epoch,
                            session_id: session_id.clone(),
                            chunk: chunk.clone()
                        }
                    )
                    .unwrap()
                    .complete
            );
        }
        store
            .scan_subagent(runner, agent.id, scan(vec![], Some(1), false))
            .unwrap();
        store
            .scan_subagent(runner, agent.id, scan(vec![message], None, true))
            .unwrap();
        store
            .scan_subagent(runner, agent.id, scan(vec![], Some(1), true))
            .unwrap();
        let window = store.subagent_window(agent.id, &session_id, None).unwrap();
        assert_eq!(window.history.entries.len(), 1);
        assert_eq!(window.files.len(), 1);
        assert_eq!(
            store
                .subagent_asset_chunk(agent.id, &window.files[0].file.sha256, 0)
                .unwrap()
                .bytes()
                .unwrap(),
            bytes
        );
    }
    store
        .report_archive(
            runner,
            agent.id,
            ReportArchive {
                ownership_epoch: agent.ownership_epoch,
                batch: ArchiveBatch {
                    session_id: agent.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![],
                },
            },
        )
        .unwrap();
    store.complete(runner, agent.id, complete()).unwrap();
    assert_eq!(
        store.list_directs(project.id).unwrap()[0].state,
        DirectState::Open
    );
    let preview = store.direct_finish_preview(direct.id).unwrap();
    assert!(preview.ready && !preview.can_adopt);
    assert_eq!(preview.proposal.unwrap().title, "Implement feature");
    assert!(store.finish_direct(direct.id, finish).is_err());
    assert_eq!(
        store.list_directs(project.id).unwrap()[0].state,
        DirectState::Open
    );
    let next = store
        .prompt_direct(
            direct.id,
            PromptDirect {
                request_id: RequestId::new(),
                prompt: "And now?".into(),
                selection: None,
                images: vec![],
                files: vec![],
            },
        )
        .unwrap();
    assert_eq!(next.root_command_id, Some(agent.id));
    assert_ne!(next.current_command_id, Some(agent.id));

    let active = store.pending(runner).unwrap().pop().unwrap();
    let follow = |text: &str| PromptDirect {
        request_id: RequestId::new(),
        prompt: text.into(),
        selection: None,
        images: vec![],
        files: vec![],
    };
    let a = follow("Queued while the next turn is pending");
    let b = follow("Queued after the native queue is sealed");
    assert_eq!(
        store
            .prompt_direct(direct.id, a.clone())
            .unwrap()
            .current_command_id,
        Some(active.id)
    );
    store.acknowledge(runner, active.id, ack()).unwrap();
    assert!(
        store
            .poll_session_prompt_queue(
                runner,
                active.id,
                SessionPromptQueuePoll {
                    ownership_epoch: active.ownership_epoch,
                    after: 0,
                    seal: true,
                }
            )
            .unwrap()
            .is_none(),
        "Deferred Direct prompts are not part of the current native turn"
    );
    store.prompt_direct(direct.id, b.clone()).unwrap();
    store.prompt_direct(direct.id, a.clone()).unwrap();
    drop(store);
    let store = Store::open_test(&path).unwrap();
    let finish_turn = |turn: &RunnerCommand| {
        store
            .report_archive(
                runner,
                turn.id,
                ReportArchive {
                    ownership_epoch: turn.ownership_epoch,
                    batch: ArchiveBatch {
                        session_id: turn.session_id(),
                        revision: 1,
                        captured_unix_ms: 1,
                        final_scan_complete: true,
                        messages: vec![],
                    },
                },
            )
            .unwrap();
        let mut result = complete();
        result.result = CommandOutput::Agent {
            agent: AgentProgress {
                session_id: turn.session_id(),
                message_id: agent_message_id(turn.id),
                phase: AgentPhase::Succeeded,
                summary: format!("{PUBLICATION_PREPARED_PREFIX}\n{NO_GIT_CHANGES_MARKER}"),
            },
        };
        store.complete(runner, turn.id, result).unwrap();
    };
    finish_turn(&active);
    for submitted in [a, b] {
        let pending = store.pending(runner).unwrap();
        assert_eq!(pending.len(), 1);
        let turn = &pending[0];
        assert_eq!(turn.id, prompt_command_id(submitted.request_id));
        assert_eq!(turn.session_root(), agent.id);
        assert_eq!(turn.agent_spec.as_ref().unwrap().prompt, submitted.prompt);
        store.acknowledge(runner, turn.id, ack()).unwrap();
        finish_turn(turn);
    }
    assert!(store.pending(runner).unwrap().is_empty());

    let another = store
        .create_direct(CreateDirect {
            request_id: RequestId::new(),
            project_id: project.id,
        })
        .unwrap();
    let submit = |prompt: &str, draft| SubmitTaskWithModel {
        depends_on: None,
        message_id: Some("answer".into()),
        reasoning: Default::default(),
        implementer: None,
        local_mcps: None,
        submission: SubmitTask {
            task: SaveTask {
                request_id: RequestId::new(),
                id: None,
                expected_revision: Revision(0),
                project_id: project.id,
                requested_session: None,
                prompt: prompt.into(),
                images: vec![],
            },
            draft,
            files: vec![],
            runner_selection: None,
            include_project_knowledge: Some(false),
            grill_me: None,
            edit_token: None,
        },
    };
    let state = |id| {
        store
            .list_directs(project.id)
            .unwrap()
            .into_iter()
            .find(|chat| chat.id == id)
            .unwrap()
            .state
    };
    assert!(store
        .submit_direct_conversion(direct.id, None, false, submit(" ", false))
        .is_err());
    assert_eq!(state(direct.id), DirectState::Open);
    assert!(store.snapshot().unwrap().tickets.is_empty());
    for (id, draft, status) in [
        (direct.id, false, TicketState::Backlog),
        (another.id, true, TicketState::Draft),
    ] {
        let body = submit("Implement feature", draft);
        let ticket = store
            .submit_direct_conversion(id, None, false, body.clone())
            .unwrap();
        assert_eq!(ticket.status, status);
        assert_eq!(ticket.draft, draft);
        assert_eq!(
            state(id),
            DirectState::Open,
            "Saving an Intent does not consent to archiving the Chat"
        );
        assert_eq!(store.direct_result_intent(id).unwrap(), Some(ticket.id));
        let replay = store
            .submit_direct_conversion(id, None, false, body)
            .unwrap();
        assert_eq!((replay.id, replay.status), (ticket.id, status));
        assert!(store
            .submit_direct_conversion(id, None, false, submit("Duplicate", draft))
            .is_err());
        let linked = || {
            store
                .list_directs(project.id)
                .unwrap()
                .into_iter()
                .find(|chat| chat.id == id)
                .unwrap()
                .follow_ups["answer"]
                .ticket_id
        };
        assert_eq!(linked(), ticket.id);
        assert_eq!(state(id), DirectState::Open);
        assert_eq!(
            store.set_direct_archived(id, archive(true)).unwrap().state,
            DirectState::Archived
        );
        assert_eq!(linked(), ticket.id);
        assert!(store
            .submit_direct_conversion(id, None, false, submit("Duplicate", draft))
            .is_err());
    }
    assert_eq!(store.snapshot().unwrap().tickets.len(), 2);
    assert!(store
        .intent_archive(project.id, IntentArchiveQuery::default())
        .unwrap()
        .rows
        .is_empty());
    assert!(store.pending_direct_discard(runner).unwrap().is_none());

    let another = store
        .create_direct(CreateDirect {
            request_id: RequestId::new(),
            project_id: project.id,
        })
        .unwrap();
    let prepare = store
        .prompt_direct(
            another.id,
            PromptDirect {
                selection: Some(DirectSelection {
                    reasoning: Default::default(),
                    runner_id: runner,
                    model: None,
                    optional_mcps: None,
                }),
                ..follow("Start preparing a new workspace")
            },
        )
        .unwrap()
        .current_command_id;
    assert!(prepare.is_some());
    for prompt in [
        "First follow-up during preparation",
        "Second follow-up during preparation",
    ] {
        let accepted = store.prompt_direct(another.id, follow(prompt)).unwrap();
        assert_eq!(accepted.current_command_id, prepare);
        assert!(accepted.root_command_id.is_none());
    }
}

#[path = "directs/archive.rs"]
mod archive;
