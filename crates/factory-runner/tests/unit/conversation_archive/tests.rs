use super::*;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, put},
    Json, Router,
};
use clap::Parser;
use factory_protocol::ReportArchive;
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

#[derive(Clone, Default)]
struct Fake {
    native_changed: Arc<AtomicBool>,
    transfer_available: Arc<AtomicBool>,
    received: Arc<Mutex<Vec<ReportArchive>>>,
}

async fn archive_upload(State(fake): State<Fake>, Json(body): Json<ReportArchive>) -> Response {
    fake.received.lock().unwrap().push(body.clone());
    if !fake.transfer_available.load(Ordering::SeqCst) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Json(ArchiveStatus {
        session_id: body.batch.session_id,
        revision: body.batch.revision,
        captured_unix_ms: body.batch.captured_unix_ms,
        final_scan_complete: body.batch.final_scan_complete,
    })
    .into_response()
}

fn record(journal: &Journal, runner: RunnerId, endpoint: &str) -> Record {
    let mut record = journal.receive(serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"role":"direct","prompt":"hello","profile":ExecutionProfile::default()}
    })).unwrap()).unwrap();
    record.agent = Some(
        serde_json::from_value(json!({
            "workspace":{"path":"/work","branch":"chat","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true
        }))
        .unwrap(),
    );
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: record.command.session_id(),
            message_id: agent_message_id(record.command.id),
            phase: AgentPhase::Succeeded,
            summary: "Done".into(),
        },
    });
    record
}

#[tokio::test(flavor = "multi_thread")]
async fn local_capture_releases_conversation_while_transfer_fails_and_restarts_without_native_reads(
) {
    let fake = Fake::default();
    let messages = (0..20)
        .map(|i| {
            json!({"id":format!("msg_{i}"),"type":"user",
        "text":format!("Original {i}")})
        })
        .collect::<Vec<_>>();
    let originals = messages
        .iter()
        .enumerate()
        .map(|(i, message)| {
            let mut message = message.clone();
            factory_core::conversation_order::wrap(&mut message, i as u64);
            message
        })
        .collect::<Vec<_>>();
    let root_id = Arc::new(Mutex::new(CommandId::new()));
    let native_id = root_id.clone();
    let router = Router::new()
        .route("/api/session/active", get(|| async { Json(json!({"data":{}})) }))
        .route("/api/session", get(|| async { Json(json!({"data":[],"cursor":{"next":null}})) }))
        .route("/api/session/{sid}", get(move |Path(sid): Path<String>| {
            let id = *native_id.lock().unwrap();
            async move { Json(json!({"data":{"id":sid,"metadata":{"factory_command":id},
                "location":{"directory":"/work"}}})) }
        }))
        .route("/api/session/{sid}/message", get(move |State(fake): State<Fake>, Query(query): Query<BTreeMap<String,String>>| {
            let messages = messages.clone();
            async move {
                assert!(!fake.native_changed.load(Ordering::SeqCst), "Delivery must never reread the next native turn");
                if query.contains_key("cursor") {
                    Json(json!({"data":messages[16..],"positions":(16..20).map(|i|(format!("msg_{i}"),i)).collect::<BTreeMap<_,_>>(),"cursor":{"next":null}}))
                } else { Json(json!({"data":messages[..16],"positions":(0..16).map(|i|(format!("msg_{i}"),i)).collect::<BTreeMap<_,_>>(),"cursor":{"next":"page2"}})) }
            }
        }))
        .route("/api/session/{sid}/{kind}", get(|| async { Json(json!({"data":[]})) }))
        .route("/v1/runners/{runner}/commands/{id}/archive", put(archive_upload))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal");
    let registration_file = dir.path().join("service.json");
    std::fs::write(
        &registration_file,
        json!({"url":endpoint,"password":"test"}).to_string(),
    )
    .unwrap();
    let runner = RunnerId::new();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--opencode-registration",
        registration_file.to_str().unwrap(),
    ])
    .unwrap();
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut record = record(&journal, runner, &endpoint);
    *root_id.lock().unwrap() = record.command.id;
    capture(&journal, &mut record, &args).await.unwrap();
    assert!(
        fake.received.lock().unwrap().is_empty(),
        "Native completion does not upload anything"
    );
    assert!(journal.has_conversation_archive(record.command.id));
    record.reported = true;
    journal.save(&record).unwrap();
    fake.native_changed.store(true, Ordering::SeqCst);
    let factory = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
    let registration = RegistrationId::new();
    {
        let _delivery = journal.claim_archive(record.command.id).unwrap();
        assert!(
            journal.claim_command(&record.command).is_none(),
            "One command cannot have two writers"
        );
        let mut successor = record.command.clone();
        successor.id = CommandId::new();
        successor.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: record.command.session_root(),
            previous_command_id: record.command.id,
        });
        let _next_turn = journal.claim_command(&successor).unwrap();
        assert!(
            deliver(&factory, &journal, &mut record, &args, registration)
                .await
                .is_err()
        );
    }
    let id = record.command.id;
    drop(journal);
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut restarted = journal.record(id).unwrap().unwrap();
    let first = restarted.archive.pending.clone().unwrap();
    fake.transfer_available.store(true, Ordering::SeqCst);
    assert!(
        !deliver(&factory, &journal, &mut restarted, &args, registration)
            .await
            .unwrap()
    );
    assert!(
        deliver(&factory, &journal, &mut restarted, &args, registration)
            .await
            .unwrap()
    );
    let requests = fake.received.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(
        serde_json::to_value(&requests[0].batch).unwrap(),
        serde_json::to_value(&first).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&requests[1].batch).unwrap(),
        serde_json::to_value(&first).unwrap(),
        "Lost receipts replay the exact durable body"
    );
    let delivered = requests[1..]
        .iter()
        .flat_map(|request| request.batch.messages.clone())
        .collect::<Vec<_>>();
    assert_eq!(delivered, originals);
    assert!(requests.last().unwrap().batch.final_scan_complete);
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn unsent_failure_captures_empty_archive_without_reading_an_older_native_turn() {
    let directory = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(
        &directory.path().join("journal"),
        "http://127.0.0.1:1",
        runner,
    )
    .unwrap();
    let mut record = record(&journal, runner, "http://127.0.0.1:1");
    record.agent.as_mut().unwrap().prompt_attempted = false;
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
    ])
    .unwrap();
    capture(&journal, &mut record, &args).await.unwrap();
    let sessions = journal.conversation_archive(record.command.id).unwrap();
    assert!(batch(&sessions[0]).unwrap().messages.is_empty());
    assert!(sessions[0].parent.is_none());
}
