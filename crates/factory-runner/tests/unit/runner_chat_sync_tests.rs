//! Real worker wakeup and native Git transport, without a Factory service/database.
use super::*;
use axum::{
    extract::Query,
    routing::{get, post, put},
    Json, Router,
};
use clap::Parser;
use factory_platform::checkout;
use std::collections::BTreeMap;

#[tokio::test]
async fn compact_checkout_completion_notifies_only_the_command_project() {
    let temp = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let project = ProjectId::new();
    let journal =
        crate::journal::Journal::open(&temp.path().join("journal"), "http://test", runner).unwrap();
    let mut record=journal.receive(serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "workspace_spec":{"project_id":project,"branch":"chat-existing-checkout","base_branch":"main"},
        "agent_spec":{"role":"direct","prompt":"Implement","profile":ExecutionProfile::default()}
    })).unwrap()).unwrap();
    record.agent=Some(serde_json::from_value(serde_json::json!({
        "workspace":{"path":"C:/yf/r/b8cdd67b/p/f61ddb19","branch":"chat-existing-checkout","base_commit":""},
        "endpoint":"http://test","session_attempted":true,"prompt_attempted":true
    })).unwrap());
    let expected = journal.checkout_events.for_project(project);
    let other = journal.checkout_events.for_project(ProjectId::new());
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: record.command.session_id(),
            message_id: agent_message_id(record.command.id),
            phase: AgentPhase::Succeeded,
            summary: "Implemented".into(),
        },
    });
    journal.save(&record).unwrap();
    tokio::select! {
        biased;
        _=other.notified()=>panic!("Unrelated checkout was notified"),
        _=expected.notified()=>(),
        _=std::future::ready(())=>panic!("Missing completion notification"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn completed_chat_wakes_existing_worker_and_submits_glb_edit_without_a_manual_request() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap().join("yf/r/runner");
    std::fs::create_dir_all(&root).unwrap();
    let runner = RunnerId::new();
    let reg = RegistrationId::new();
    let project = ProjectId::new();
    let main = crate::paths::main(&root, project).unwrap();
    std::fs::create_dir_all(&main).unwrap();
    checkout::prepare(main.to_str().unwrap(), "main").unwrap();
    let model = main.join("model.glb");
    let initial = b"glTF\x02\0\0\0\x30\0\0\0\x1c\0\0\0JSON{\"asset\":{\"version\":\"2.0\"}} ";
    std::fs::write(&model, initial).unwrap();
    checkout::git(&main, &["add", "model.glb"]).unwrap();
    checkout::git(
        &main,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "Base",
        ],
    )
    .unwrap();
    let base = checkout::current(main.to_str().unwrap()).unwrap().unwrap();
    let journal =
        crate::journal::Journal::open(&root.join("journal"), "http://test", runner).unwrap();
    let mut record=journal.receive(serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "workspace_spec":{"project_id":project,"branch":"main","base_branch":"main"},
        "agent_spec":{"role":"direct","prompt":"Implement","profile":ExecutionProfile::default()}
    })).unwrap()).unwrap();
    record.agent=Some(serde_json::from_value(serde_json::json!({
        "workspace":{"path":git_path(&main).unwrap(),"branch":"chat-existing-checkout","base_commit":""},
        "endpoint":"http://test","session_attempted":true,"prompt_attempted":true
    })).unwrap());
    journal.save(&record).unwrap();
    assert!(journal.begin_chat_checkout(&record).unwrap());
    let mut edited = *initial;
    edited[20..].rotate_right(1);
    std::fs::write(&model, edited).unwrap();
    let blob = checkout::git(&main, &["hash-object", "model.glb"]).unwrap();
    // Reproduce a still accepted turn after restart while the Factory has
    // integrated an unrelated file. The native transfer must precede staging.
    let upstream = root.join("upstream");
    checkout::git(
        &root,
        &[
            "clone",
            "--",
            &git_path(&main).unwrap(),
            &git_path(&upstream).unwrap(),
        ],
    )
    .unwrap();
    std::fs::write(upstream.join("incoming.txt"), "Factory").unwrap();
    checkout::git(&upstream, &["add", "incoming.txt"]).unwrap();
    checkout::git(
        &upstream,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "Incoming",
        ],
    )
    .unwrap();
    let integrated = checkout::current(upstream.to_str().unwrap())
        .unwrap()
        .unwrap();
    assert_ne!(base, integrated);
    let spec = wire::Project {
        id: project,
        branch: "main".into(),
        local: vec![],
        personal: vec![],
        legacy: None,
        external: None,
        initialize: false,
        authoritative: true,
        state: wire::State {
            head: Some(integrated.clone()),
            ..Default::default()
        },
    };
    let remote = root.join("remote.git");
    checkout::git(&root, &["init", "--bare", &git_path(&remote).unwrap()]).unwrap();
    checkout::git(
        &remote,
        &[
            "fetch",
            "--no-tags",
            "--",
            &git_path(&upstream).unwrap(),
            &format!("HEAD:refs/factory/commits/{integrated}"),
        ],
    )
    .unwrap();
    let cursor = RequestId::new();
    let (observed, mut reports) = tokio::sync::mpsc::unbounded_channel();
    let (offered, mut offers) = tokio::sync::mpsc::unbounded_channel();
    let (status, mut statuses) = tokio::sync::mpsc::unbounded_channel();
    let later = main.join("later.txt");
    let app = Router::new()
        .route(
            &format!("/v1/runners/{runner}/sync-events"),
            get(
                move |Query(query): Query<BTreeMap<String, String>>| async move {
                    if query.contains_key("after") {
                        std::future::pending::<()>().await;
                    }
                    Json(cursor)
                },
            ),
        )
        .route(
            &format!("/v1/runners/{runner}/project-sync"),
            get(move || {
                let spec = spec.clone();
                async move { Json(vec![spec]) }
            }),
        )
        .route(
            &format!("/v1/runners/{runner}/checkouts"),
            get(|| async { Json(Vec::<wire::RunnerCheckout>::new()) }),
        )
        .route(
            &format!("/v1/runners/{runner}/checkout-verification"),
            get(|| async { Json(serde_json::Value::Null) }),
        )
        .route(
            &format!("/v1/runners/{runner}/project-sync/{project}"),
            post(|| async { Json(()) }),
        )
        .route(
            &format!("/v1/runners/{runner}/project-sync/{project}/activity"),
            post(|| async { Json(()) }),
        )
        .route(
            &format!("/v1/runners/{runner}/sync/{project}/checkout"),
            put(move |Json(report): Json<wire::RunnerCheckoutReport>| {
                observed.send(report).unwrap();
                async { Json(()) }
            }),
        )
        .route(
            &format!("/v1/runners/{runner}/sync/{project}/chat-sync"),
            put(
                move |Json(report): Json<factory_protocol::directs::ChatCheckoutReport>| {
                    status.send(report).unwrap();
                    async { Json(()) }
                },
            ),
        )
        .route(
            &format!("/v1/runners/{runner}/sync/{project}/checkout/integrate"),
            put(move |Query(input): Query<wire::PersonalSubmission>| {
                offered.send(input.oid.clone()).unwrap();
                std::fs::write(&later, "New work arriving during upload").unwrap();
                async move {
                    Json(serde_json::json!({
                        "sequence":1,"source":format!("personal/{runner}"),"oid":input.oid,
                        "command":null,"status":"queued","base":null,"resolution":null,"result":null
                    }))
                }
            }),
        );
    let app = crate::native_git_fixture::routes(app, remote.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client =
        FactoryClient::new(&url, "chat-sync-test-token-at-least-thirty-two-bytes").unwrap();
    let mut args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
    ])
    .unwrap();
    args.workspace_root = Some(root);
    let path = journal.path().to_owned();
    let changed = journal.checkout_events.clone();
    let (_connection, status) = tokio::sync::watch::channel(None);
    let worker = tokio::spawn(async move {
        maintain_with_turns(&client, &args, reg, &path, status, changed).await
    });
    let report = tokio::time::timeout(std::time::Duration::from_secs(8), reports.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(report.report.phase, wire::TargetPhase::LocalChanges);
    assert!(offers.try_recv().is_err());
    assert_eq!(
        checkout::current(main.to_str().unwrap()).unwrap(),
        Some(integrated)
    );
    assert_eq!(
        std::fs::read(main.join("incoming.txt")).unwrap(),
        b"Factory"
    );
    assert_eq!(std::fs::read(&model).unwrap(), edited);
    assert!(checkout::git(&main, &["diff", "--cached", "--name-only"])
        .unwrap()
        .is_empty());
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: record.command.session_id(),
            message_id: agent_message_id(record.command.id),
            phase: AgentPhase::Succeeded,
            summary: "Implemented".into(),
        },
    });
    let completed = std::time::Instant::now();
    journal.save(&record).unwrap(); // Ordinary completion notification; no manual sync.
    let oid = tokio::time::timeout(std::time::Duration::from_secs(8), offers.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(
        completed.elapsed() < std::time::Duration::from_secs(8),
        "No five-minute quiet wait"
    );
    assert_eq!(
        checkout::git(&remote, &["rev-parse", &format!("{oid}:model.glb")]).unwrap(),
        blob
    );
    let receipt = tokio::time::timeout(std::time::Duration::from_secs(8), async {
        loop {
            let report = statuses.recv().await.unwrap();
            if report.oid.is_some() {
                break report;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(receipt.commands, vec![record.command.id]);
    assert_eq!(receipt.oid, Some(oid));
    assert!(receipt.error.is_none());
    let follow_up = tokio::time::timeout(std::time::Duration::from_secs(8), async {
        loop {
            let report = reports.recv().await.unwrap();
            if report.report.auto_submit_at_ms.is_some() {
                break report;
            }
        }
    })
    .await
    .unwrap();
    assert!(follow_up.report.auto_submit_at_ms.unwrap()>now_ms()+295_000,
        "New writes retain their independent quiet period after the completed Chat snapshot was submitted");
    assert!(journal
        .db
        .query_row(
            "SELECT settled FROM chat_checkout_turns WHERE command_id=?1",
            [record.command.id.to_string()],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    assert_eq!(
        std::fs::read_to_string(main.join("later.txt")).unwrap(),
        "New work arriving during upload"
    );
    assert!(checkout::git(&main, &["cat-file", "-e", "HEAD:later.txt"]).is_err());
    assert!(offers.try_recv().is_err());
    worker.abort();
    let _ = worker.await;
    server.abort();
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}
