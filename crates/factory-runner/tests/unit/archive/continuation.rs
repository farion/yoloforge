use super::*;
use axum::{
    extract::{Path as RoutePath, Query, State},
    routing::{get, put},
    Json, Router,
};
use clap::Parser;
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};

#[tokio::test(flavor = "multi_thread")]
async fn waiting_continuation_mirrors_its_existing_session_without_admitting_or_replaying_a_prompt()
{
    let runner = RunnerId::new();
    let root = CommandId::new();
    let current = CommandId::new();
    let reads = Arc::new(AtomicUsize::new(0));
    let requests = reads.clone();
    let seen = Arc::new(Mutex::new(Vec::<ReportArchive>::new()));
    let router =
        Router::new()
            .route(
                "/api/session/{sid}",
                get(move |RoutePath(sid): RoutePath<String>| async move {
                    Json(json!({"data":{"id":sid,"metadata":{"factory_command":root},
                "location":{"directory":"/work"}}}))
                }),
            )
            .route(
                "/api/session/{sid}/message",
                get(move |Query(query): Query<BTreeMap<String, String>>| {
                    let number = requests.fetch_add(1, Ordering::SeqCst);
                    async move {
                        assert_eq!(query.get("order").map(String::as_str), Some("desc"),
                    "Waiting for admission must sample live output, not traverse old history");
                        Json(json!({"data":[{"id":"msg_previous_live","type":"assistant",
                    "content":[{"type":"text","text":format!("Actual native progress {number}")}]}],
                    "positions":{"msg_previous_live":49},"cursor":{"next":null}}))
                    }
                }),
            )
            .route(
                "/v1/runners/{runner}/commands/{id}/archive",
                put(
                    |State(seen): State<Arc<Mutex<Vec<ReportArchive>>>>,
                     Json(body): Json<ReportArchive>| async move {
                        let receipt = ArchiveStatus {
                            session_id: body.batch.session_id.clone(),
                            revision: body.batch.revision,
                            captured_unix_ms: body.batch.captured_unix_ms,
                            final_scan_complete: body.batch.final_scan_complete,
                        };
                        seen.lock().unwrap().push(body);
                        Json(receipt)
                    },
                ),
            )
            .with_state(seen.clone());
    // No prompt, interruption, session mutation or tool route exists.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let factory = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
    let dir = tempfile::tempdir().unwrap();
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
    let journal = Journal::open(&dir.path().join("journal"), &endpoint, runner).unwrap();
    let mut record = journal
        .receive(
            serde_json::from_value(json!({
                "id":current,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
                "kind":"run_agent","state":"accepted","created_unix_ms":1,
                "agent_spec":{"prompt":"Continue only after the predecessor ends",
                    "profile":ExecutionProfile::default(),"role":"implementer",
                    "continuation":{"root_command_id":root,"previous_command_id":root}}
            }))
            .unwrap(),
        )
        .unwrap();
    record.agent = Some(
        serde_json::from_value(json!({
            "workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":false,"prompt_attempted":false
        }))
        .unwrap(),
    );
    journal.save(&record).unwrap();
    let registration = RegistrationId::new();
    for number in 0..2 {
        assert!(step(&factory, &journal, &mut record, &args, registration)
            .await
            .unwrap());
        record = journal.record(current).unwrap().unwrap();
        assert!(!record.agent.as_ref().unwrap().prompt_attempted);
        assert!(!record.agent.as_ref().unwrap().session_attempted);
        assert!(record.result.is_none());
        assert!(!record.archive.finished);
        let batches = seen.lock().unwrap();
        assert_eq!(batches.len(), number + 1);
        let batch = &batches[number].batch;
        assert_eq!(batch.session_id, agent_session_id(root));
        assert!(!batch.final_scan_complete);
        assert_eq!(batch.messages[0]["id"], "msg_previous_live");
        assert_eq!(
            batch.messages[0]["content"][0]["text"],
            format!("Actual native progress {number}")
        );
    }
    crate::agent::capture(&mut record, &args).await.unwrap();
    assert!(
        record.excerpt.is_none(),
        "Predecessor output is not activity of an unadmitted prompt"
    );
    // A fresh unsent execution must never attach another turn's history.
    let continuation = record
        .command
        .agent_spec
        .as_mut()
        .unwrap()
        .continuation
        .take();
    assert!(step(&factory, &journal, &mut record, &args, registration)
        .await
        .unwrap());
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    // A pre-send terminal failure keeps the existing empty final receipt.
    record.command.agent_spec.as_mut().unwrap().continuation = continuation;
    publish_live_tail(&factory, &journal, &mut record, &args, registration)
        .await
        .unwrap();
    assert_eq!(
        reads.load(Ordering::SeqCst),
        2,
        "Closing an unsent turn must not sample the previous response as its final answer"
    );
    assert_eq!(seen.lock().unwrap().len(), 2);
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: record.command.session_id(),
            message_id: agent_message_id(current),
            phase: AgentPhase::Failed,
            summary: "Continuation was not sent".into(),
        },
    });
    assert!(step(&factory, &journal, &mut record, &args, registration)
        .await
        .unwrap());
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    let batches = seen.lock().unwrap();
    assert!(batches.last().unwrap().batch.final_scan_complete);
    assert!(batches.last().unwrap().batch.messages.is_empty());
    server.abort();
}
