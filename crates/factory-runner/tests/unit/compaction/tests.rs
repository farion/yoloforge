use super::*;
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};
#[derive(Clone)]
struct Fake {
    request: Arc<Mutex<Compaction>>,
    posts: Arc<AtomicUsize>,
    visible: Arc<AtomicBool>,
}
async fn current(State(f): State<Fake>) -> Json<Compaction> {
    Json(f.request.lock().unwrap().clone())
}
async fn report(State(f): State<Fake>, Json(body): Json<ReportCompaction>) -> Json<Compaction> {
    let mut v = f.request.lock().unwrap();
    v.state = body.state;
    v.summary = body.summary;
    v.revision.0 += 1;
    Json(v.clone())
}
async fn session(State(f): State<Fake>) -> Json<serde_json::Value> {
    let v = f.request.lock().unwrap();
    Json(
        serde_json::json!({"data":{"id":v.session_id,"metadata":{"factory_command":v.command_id},"location":{"directory":"/prepared"}}}),
    )
}
async fn message(State(f): State<Fake>) -> Response {
    if !f.visible.load(Ordering::SeqCst) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let v = f.request.lock().unwrap();
    Json(serde_json::json!({"data":{"id":v.message_id,"type":"compaction","reason":"manual","status":"completed"}})).into_response()
}
async fn compact(State(f): State<Fake>, Json(body): Json<serde_json::Value>) -> Response {
    assert_eq!(body["id"], f.request.lock().unwrap().message_id);
    assert_eq!(body["delivery"], "steer");
    f.posts.fetch_add(1, Ordering::SeqCst);
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}
#[tokio::test(flavor = "multi_thread")]
async fn lost_compaction_confirmation_is_reconciled_after_restart_without_reposting() {
    let runner = RunnerId::new();
    let id = CommandId::new();
    let request_id = RequestId::new();
    let request = Compaction {
        request_id,
        command_id: id,
        session_id: agent_session_id(id),
        message_id: compaction_message_id(request_id),
        reason: "obsolete context".into(),
        revision: Revision(1),
        state: CompactionState::Requested,
        summary: "requested".into(),
    };
    let fake = Fake {
        request: Arc::new(Mutex::new(request)),
        posts: Arc::new(AtomicUsize::new(0)),
        visible: Arc::new(AtomicBool::new(false)),
    };
    let router = Router::new()
        .route(
            "/v1/runners/{runner}/commands/{id}/compaction",
            get(current).put(report),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/control",
            get(|| async { Json(Option::<StreamControl>::None) }),
        )
        .route("/api/session/{session}", get(session))
        .route("/api/session/{session}/message/{id}", get(message))
        .route(
            "/api/session/{session}/inbox",
            get(|| async { Json(serde_json::json!({"data":[]})) }),
        )
        .route("/api/session/{session}/compact", post(compact))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal");
    let registration = dir.path().join("service.json");
    std::fs::write(
        &registration,
        serde_json::to_vec(&serde_json::json!({"url":endpoint,"password":"test-only"}))
            .unwrap(),
    )
    .unwrap();
    let args = Args {
        no_intents: false,
        instance_id: None,
        control_file: None,
        open_session: None,
        fetch_repository: None,
        session_readiness: false,
        inspect_model: None,
        publish_review: None,
        hosting_config: None,
        archive_source_root: Vec::new(),
        rescan_archive_files: None,
        watch_publications: None,
        publish_result: None,
        record_integrated_snapshot: None,
        review_image: None,
        review_docker_socket: "/var/run/docker.sock".into(),
        containment: None,
        server: endpoint.clone(),
        id: runner,
        name: "test".into(),
        location: crate::Location::Local,
        opencode_registration: Some(registration),
        managed_opencode: None,
        replace_managed_opencode: false,
        journal: Some(path.clone()),
        repositories: None,
        workspace_root: None,
    };
    let factory =
        FactoryClient::new(&endpoint, "test-only-factory-token-0123456789abcdef").unwrap();
    let command = RunnerCommand {
        intent_key: None,
        id,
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
    record.agent=Some(serde_json::from_value(serde_json::json!({"workspace":{"path":"/prepared","branch":"test","base_commit":"a".repeat(40)},"endpoint":endpoint,"session_attempted":true,"prompt_attempted":true})).unwrap());
    journal.save(&record).unwrap();
    assert!(!process(
        &factory,
        &journal,
        &mut record,
        &args,
        RegistrationId::new(),
        true
    )
    .await
    .unwrap());
    assert_eq!(fake.posts.load(Ordering::SeqCst), 1);
    drop(journal);
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut record = journal.receive(command).unwrap();
    assert!(record.compactions[&request_id].attempted);
    assert!(!process(
        &factory,
        &journal,
        &mut record,
        &args,
        RegistrationId::new(),
        true
    )
    .await
    .unwrap());
    assert_eq!(fake.posts.load(Ordering::SeqCst), 1);
    fake.visible.store(true, Ordering::SeqCst);
    assert!(process(
        &factory,
        &journal,
        &mut record,
        &args,
        RegistrationId::new(),
        false
    )
    .await
    .unwrap());
    assert_eq!(fake.posts.load(Ordering::SeqCst), 1);
    assert_eq!(
        fake.request.lock().unwrap().state,
        CompactionState::Succeeded
    );
    // A new request arriving after the execution result must never start work.
    {
        let mut request = fake.request.lock().unwrap();
        request.request_id = RequestId::new();
        request.message_id = compaction_message_id(request.request_id);
        request.state = CompactionState::Requested;
    }
    assert!(process(
        &factory,
        &journal,
        &mut record,
        &args,
        RegistrationId::new(),
        false
    )
    .await
    .unwrap());
    assert_eq!(
        fake.request.lock().unwrap().state,
        CompactionState::Rejected
    );
    assert_eq!(fake.posts.load(Ordering::SeqCst), 1);
    task.abort();
}
