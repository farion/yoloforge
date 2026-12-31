use super::*;
use axum::{
    routing::{get, post, put},
    Json, Router,
};
use serde_json::json;
use std::sync::{Arc, Mutex};

#[tokio::test(flavor = "multi_thread")]
async fn chat_reports_native_completion_without_git_bundle_or_full_history_capture() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(&dir.path().join("journal"), "http://127.0.0.1:1", runner).unwrap();
    let mut record = journal.receive(serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"Write a brief","profile":ExecutionProfile::default()}
    })).unwrap()).unwrap();
    record.agent = Some(serde_json::from_value(json!({
        "workspace":{"path":dir.path(),"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,"base_commit":""},
        "endpoint":"http://127.0.0.1:1","session_attempted":true,"prompt_attempted":true
    })).unwrap());
    let summary = "Brief.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)";
    let progress = AgentProgress {
        session_id: record.command.session_id(),
        message_id: agent_message_id(record.command.id),
        phase: AgentPhase::Succeeded,
        summary: summary.into(),
    };
    let id = record.command.id;
    let mut receipt = record.command.clone();
    receipt.state = CommandState::Succeeded;
    receipt.result = Some(CommandOutput::Agent {
        agent: progress.clone(),
    });
    let received = Arc::new(Mutex::new(Vec::new()));
    let seen = received.clone();
    let archives = Arc::new(Mutex::new(Vec::<ReportArchive>::new()));
    let archived = archives.clone();
    let order = Arc::new(Mutex::new(Vec::new()));
    let result_order = order.clone();
    let archive_order = order.clone();
    let answer = json!({"id":"reply","type":"assistant","finish":"stop",
        "time":{"created":1,"completed":2},
        "content":[{"type":"text","text":summary}]});
    let native_answer = answer.clone();
    let unexpected = Arc::new(Mutex::new(Vec::new()));
    let extra = unexpected.clone();
    let directory = record.agent.as_ref().unwrap().workspace.path.clone();
    let router = Router::new()
        .route("/v1/runners/{runner}/commands/{id}/control", get(|| async { Json(json!(null)) }))
        .route("/api/session/{sid}", get(move |axum::extract::Path(sid): axum::extract::Path<String>| {
            let directory = directory.clone();
            async move { Json(json!({"data":{"id":sid,"metadata":{"factory_command":id},
                "location":{"directory":directory}}})) }
        }))
        .route("/api/session/{sid}/message", get(move |axum::extract::Query(query): axum::extract::Query<std::collections::BTreeMap<String,String>>| {
            assert_eq!(query.get("order").map(String::as_str), Some("desc"),
                "Completion reads only the native tail, never the full history");
            let answer = native_answer.clone();
            assert_eq!(query.get("factory_archive").map(String::as_str), Some("1"));
            async move { Json(json!({"data":[answer],"positions":{"reply":49},"cursor":{"next":"older-history"}})) }
        }))
        .route("/v1/runners/{runner}/commands/{id}/archive", put(move |Json(body): Json<ReportArchive>| {
            let mut archives = archived.lock().unwrap();
            archives.push(body.clone());
            archive_order.lock().unwrap().push("archive");
            let first = archives.len() == 1;
            async move {
                use axum::response::IntoResponse;
                if first { return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response(); }
                Json(ArchiveStatus { session_id:body.batch.session_id, revision:body.batch.revision,
                    captured_unix_ms:body.batch.captured_unix_ms,
                    final_scan_complete:body.batch.final_scan_complete }).into_response()
            }
        }))
        .route("/v1/runners/{runner}/commands/{id}/termination", get(|| async { Json(json!(null)) }))
        .route("/v1/runners/{runner}/commands/{id}/compaction", get(|| async { Json(json!(null)) }))
        .route("/v1/runners/{runner}/commands/{id}/result", post(move |Json(body): Json<CommandResult>| {
            let receipt = receipt.clone();
            seen.lock().unwrap().push(body);
            result_order.lock().unwrap().push("result");
            async move { Json(receipt) }
        }))
        .fallback(move |uri: axum::http::Uri| {
            extra.lock().unwrap().push(uri.to_string());
            async { axum::http::StatusCode::INTERNAL_SERVER_ERROR }
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = FactoryClient::new(&endpoint, "test-chat-token-0123456789abcdef01").unwrap();
    let service = dir.path().join("service.json");
    std::fs::write(
        &service,
        json!({"url":endpoint,"password":"test"}).to_string(),
    )
    .unwrap();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--opencode-registration",
        service.to_str().unwrap(),
    ])
    .unwrap();
    record.agent.as_mut().unwrap().endpoint = endpoint;
    record.archive.pending = Some(ArchiveBatch {
        session_id: record.command.session_id(),
        revision: 1,
        captured_unix_ms: 1,
        final_scan_complete: false,
        messages: vec![json!({"id":"reply","type":"assistant",
            "content":[{"type":"text","text":"Br"}]})],
    });
    journal.save(&record).unwrap();
    assert!(finish_chat(
        &client,
        &journal,
        RegistrationId::new(),
        record,
        &args,
        progress.clone()
    )
    .await
    .is_err());
    assert!(
        received.lock().unwrap().is_empty(),
        "A failed tail delivery must not close the turn"
    );
    let record = journal.record(id).unwrap().unwrap();
    assert!(
        record.result.is_none(),
        "Retry must still deliver the native tail"
    );
    finish_chat(
        &client,
        &journal,
        RegistrationId::new(),
        record,
        &args,
        progress,
    )
    .await
    .unwrap();
    let stored = journal.record(id).unwrap().unwrap();
    assert!(stored.reported);
    assert!(
        !stored.archive.finished,
        "History mirroring is not a completion prerequisite"
    );
    assert!(
        !journal.has_conversation_archive(id),
        "No frozen full-history export at Chat completion"
    );
    assert!(stored.checkpoint.is_none());
    assert!(stored.publication_notice.is_none());
    let received = received.lock().unwrap();
    assert_eq!(received.len(), 1);
    assert!(matches!(&received[0].result, CommandOutput::Agent { agent }
        if agent.summary == summary && agent.phase == AgentPhase::Succeeded));
    let archives = archives.lock().unwrap();
    assert_eq!(archives.len(), 3);
    assert_eq!(
        archives[0].batch, archives[1].batch,
        "Replay the durable partial batch"
    );
    let mut delivered = archives[2].batch.messages.clone();
    assert_eq!(
        factory_core::conversation_order::unwrap(&mut delivered[0]),
        Ok(Some(49)),
        "Preserve native order when delivering the completed answer"
    );
    assert_eq!(
        delivered,
        vec![answer],
        "Deliver the complete reply with its Intent link"
    );
    assert!(
        !archives[2].batch.final_scan_complete,
        "Full history remains background work"
    );
    assert_eq!(
        *order.lock().unwrap(),
        vec!["archive", "archive", "archive", "result"]
    );
    assert!(
        unexpected.lock().unwrap().is_empty(),
        "No full history, snapshot, excerpt or bundle endpoint"
    );
    server.abort();
}
