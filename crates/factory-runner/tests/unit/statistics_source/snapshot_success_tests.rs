use super::*;
use crate::workspace::git;
use axum::extract::Query;
use axum::response::sse::{Event, Sse};
use std::collections::BTreeMap;

#[tokio::test]
async fn statistics_paths_wait_for_projection_on_one_sse_receive_instead_of_polling_or_parking() {
    use axum::{
        http::HeaderMap,
        response::sse::{Event, Sse},
    };
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1
    }))
    .unwrap();
    let entered = Arc::new(tokio::sync::Notify::new());
    let projected = Arc::new(tokio::sync::Notify::new());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/runners/{runner}/commands/{id}/statistics-source",
        get({
            let (entered, projected, calls) = (entered.clone(), projected.clone(), calls.clone());
            move |headers: HeaderMap| {
                let (entered, projected) = (entered.clone(), projected.clone());
                calls.fetch_add(1, Ordering::SeqCst);
                assert_eq!(headers["accept"], "text/event-stream");
                async move {
                    Sse::new(futures_util::stream::once(async move {
                        entered.notify_one();
                        projected.notified().await;
                        Ok::<_, std::convert::Infallible>(
                            Event::default()
                                .event("queue")
                                .json_data(json!({"ready":true,"paths":["ready.rs"]}))
                                .unwrap(),
                        )
                    }))
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = FactoryClient::new(&endpoint, "test-statistics-sse-token-at-least-32").unwrap();
    let registration = RegistrationId::new();
    let receive = client.native_statistics_paths(&command, registration, "", 100);
    tokio::pin!(receive);
    tokio::select! {
        result=&mut receive=>panic!("Incomplete projection returned early: {result:?}"),
        result=tokio::time::timeout(std::time::Duration::from_secs(2),entered.notified())=>result.unwrap(),
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    projected.notify_one();
    let page = tokio::time::timeout(std::time::Duration::from_secs(2), receive)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(page.paths, ["ready.rs"]);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unfinished_final_page_is_rescheduled_before_an_absent_native_source_can_retire_it() {
    use clap::Parser;
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]).unwrap();
    git(
        &repo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-m",
            "original result",
        ],
    )
    .unwrap();
    let oid = git(&repo, &["rev-parse", "HEAD"]).unwrap();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1
    }))
    .unwrap();
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = requests.clone();
    let app=Router::new().route("/v1/runners/{runner}/commands/{id}/statistics-source",
        get(move || {
            count.fetch_add(1,Ordering::SeqCst);
            async {Sse::new(futures_util::stream::once(std::future::ready(
                Ok::<_,std::convert::Infallible>(Event::default().event("queue").json_data(
                    json!({"ready":true,"paths":(0..64).map(|i|format!("/dev/shm/file{i:03}")).collect::<Vec<_>>()})).unwrap())
            )))}
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let journal =
        Journal::open(&temp.path().join("journal"), &endpoint, command.runner_id).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.publication_notice = Some(PublicationNotice {
        unix_ms: 100,
        outcome: PublicationOutcome::Managed,
    });
    record.archive.finished = true;
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: command.session_id(),
            message_id: "done".into(),
            phase: AgentPhase::Succeeded,
            summary: "Completed".into(),
        },
    });
    journal.save(&record).unwrap();
    journal
        .save_publication(
            command.id,
            &crate::publication::Plan {
                snapshot: Some(oid.clone()),
                merger_target: None,
                recovery_failed_at: None,
                recovery_reported: false,
                checkout_preview: None,
                stream: command.stream_id,
                epoch: 1,
                target: repo.clone(),
                repository: repo,
                branch: "main".into(),
                parent: oid.clone(),
                commit: oid,
                published: false,
            },
        )
        .unwrap();
    journal
        .statistics_enqueue_source(&command, &command.session_id(), None)
        .unwrap();
    let session = journal.statistics_session(1).unwrap().unwrap();
    journal
        .statistics_progress(&session, &record, 0, 0, &[], None, 100)
        .unwrap();
    let args = Args::parse_from([
        "runner",
        "--id",
        &command.runner_id.to_string(),
        "--name",
        "test",
        "--server",
        &endpoint,
    ]);
    let client =
        FactoryClient::new(&endpoint, "test-snapshot-pagination-token-at-least-32").unwrap();
    step(&client, &journal, &args, RegistrationId::new())
        .await
        .unwrap();
    let pending = journal
        .statistics_session(u64::MAX - 2)
        .unwrap()
        .expect("The next final page must remain runnable");
    assert!(!pending.final_done);
    assert_eq!(pending.final_page, 1);
    assert_eq!(pending.final_after, "/dev/shm/file063");
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn final_snapshot_ignores_external_paths_and_reads_literal_git_paths_at_its_original_boundary(
) {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]).unwrap();
    std::fs::write(repo.join("file [1].rs"), "one\ntwo\n").unwrap();
    git(&repo, &["add", "--all"]).unwrap();
    git(
        &repo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "original result",
        ],
    )
    .unwrap();
    let snapshot = git(&repo, &["rev-parse", "HEAD"]).unwrap();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1
    }))
    .unwrap();
    let bodies = Arc::new(Mutex::new(Vec::<ReportNativeStatistics>::new()));
    let captured = bodies.clone();
    let app=Router::new().route("/v1/runners/{runner}/commands/{id}/statistics-source",
        get(|Query(query):Query<BTreeMap<String,String>>|async move {
            assert_eq!(query["through"],"12345","A later continuation must not change this final event's paths");
            Sse::new(futures_util::stream::once(std::future::ready(
                Ok::<_,std::convert::Infallible>(Event::default().event("queue").json_data(
                    json!({"ready":true,"paths":["/dev/shm/external","deleted.rs","file [1].rs"]})).unwrap())
            )))
        }).put(move |Json(body):Json<ReportNativeStatistics>| {
            let captured=captured.clone();
            async move {captured.lock().unwrap().push(body);Json(true)}
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let journal =
        Journal::open(&temp.path().join("journal"), &endpoint, command.runner_id).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.publication_notice = Some(PublicationNotice {
        unix_ms: 12345,
        outcome: PublicationOutcome::Managed,
    });
    journal.save(&record).unwrap();
    journal
        .save_publication(
            command.id,
            &crate::publication::Plan {
                snapshot: Some(snapshot.clone()),
                merger_target: None,
                recovery_failed_at: None,
                recovery_reported: false,
                checkout_preview: None,
                stream: command.stream_id,
                epoch: 1,
                target: repo.clone(),
                repository: repo,
                branch: "main".into(),
                parent: snapshot.clone(),
                commit: snapshot,
                published: false,
            },
        )
        .unwrap();
    journal
        .statistics_enqueue_source(&command, &command.session_id(), None)
        .unwrap();
    let session = journal.statistics_session(1).unwrap().unwrap();
    let client = FactoryClient::new(&endpoint, "test-snapshot-success-token-at-least-32").unwrap();
    finalize(&client, &journal, &record, RegistrationId::new(), &session)
        .await
        .unwrap();
    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 1);
    assert_eq!(
        bodies[0]
            .events
            .iter()
            .flat_map(|event| event.files.iter().map(|file| file.path.as_str()))
            .collect::<Vec<_>>(),
        ["deleted.rs", "file [1].rs"]
    );
    assert_eq!(
        bodies[0].events.len(),
        2,
        "One measured part per file, without external captures"
    );
    for (part, event) in bodies[0].events.iter().enumerate() {
        assert_eq!(event.sequence, session.final_page + 1);
        assert_eq!(event.part, part as u32);
        assert_eq!(event.files.len(), 1);
        assert_eq!(event.kind, "intent.final");
        assert_eq!(event.at_ms, 12345);
        assert_eq!(event.origin, command.id.to_string());
    }
    assert!(!bodies[0].events[0].files[0].after_exists);
    assert_eq!(bodies[0].events[1].files[0].added, 2);
    let done: bool = journal
        .db
        .query_row(
            "SELECT final_done FROM statistics_sessions WHERE session_id=?1",
            [&session.id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        done,
        "Excluded external files must not strand the finalization cursor"
    );
    server.abort();
}
