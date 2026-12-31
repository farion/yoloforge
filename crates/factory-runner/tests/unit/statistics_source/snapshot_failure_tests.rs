use super::*;
use clap::Parser;
use std::sync::atomic::AtomicUsize;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unreadable_local_snapshot_never_polls_factory_paths_and_preserves_a_recoverable_cursor() {
    let directory = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1
    }))
    .unwrap();
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let app = Router::new().fallback(move || {
        count.fetch_add(1, Ordering::SeqCst);
        async { Json(json!({"ready":true,"paths":[]})) }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let journal = Journal::open(&directory.path().join("journal"), &endpoint, runner).unwrap();
    let record = journal.receive(command.clone()).unwrap();
    let repository = directory.path().join("missing-original-repository");
    let mut plan = crate::publication::Plan {
        snapshot: Some("a".repeat(40)),
        merger_target: None,
        recovery_failed_at: None,
        recovery_reported: false,
        checkout_preview: None,
        stream: command.stream_id,
        epoch: 1,
        target: repository.clone(),
        repository,
        branch: "main".into(),
        parent: "b".repeat(40),
        commit: "a".repeat(40),
        published: false,
    };
    journal.save_publication(command.id, &plan).unwrap();
    journal
        .statistics_enqueue_source(&command, &command.session_id(), None)
        .unwrap();
    let session = journal.statistics_session(1).unwrap().unwrap();
    let factory = FactoryClient::new(&endpoint, "test-snapshot-failure-token-at-least-32").unwrap();
    let registration = RegistrationId::new();
    let error = finalize(&factory, &journal, &record, registration, &session)
        .await
        .unwrap_err();
    assert!(error.is::<SnapshotReadFailure>());
    assert!(error.to_string().contains(&"a".repeat(40)));
    assert_eq!(
        requests.load(Ordering::SeqCst),
        0,
        "Unavailable local objects must be detected before requesting a path page"
    );
    journal
        .statistics_import_blocked(&session.id, registration, &error.to_string())
        .unwrap();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--server",
        &endpoint,
    ]);
    step(&factory, &journal, &args, registration).await.unwrap();
    assert_eq!(requests.load(Ordering::SeqCst), 0);
    assert!(
        !journal.statistics_import_failures().unwrap().is_empty(),
        "The concrete error must remain visible"
    );
    assert_eq!(journal.statistics_cursor(&session.id).unwrap(), 0);
    journal.save_publication(command.id, &plan).unwrap();
    assert!(
        journal.statistics_session(1).unwrap().is_none(),
        "Re-saving unchanged plans must not manufacture another retry"
    );
    plan.published = true;
    journal.save_publication(command.id, &plan).unwrap();
    assert!(journal.statistics_import_failures().unwrap().is_empty());
    assert_eq!(
        journal.statistics_session(1).unwrap().unwrap().after,
        0,
        "An actual workflow recovery resumes the retained cursor automatically"
    );
    server.abort();
}
