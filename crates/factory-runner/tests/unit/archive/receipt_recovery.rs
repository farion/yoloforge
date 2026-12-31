#[tokio::test(flavor = "multi_thread")]
async fn native_child_deletion_requires_the_final_verified_receipt_and_is_retryable() {
    use axum::routing::get;
    use clap::Parser;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let runner = RunnerId::new();
    let id = CommandId::new();
    let child_exists = Arc::new(AtomicBool::new(true));
    let verify_allowed = Arc::new(AtomicBool::new(false));
    let listed = child_exists.clone();
    let lookup = child_exists.clone();
    let delete = child_exists.clone();
    let verify = verify_allowed.clone();
    let root = agent_session_id(id);
    let router=Router::new()
        .route("/api/session",get(move |axum::extract::Query(q):axum::extract::Query<std::collections::BTreeMap<String,String>>| {
            let listed=listed.clone(); let root=root.clone();
            async move { Json(json!({"data":if q.get("parentID")==Some(&root) && listed.load(SeqCst) {
                json!([{"id":"ses_child","parentID":root}]) } else {json!([])},"cursor":{"next":null}})) }
        }))
        .route("/api/session/active",get(||async {Json(json!({"data":{}}))}))
        .route("/api/session/{sid}",get(move |axum::extract::Path(sid):axum::extract::Path<String>| {
            let lookup=lookup.clone();
            async move {
                if sid=="ses_child" && !lookup.load(SeqCst) { return StatusCode::NOT_FOUND.into_response(); }
                Json(json!({"data":{"id":sid,"metadata":{"factory_command":id},"location":{"directory":"/work"}}})).into_response()
            }
        }).delete(move || {let delete=delete.clone();async move { delete.store(false,SeqCst); Json(json!({"data":true})) }}))
        .route("/api/session/{sid}/inbox",get(||async {Json(json!({"data":[]}))}))
        .route("/api/session/{sid}/form",get(||async {Json(json!({"data":[]}))}))
        .route("/api/session/{sid}/permission",get(||async {Json(json!({"data":[]}))}))
        .route("/api/session/{sid}/message",get(||async {Json(json!({"data":[{"id":"msg_1"}],"positions":{"msg_1":0},"cursor":{"next":null}}))}))
        .route("/v1/runners/{runner}/commands/{id}/subagent-scan",put(move |Json(page):Json<factory_protocol::subagents::SubagentScanPage>| {
            let verify=verify.clone();
            async move {
                if page.verify_only && page.message_count.is_some() && !verify.load(SeqCst) {
                    return StatusCode::CONFLICT.into_response();
                }
                Json(Vec::<factory_protocol::subagents::SubagentFileRef>::new()).into_response()
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let native =
        OpenCodeClient::from_credentials(endpoint.clone(), "mock-password".into()).unwrap();
    let factory = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::open(&dir.path().join("journal"), &endpoint, runner).unwrap();
    let mut record = journal
        .receive(
            serde_json::from_value(json!({
                "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
                "kind":"run_agent","state":"succeeded","created_unix_ms":1
            }))
            .unwrap(),
        )
        .unwrap();
    record.agent = Some(
        serde_json::from_value(
            json!({"workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},
        "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true}),
        )
        .unwrap(),
    );
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
    ])
    .unwrap();
    let registration = RegistrationId::new();
    assert!(
        delete_final_children(&factory, &native, &journal, &record, &args, registration)
            .await
            .is_err()
    );
    record.reported = true;
    record.archive.finished = true;
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: record.command.session_id(),
            message_id: agent_message_id(id),
            phase: AgentPhase::Succeeded,
            summary: "Done".into(),
        },
    });
    assert!(
        delete_final_children(&factory, &native, &journal, &record, &args, registration)
            .await
            .is_err()
    );
    assert!(child_exists.load(SeqCst));
    verify_allowed.store(true, SeqCst);
    delete_final_children(&factory, &native, &journal, &record, &args, registration)
        .await
        .unwrap();
    assert!(!child_exists.load(SeqCst));
    delete_final_children(&factory, &native, &journal, &record, &args, registration)
        .await
        .unwrap();
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn unsent_terminal_turn_gets_an_empty_final_archive_and_retries_after_restart() {
    use clap::Parser;
    use serde_json::json;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = Router::new()
        .route("/v1/runners/{runner}/commands/{id}/archive", put(receive))
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal");
    let runner = RunnerId::new();
    let id = CommandId::new();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
    ])
    .unwrap();
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let command = serde_json::from_value(json!({
        "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
        "kind":"run_agent","state":"accepted","created_unix_ms":1
    }))
    .unwrap();
    let mut record = journal.receive(command).unwrap();
    record.agent = Some(
        serde_json::from_value(json!({
            "workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},
            "endpoint":"http://never-contacted","session_attempted":true,"prompt_attempted":false
        }))
        .unwrap(),
    );
    let registration = RegistrationId::new();
    assert!(step(&client, &journal, &mut record, &args, registration)
        .await
        .unwrap());
    assert!(
        !record.archive.finished,
        "An execution that may still send its prompt is not terminal"
    );
    assert!(seen.lock().unwrap().is_empty());
    record.reported = true;
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: record.command.session_id(),
            message_id: agent_message_id(id),
            phase: AgentPhase::Failed,
            summary: factory_protocol::releases::CONTINUATION_NOT_SENT.into(),
        },
    });
    let result = record.result.clone();
    journal.save(&record).unwrap();
    assert!(
        journal.archive_backfill(0).unwrap().is_some(),
        "Older unsent failures must be repairable"
    );
    backfill(&client, &journal, &args, registration)
        .await
        .unwrap();
    drop(journal);
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut saved = journal.record(id).unwrap().unwrap();
    assert!(
        !saved.archive.finished,
        "Do not grant completion without the Factory receipt"
    );
    assert!(saved.archive.pending.is_some());
    saved.archive.retry_after_ms = 0;
    journal.save(&saved).unwrap();
    backfill(&client, &journal, &args, registration)
        .await
        .unwrap();
    let saved = journal.record(id).unwrap().unwrap();
    assert!(saved.archive.finished && saved.archive.supplement_scan_complete);
    assert_eq!(saved.result, result);
    assert!(!saved.agent.as_ref().unwrap().prompt_attempted);
    assert!(journal.archive_backfill(u64::MAX).unwrap().is_none());
    let requests = seen.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[0].batch, requests[1].batch,
        "Replay the exact durable outbox after restart"
    );
    assert!(requests[1].batch.final_scan_complete);
    assert!(
        requests[1].batch.messages.is_empty(),
        "Do not copy an older turn's transcript"
    );
    drop(requests);
    let mut purged = saved;
    purged.inputs_purged = true;
    purged.archive.finished = false;
    purged.archive.supplement_scan_complete = false;
    journal.save(&purged).unwrap();
    assert!(
        journal.archive_backfill(u64::MAX).unwrap().is_none(),
        "Purged records must not starve repairable turns"
    );
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn rejected_backfill_page_retries_from_durable_cursor_without_stopping_runner() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal");
    let runner = RunnerId::new();
    let id = CommandId::new();
    let journal = Journal::open(&path, "http://127.0.0.1:7432", runner).unwrap();
    let command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":id,"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    }))
    .unwrap();
    let mut record = journal.receive(command).unwrap();
    record.archive.pending = Some(ArchiveBatch {
        session_id: record.command.session_id(),
        revision: 1,
        captured_unix_ms: 1,
        final_scan_complete: false,
        // A malformed native envelope still retries; arbitrary MCP input
        // fields are valid and must never trigger this recovery path.
        messages: vec![serde_json::json!({"id":"msg_bad","content":"not an array"})],
    });
    let error = journal.save(&record).unwrap_err();
    let retry = deferred_backfill(&journal, id, 100, &error).unwrap();
    assert!(retry.archive.pending.is_none());
    assert!(!retry.archive.finished);
    assert_eq!(retry.archive.backfill_failures, 1);
    assert_eq!(retry.archive.retry_after_ms, 120_100);
    journal.save(&retry).unwrap();
    drop(journal);
    let journal = Journal::open(&path, "http://127.0.0.1:7432", runner).unwrap();
    let saved = journal.record(id).unwrap().unwrap();
    assert!(saved.archive.pending.is_none());
    assert_eq!(saved.archive.backfill_error, retry.archive.backfill_error);
    assert_eq!(saved.archive.retry_after_ms, 120_100);
}

#[tokio::test(flavor = "multi_thread")]
async fn historical_backfill_replays_outbox_after_restart_and_never_reexecutes_work() {
    use clap::Parser;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new()
        .route("/v1/runners/{runner}/commands/{id}/archive", put(receive).get(|| async {Json(serde_json::json!({"status":null,"entries":[],"next_after":0,"termination":null}))}))
        .with_state(seen.clone());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal");
    let runner = RunnerId::new();
    let id = CommandId::new();
    let command:RunnerCommand=serde_json::from_value(serde_json::json!({"id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1})).unwrap();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
    ])
    .unwrap();
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut record = journal.receive(command).unwrap();
    record.reported = true;
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: record.command.session_id(),
            message_id: agent_message_id(id),
            phase: AgentPhase::Succeeded,
            summary: "original result".into(),
        },
    });
    record.agent=Some(serde_json::from_value(serde_json::json!({"workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},"endpoint":"http://never-contacted","session_attempted":true,"prompt_attempted":true})).unwrap());
    record.archive.pending = Some(ArchiveBatch {
        session_id: record.command.session_id(),
        revision: 1,
        captured_unix_ms: 42,
        final_scan_complete: true,
        messages: vec![serde_json::json!({"id":"msg_old","text":"historical content"})],
    });
    journal.save(&record).unwrap();
    let result = record.result.clone();
    backfill(&client, &journal, &args, RegistrationId::new())
        .await
        .unwrap();
    assert!(journal.archive_backfill(0).unwrap().is_none());
    drop(journal);
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut saved = journal.record(id).unwrap().unwrap();
    assert_eq!(saved.archive.backfill_failures, 1);
    assert!(saved.archive.pending.is_some());
    saved.archive.retry_after_ms = 0;
    journal.save(&saved).unwrap();
    backfill(&client, &journal, &args, RegistrationId::new())
        .await
        .unwrap();
    let saved = journal.record(id).unwrap().unwrap();
    assert!(saved.archive.finished);
    assert_eq!(saved.result, result);
    assert!(saved.reported);
    backfill(&client, &journal, &args, RegistrationId::new())
        .await
        .unwrap();
    assert!(
        journal
            .record(id)
            .unwrap()
            .unwrap()
            .archive
            .supplement_scan_complete
    );
    assert!(journal.archive_backfill(u64::MAX).unwrap().is_none());
    let requests = seen.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].batch, requests[1].batch);
    task.abort();
}
#[tokio::test(flavor = "multi_thread")]
async fn restart_replays_identical_archive_outbox_before_advancing() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new()
        .route("/v1/runners/{runner}/commands/{id}/archive", put(receive))
        .with_state(seen.clone());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal");
    let runner = RunnerId::new();
    let command = RunnerCommand {
        intent_key: None,
        id: CommandId::new(),
        stream_id: StreamId::new(),
        runner_id: runner,
        ownership_epoch: 1,
        kind: CommandKind::RunAgent,
        state: CommandState::Accepted,
        result: None,
        created_unix_ms: 1,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
    };
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.archive.pending = Some(ArchiveBatch {
        session_id: agent_session_id(command.id),
        revision: 1,
        captured_unix_ms: 42,
        final_scan_complete: true,
        messages: vec![serde_json::json!({"id":"msg_test","text":"untruncated"})],
    });
    journal.save(&record).unwrap();
    assert!(
        upload(&client, &journal, &mut record, RegistrationId::new())
            .await
            .is_err()
    );
    drop(journal);
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    assert!(record.archive.pending.is_some());
    assert_eq!(record.archive.revision, 0);
    upload(&client, &journal, &mut record, RegistrationId::new())
        .await
        .unwrap();
    drop(journal);
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let record = journal.receive(command).unwrap();
    assert!(record.archive.finished);
    assert!(record.archive.pending.is_none());
    assert_eq!(record.archive.revision, 1);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].batch, seen[1].batch);
    task.abort();
}
#[test]
fn stateless_live_archive_requires_a_matching_confirmed_revision_and_full_page() {
    let receipts = super::LiveReceipts::default();
    let id = CommandId::new();
    let mut page = vec![serde_json::json!({"id":"msg_1","parts":[{"status":"running"}]})];
    let digest = receipts.pending(id, 1, 7, &page).unwrap().unwrap();
    assert!(receipts.pending(id, 1, 7, &page).unwrap().is_some());
    receipts.0.insert(id, (1, 8, digest));
    assert!(receipts.clone().pending(id, 1, 8, &page).unwrap().is_none());
    assert!(receipts.pending(id, 2, 8, &page).unwrap().is_some());
    assert!(receipts.pending(id, 1, 9, &page).unwrap().is_some());
    assert!(receipts
        .pending(CommandId::new(), 1, 8, &page)
        .unwrap()
        .is_some());
    page[0]["parts"][0]["status"] = serde_json::json!("done");
    assert!(receipts.pending(id, 1, 8, &page).unwrap().is_some());
}
