use super::*;
use axum::{
    response::IntoResponse,
    routing::{get, put},
    Json, Router,
};
use serde_json::json;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
#[path = "snapshot_failure_tests.rs"]
mod snapshot_failure_tests;
#[path = "snapshot_success_tests.rs"]
mod snapshot_success_tests;
#[test]
fn idle_statistics_pages_stop_after_the_first_receipt_without_suppressing_new_work() {
    assert!(
        requires_report(0, 0, false),
        "A new parent needs a durable Factory binding"
    );
    for caught_up in [1, 1000, u64::MAX] {
        assert!(
            !requires_report(caught_up, 0, false),
            "A later idle sampling clock is not new work"
        );
        assert!(
            requires_report(caught_up, 1, false),
            "Live execution observation must advance"
        );
        assert!(
            requires_report(caught_up, 0, true),
            "New facts, including wait boundaries, must be delivered"
        );
    }
    assert!(
        requires_report(0, 0, false),
        "A failed first receipt leaves the catch-up cursor unset"
    );
}
#[tokio::test]
async fn statistics_413_splits_actual_serialized_measurements_without_repeating_the_same_page() {
    use factory_core::statistics_measurements::FileMeasurement;
    use factory_protocol::statistics::MeasuredEvent;
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    }))
    .unwrap();
    let attempts = Arc::new(Mutex::new(Vec::new()));
    let receipts = Arc::new(Mutex::new(std::collections::BTreeMap::new()));
    let sent = attempts.clone();
    let saved = receipts.clone();
    const LIMIT: usize = 1500;
    let app = Router::new().route(
        "/v1/runners/{runner}/commands/{id}/statistics-source",
        put(move |Json(body): Json<ReportNativeStatistics>| {
            let sent = sent.clone();
            let saved = saved.clone();
            async move {
                let bytes = serde_json::to_vec(&body).unwrap();
                sent.lock().unwrap().push(bytes.clone());
                if bytes.len() > LIMIT {
                    return axum::http::StatusCode::PAYLOAD_TOO_LARGE.into_response();
                }
                for event in body.events {
                    let value = serde_json::to_vec(&event).unwrap();
                    if let Some(previous) = saved
                        .lock()
                        .unwrap()
                        .insert((event.sequence, event.part), value.clone())
                    {
                        assert_eq!(previous, value);
                    }
                }
                Json(true).into_response()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let factory =
        FactoryClient::new(&endpoint, "test-compact-measurements-token-at-least-32").unwrap();
    let body = ReportNativeStatistics {
        ownership_epoch: 1,
        session_id: command.session_id(),
        parent_session_id: None,
        observed_unix_ms: 10,
        active_unix_ms: 0,
        summaries: vec![],
        events: (1..=8)
            .map(|sequence| MeasuredEvent {
                sequence,
                part: 0,
                at_ms: sequence,
                kind: "session.file.boundary".into(),
                origin: String::new(),
                tool_id: Some(format!("tool-{sequence}")),
                wait_id: None,
                file_order: sequence * 1000,
                message_id: None,
                missing_files: false,
                files: vec![FileMeasurement {
                    path: format!("file-{sequence}.rs"),
                    before_hash: format!("1:{}", "0".repeat(64)),
                    after_hash: format!("1:{}", "1".repeat(64)),
                    before_exists: true,
                    after_exists: true,
                    complete: true,
                    binary: false,
                    added: 1,
                    removed: 0,
                }],
            })
            .collect(),
    };
    assert!(factory
        .report_native_statistics(&command, RegistrationId::new(), &body)
        .await
        .unwrap());
    assert_eq!(receipts.lock().unwrap().len(), 8);
    let attempts = attempts.lock().unwrap();
    assert!(attempts.first().unwrap().len() > LIMIT);
    assert!(
        attempts.iter().skip(1).all(|page| page != &attempts[0]),
        "A 413 must change the next request"
    );
    assert!(attempts.iter().any(|page| page.len() <= LIMIT));
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn statistics_irreducible_413_keeps_cursor_and_durable_error_until_registration_renewal() {
    use clap::Parser;
    let directory = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    }))
    .unwrap();
    let source = command.session_id();
    let denied = Arc::new(AtomicBool::new(true));
    let deny = denied.clone();
    let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let requests = attempts.clone();
    let app=Router::new()
        .route("/api/session",get(||async {Json(json!({"data":[],"cursor":{"next":null}}))}))
        .route("/factory-statistics",get(move || {let source=source.clone();async move {
            Json(json!({"after":7,"more":false,"sampled_at":10,"events":[
                {"type":"session.execution.started","created":10,"durable":{"seq":7},"data":{"sessionID":source}}]}))
        }}))
        .route("/v1/runners/{runner}/commands/{id}/statistics-source",put(move || {
            let deny=deny.clone();let requests=requests.clone();async move {
                requests.fetch_add(1,Ordering::SeqCst);
                if deny.load(Ordering::SeqCst) {axum::http::StatusCode::PAYLOAD_TOO_LARGE.into_response()}
                else {Json(true).into_response()}
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let registration = directory.path().join("registration");
    std::fs::write(
        &registration,
        json!({"url":endpoint,"password":"test"}).to_string(),
    )
    .unwrap();
    let mut args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--server",
        &endpoint,
    ]);
    args.opencode_registration = Some(registration);
    let path = directory.path().join("journal");
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.agent = Some(
        serde_json::from_value(json!({
            "workspace":{"path":"/retained","branch":"retained","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"prompt_attempted":true,"session_attempted":true
        }))
        .unwrap(),
    );
    journal.save(&record).unwrap();
    let factory = FactoryClient::new(&endpoint, "test-irreducible-statistics-at-least-32").unwrap();
    let lease = RegistrationId::new();
    assert!(step(&factory, &journal, &args, lease).await.is_err());
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    drop(journal);
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    step(&factory, &journal, &args, lease).await.unwrap();
    assert!(journal.statistics_session(u64::MAX-2).unwrap().is_none(),
        "A known irreducible failure waits for changed inputs instead of being selected on every pass");
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(journal.statistics_cursor(&command.session_id()).unwrap(), 0);
    denied.store(false, Ordering::SeqCst);
    step(&factory, &journal, &args, RegistrationId::new())
        .await
        .unwrap();
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(journal.statistics_cursor(&command.session_id()).unwrap(), 7);
    server.abort();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn absent_native_source_is_retired_only_after_its_remaining_events_are_received() {
    use clap::Parser;
    let directory = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1
    }))
    .unwrap();
    let session = command.session_id();
    let source = session.clone();
    let receipts = Arc::new(Mutex::new(Vec::new()));
    let received = receipts.clone();
    let app=Router::new()
        .route("/api/session",get(||async {Json(json!({"data":[],"cursor":{"next":null}}))}))
        .route("/factory-statistics",get(move || {
            let session=source.clone();
            async move {Json(json!({"after":7,"more":false,"sampled_at":10,"events":[{
                "type":"session.execution.started","created":10,"durable":{"seq":7},"data":{"sessionID":session}
            }]}))}
        }))
        .route("/v1/runners/{runner}/commands/{id}/statistics-source",put(move |Json(body):Json<ReportNativeStatistics>| {
            let received=received.clone();
            async move {received.lock().unwrap().push(body);Json(true)}
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let registration = directory.path().join("registration.json");
    std::fs::write(
        &registration,
        json!({"url":endpoint,"password":"test"}).to_string(),
    )
    .unwrap();
    let mut args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--server",
        &endpoint,
    ]);
    args.opencode_registration = Some(registration);
    let path = directory.path().join("journal");
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.agent = Some(
        serde_json::from_value(json!({
            "workspace":{"path":"/retained","branch":"retained","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"prompt_attempted":true,"session_attempted":true
        }))
        .unwrap(),
    );
    journal.save(&record).unwrap();
    let factory = FactoryClient::new(&endpoint, "statistics-test-token-at-least-32").unwrap();
    step(&factory, &journal, &args, RegistrationId::new())
        .await
        .unwrap();
    assert_eq!(journal.statistics_cursor(&session).unwrap(), 7);
    assert!(journal.statistics_session(u64::MAX - 1).unwrap().is_none());
    assert_eq!(receipts.lock().unwrap().len(), 1);
    drop(journal);
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    assert!(
        journal.statistics_session(u64::MAX - 1).unwrap().is_none(),
        "Retirement must survive restart"
    );
    assert_eq!(
        journal
            .record(command.id)
            .unwrap()
            .unwrap()
            .agent
            .unwrap()
            .workspace
            .path,
        "/retained"
    );
    server.abort();
}
#[test]
fn statistics_final_tree_distinguishes_deletion_regular_binary_and_nonregular_objects() {
    let oid = "a".repeat(40);
    assert_eq!(snapshot_entry("").unwrap(), SnapshotEntry::Absent);
    for mode in ["100644", "100755"] {
        assert_eq!(
            snapshot_entry(&format!("{mode} blob {oid}\tfile.bin\0")).unwrap(),
            SnapshotEntry::Blob(oid.clone())
        );
    }
    for (mode, kind) in [("120000", "blob"), ("040000", "tree"), ("160000", "commit")] {
        assert_eq!(
            snapshot_entry(&format!("{mode} {kind} {oid}\tpath\0")).unwrap(),
            SnapshotEntry::Unsupported
        );
    }
    assert!(snapshot_entry("100644 blob --option\tfile\0").is_err());
    assert!(snapshot_entry("broken").is_err());
}

#[test]
fn snapshot_paths_never_pass_external_captures_to_git_on_either_platform() {
    for path in [
        "/dev/shm/build.init.gradle",
        "/tmp/file",
        "C:\\temp\\file",
        "C:/temp/file",
        "\\\\host\\share\\file",
        "../file",
        "dir/../../file",
        ".git/config",
        "dir/.git/config",
        "bad\0path",
        "",
    ] {
        assert!(!snapshot_path(path), "{path:?}");
    }
    for path in [
        "Cargo.toml",
        "dir/file.rs",
        "dir/file [1].rs",
        ":name",
        "dir/file:stream",
        "file-é",
    ] {
        assert!(snapshot_path(path), "{path:?}");
    }
}
#[tokio::test]
async fn statistics_source_flush_does_not_acknowledge_before_the_durable_receipt() {
    let command = RunnerCommand {
        id: CommandId::new(),
        intent_key: None,
        stream_id: StreamId::new(),
        runner_id: RunnerId::new(),
        ownership_epoch: 1,
        kind: CommandKind::RunAgent,
        state: CommandState::Succeeded,
        result: None,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
        created_unix_ms: 1,
    };
    let session = command.session_id();
    let native_session = session.clone();
    let receipts = Arc::new(Mutex::new(Vec::new()));
    let received = receipts.clone();
    let deny = Arc::new(AtomicBool::new(true));
    let reject = deny.clone();
    let router=Router::new()
        .route("/factory-statistics",get(move || {
            let session=native_session.clone();
            async move {Json(json!({"after":2,"more":false,"events":[
                {"type":"session.execution.started","created":10,"durable":{"seq":1},"data":{"sessionID":session}},
                {"type":"session.tool.success","created":20,"durable":{"seq":2},"data":{"sessionID":session,"id":"shell"},
                    "metadata":{"factory_statistics":{"files":[
                        {"path":"a.rs","before":"610a","after":"610a620a"}],"missing":false}}}
            ]}))}
        }))
        .route("/v1/runners/{runner}/commands/{id}/statistics-source",put(move |Json(body):Json<ReportNativeStatistics>| {
            let reject=reject.clone();let received=received.clone();
            async move {
                if reject.load(Ordering::SeqCst) {return Json(false).into_response();}
                received.lock().unwrap().push(body);
                Json(true).into_response()
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let native =
        OpenCodeClient::from_credentials(endpoint.clone(), "statistics-test".into()).unwrap();
    let factory = FactoryClient::new(&endpoint, "test-statistics-token-0123456789abcdef").unwrap();
    let registration = RegistrationId::new();
    let directory = tempfile::tempdir().unwrap();
    let journal = Journal::open(
        &directory.path().join("journal"),
        &endpoint,
        command.runner_id,
    )
    .unwrap();
    assert!(flush(
        &factory,
        &native,
        &journal,
        &command,
        registration,
        &session,
        None,
        0
    )
    .await
    .is_err());
    assert!(receipts.lock().unwrap().is_empty());
    deny.store(false, Ordering::SeqCst);
    assert_eq!(
        flush(
            &factory,
            &native,
            &journal,
            &command,
            registration,
            &session,
            None,
            0
        )
        .await
        .unwrap(),
        2
    );
    let receipts = receipts.lock().unwrap();
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0].events[1].files[0].added, 1);
    assert_eq!(receipts[0].events[1].files[0].removed, 0);
    let wire = serde_json::to_string(&receipts[0]).unwrap();
    for forbidden in [
        "\"610a\"",
        "\"610a620a\"",
        "\"before\"",
        "\"after\"",
        "\"states\"",
        "\"lines\"",
    ] {
        assert!(!wire.contains(forbidden));
    }
    assert_eq!(receipts[0].session_id, session);
    server.abort();
}
