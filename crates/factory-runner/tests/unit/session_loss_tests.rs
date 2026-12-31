use super::*;
use axum::{
    routing::{get, post, put},
    Json, Router,
};
use serde_json::json;
use std::sync::{Arc, Mutex};

#[tokio::test(flavor = "multi_thread")]
async fn worker_session_lost_reports_durably_without_native_reads_or_a_fake_archive() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let path = dir.path().join("journal");
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    let mut record = journal.receive(serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "workspace_spec":{"project_id":ProjectId::new(),"branch":"retained","base_branch":"main"},
        "agent_spec":{"role":"implementer","prompt":"Review rework","profile":ExecutionProfile::default()}
    })).unwrap()).unwrap();
    record.agent = Some(
        serde_json::from_value(json!({
            "workspace":{"path":dir.path(),"branch":"retained","base_commit":"a".repeat(40)},
            "endpoint":"http://never-contacted","session_attempted":true,"prompt_attempted":true
        }))
        .unwrap(),
    );
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: record.command.session_id(),
            message_id: agent_message_id(record.command.id),
            phase: AgentPhase::Failed,
            summary: WORKER_SESSION_LOST.into(),
        },
    });
    let retained = dir.path().join("retained-user-edit.txt");
    std::fs::write(&retained, "User changes and completed implementation").unwrap();
    let pending = ArchiveBatch {
        session_id: record.command.session_id(),
        revision: 1,
        captured_unix_ms: 1,
        final_scan_complete: false,
        messages: vec![
            json!({"id":"prior-report","type":"assistant","text":"Implementation saved; tests need repair."}),
        ],
    };
    record.archive.pending = Some(pending.clone());
    let id = record.command.id;
    let mut receipt = record.command.clone();
    receipt.state = CommandState::Failed;
    receipt.result = record.result.clone();
    let received = Arc::new(Mutex::new(Vec::new()));
    let seen = received.clone();
    let unexpected = Arc::new(Mutex::new(Vec::new()));
    let extra = unexpected.clone();
    let archives = Arc::new(Mutex::new(Vec::new()));
    let archived = archives.clone();
    let router = Router::new()
        .route(
            "/v1/runners/{runner}/commands/{id}/control",
            get(|| async { Json(json!(null)) }),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/termination",
            get(|| async { Json(json!(null)) }),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/archive",
            put(move |Json(body): Json<ReportArchive>| {
                archived.lock().unwrap().push(body.clone());
                async move {
                    Json(ArchiveStatus {
                        session_id: body.batch.session_id,
                        revision: body.batch.revision,
                        captured_unix_ms: body.batch.captured_unix_ms,
                        final_scan_complete: body.batch.final_scan_complete,
                    })
                }
            }),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/result",
            post(move |Json(body): Json<CommandResult>| {
                use axum::response::IntoResponse;
                let receipt = receipt.clone();
                let mut requests = seen.lock().unwrap();
                requests.push(body);
                let first = requests.len() == 1;
                async move {
                    if first {
                        return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
                    }
                    Json(receipt).into_response()
                }
            }),
        )
        .fallback(move |uri: axum::http::Uri| {
            extra.lock().unwrap().push(uri.to_string());
            async { axum::http::StatusCode::INTERNAL_SERVER_ERROR }
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = FactoryClient::new(&endpoint, "test-loss-token-0123456789abcdef01").unwrap();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
    ])
    .unwrap();
    let registration = RegistrationId::new();
    journal.save(&record).unwrap();
    assert!(report(&client, &journal, registration, record, &args)
        .await
        .is_err());
    assert!(!journal.record(id).unwrap().unwrap().reported);
    drop(journal);
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    report(
        &client,
        &journal,
        registration,
        journal.record(id).unwrap().unwrap(),
        &args,
    )
    .await
    .unwrap();
    let saved = journal.record(id).unwrap().unwrap();
    assert!(saved.reported && worker_session_lost(&saved.result));
    assert!(!saved.archive.finished);
    assert_eq!(saved.archive.pending, Some(pending.clone()));
    {
        let requests = received.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].request_id, requests[1].request_id);
        assert_eq!(requests[0].result, requests[1].result);
    }
    assert!(
        archives.lock().unwrap().is_empty(),
        "Failure delivery must not wait for history"
    );
    assert_eq!(
        std::fs::read_to_string(retained).unwrap(),
        "User changes and completed implementation"
    );
    assert!(
        journal.archive_backfill(u64::MAX).unwrap().is_some(),
        "Retained outbox still delivers in background"
    );
    archive::backfill(&client, &journal, &args, registration)
        .await
        .unwrap();
    let saved = journal.record(id).unwrap().unwrap();
    assert!(
        !saved.archive.finished,
        "Source loss must not become an archive-complete receipt"
    );
    assert_eq!(archives.lock().unwrap()[0].batch, pending);
    assert!(
        journal.archive_backfill(u64::MAX).unwrap().is_none(),
        "No further native scan retries"
    );
    assert!(
        unexpected.lock().unwrap().is_empty(),
        "No native reads, prompts, snapshots or compaction"
    );
    server.abort();
}
