use super::*;

#[test]
pub(super) fn supervisor_context_and_extracted_memory_use_the_target_branch_not_its_own_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let target = command(&store);
    finish_agent(&store, &target, "done".into());
    let target_stream = store
        .snapshot()
        .unwrap()
        .streams
        .into_iter()
        .find(|s| s.id == target.stream_id)
        .unwrap();
    for (branch, title) in [
        (target_stream.branch.as_str(), "ONLY_TARGET_RULE"),
        ("other/branch", "FOREIGN_BRANCH_RULE"),
    ] {
        store
            .create_knowledge(CreateKnowledge {
                request_id: RequestId::new(),
                project_id: target_stream.project_id,
                ticket_id: None,
                branch: Some(branch.into()),
                supersedes: None,
                title: title.into(),
                content: "Branch-local reference".into(),
                source: "operator".into(),
                source_command: None,
                priority: 5,
            })
            .unwrap();
    }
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
    let prompt = &worker.agent_spec.as_ref().unwrap().prompt;
    assert!(prompt.contains("ONLY_TARGET_RULE"));
    assert!(!prompt.contains("FOREIGN_BRANCH_RULE"));
    finish_agent(
        &store,
        &worker,
        json!({"action":"close","reason":"goal met","memory":"Scoped observation"}).to_string(),
    );
    store.supervisor_tick(p.next_unix_ms).unwrap();
    let observation = store
        .knowledge(p.project_id)
        .unwrap()
        .into_iter()
        .find(|n| n.source_command == Some(target.id))
        .unwrap();
    assert_eq!(observation.branch, Some(target_stream.branch.clone()));
    assert!(store
        .knowledge_context(p.project_id, None, 8192)
        .unwrap()
        .notes
        .is_empty());
    assert!(!store
        .knowledge_context_for_branch(p.project_id, None, Some("other/branch"), 8192)
        .unwrap()
        .text
        .contains("Scoped observation"));
}

#[test]
pub(super) fn imported_retired_supervisor_observations_keep_their_provenance() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open_test(&path).unwrap();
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
        json!({"action":"close","reason":"goal met","memory":"A branch-local observation"})
            .to_string(),
    );
    store.supervisor_tick(p.next_unix_ms).unwrap();
    let note = store.knowledge(p.project_id).unwrap().pop().unwrap();
    assert!(note.branch.is_some());
    assert!(store
        .knowledge_context(p.project_id, None, 8192)
        .unwrap()
        .notes
        .is_empty());
    drop(store);
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute(
        "UPDATE knowledge SET branch=NULL,retired=1,revision=2 WHERE id=$1",
        [note.id.to_string()],
    )
    .unwrap();
    drop(db);
    let store = Store::open_test(&path).unwrap();
    let retired = store.knowledge(p.project_id).unwrap().pop().unwrap();
    assert!(retired.retired);
    assert_eq!(retired.revision, Revision(2));
    assert_eq!(retired.id, note.id);
    assert_eq!(retired.content, note.content);
    assert_eq!(
        store.supervisor_evaluations(p.project_id).unwrap()[0].knowledge_id,
        Some(note.id)
    );
    assert!(store
        .knowledge_context(p.project_id, None, 8192)
        .unwrap()
        .notes
        .is_empty());
    // Opening an already upgraded PostgreSQL store must not synthesize another
    // SQLite scope-migration event; imported history remains unchanged.
    assert!(!store
        .events(0, 200)
        .unwrap()
        .events
        .iter()
        .any(|e| e.kind == "knowledge.retired_for_scope_migration"
            && e.aggregate_id == note.id.to_string()));
}

#[tokio::test]
pub(super) async fn legacy_runner_cannot_poll_or_ack_new_lifecycle_payloads() {
    for capability in [SESSION_LIFECYCLE_CAPABILITY, CONTEXT_PLANNING_CAPABILITY] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_test(&dir.path().join("db")).unwrap();
        let first = command(&store);
        finish_agent(&store, &first, "done".into());
        let follow = if capability == CONTEXT_PLANNING_CAPABILITY {
            let snapshot = store.snapshot().unwrap();
            let project = &snapshot.projects[0];
            let mut profile = project.profile.clone();
            profile.context_planning = Some(ContextPlanning {
                tokenizer: ContextTokenizer::O200kBase,
                knowledge_tokens: 128,
            });
            store
                .update_profile(
                    project.id,
                    UpdateProfile {
                        request_id: RequestId::new(),
                        expected_revision: project.revision,
                        profile,
                    },
                )
                .unwrap();
            store
                .enqueue(
                    first.stream_id,
                    EnqueueCommand {
                        request_id: RequestId::new(),
                        expected_revision: snapshot.streams[0].revision,
                        kind: CommandKind::RunAgent,
                        prompt: Some("New task with explicit tokenizer".into()),
                    },
                )
                .unwrap()
        } else {
            store
                .continue_agent(
                    first.stream_id,
                    ContinueAgent {
                        request_id: RequestId::new(),
                        expected_revision: store.snapshot().unwrap().streams[0].revision,
                        previous_command_id: first.id,
                        prompt: "follow-up".into(),
                    },
                )
                .unwrap()
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let token = "test-only-lifecycle-capabilities-0123456789";
        let server = tokio::spawn(async move {
            axum::serve(listener, factoryd::router(token, store))
                .await
                .unwrap()
        });
        let http = reqwest::Client::new();
        let mut input = RegisterRunner {
            id: first.runner_id,
            instance_id: InstanceId::new(),
            name: "compatibility".into(),
            location: RunnerLocation::Local,
            version: "0.1.1".into(),
            opencode: OpenCodeStatus::NotConfigured,
            capabilities: vec![],
        };
        let register = || {
            http.post(format!("{base}/v1/runners/register"))
                .bearer_auth(token)
                .header(
                    VERSION_HEADER,
                    factory_protocol::PROTOCOL_VERSION.to_string(),
                )
        };
        let registration: Registration = register()
            .json(&input)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        let poll = || {
            http.get(format!("{base}/v1/runners/{}/commands", first.runner_id))
                .bearer_auth(token)
                .header(
                    VERSION_HEADER,
                    factory_protocol::PROTOCOL_VERSION.to_string(),
                )
                .header(RUNNER_HEADER, registration.registration_id.to_string())
        };
        let pending: Vec<RunnerCommand> = poll()
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(pending.is_empty());
        let response = http
            .post(format!(
                "{base}/v1/runners/{}/commands/{}/ack",
                first.runner_id, follow.id
            ))
            .bearer_auth(token)
            .header(
                VERSION_HEADER,
                factory_protocol::PROTOCOL_VERSION.to_string(),
            )
            .header(RUNNER_HEADER, registration.registration_id.to_string())
            .json(&AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            })
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::CONFLICT);
        input.capabilities.push(capability.into());
        register()
            .json(&input)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let pending: Vec<RunnerCommand> = poll()
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(pending, vec![follow]);
        server.abort();
    }
}
