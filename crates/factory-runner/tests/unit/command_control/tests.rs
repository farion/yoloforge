use super::*;
use axum::{routing::get, Json, Router};
use clap::Parser;
use serde_json::json;
use std::sync::{Arc, Mutex};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restart_closes_blocked_chat_after_native_idle_and_releases_only_its_checkout() {
    use factory_platform::checkout as git;
    let temp = tempfile::tempdir().unwrap();
    let checkout = temp.path().join(ProjectId::new().to_string());
    let path = checkout.to_str().unwrap();
    git::prepare(path, "main").unwrap();
    git::git(
        &checkout,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "base",
        ],
    )
    .unwrap();
    let runner = RunnerId::new();
    let command:RunnerCommand=serde_json::from_value(json!({
        "id":"cca51cd5-551b-4005-a598-a6ff7e7e527f","stream_id":"33badbcb-84f1-4585-a2dd-d2fbce9cca09",
        "runner_id":runner,"ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"role":"direct","prompt":"Work","profile":ExecutionProfile::default()}
    })).unwrap();
    let control = Arc::new(Mutex::new(StreamControl {
        stream_id: command.stream_id,
        request_id: RequestId::new(),
        command_id: Some(command.id),
        action: ControlAction::Pause,
        state: PauseState::InterruptUnverified,
        summary: "Waiting".into(),
        previous_status: StreamState::Running,
        proof: None,
        retry: None,
    }));
    let read = control.clone();
    let write = control.clone();
    let id = command.session_id();
    let session = json!({"data":{"id":id,"metadata":{"factory_command":command.id},
        "location":{"directory":path},"outcome":"succeeded"}});
    let ack = command.clone();
    let result = command.clone();
    let app = Router::new()
        .route(
            "/api/info",
            get(|| async { Json(json!({"version":factory_opencode::distribution::VERSION})) }),
        )
        .route(
            "/api/session/active",
            get(|| async { Json(json!({"data":{}})) }),
        )
        .route(
            &format!("/api/session/{id}"),
            get(move || {
                let session = session.clone();
                async move { Json(session) }
            }),
        )
        .route(
            &format!("/api/session/{id}/inbox"),
            get(|| async { Json(json!({"data":[]})) }),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/control",
            get(move || {
                let current = read.lock().unwrap().clone();
                async move { Json(current) }
            })
            .post(move |Json(report): Json<ReportControl>| {
                let mut current = write.lock().unwrap();
                assert_eq!(report.control_request, current.request_id);
                assert_eq!(report.state, PauseState::SessionInterrupted);
                current.state = report.state;
                let reply = current.clone();
                async move { Json(reply) }
            }),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/ack",
            axum::routing::post(move || {
                let ack = ack.clone();
                async move { Json(ack) }
            }),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/termination",
            get(|| async { Json(None::<RuntimeTermination>) }),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/compaction",
            get(|| async { Json(None::<Compaction>) }),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/result",
            axum::routing::post(move |Json(body): Json<CommandResult>| {
                assert_eq!(
                    control.lock().unwrap().state,
                    PauseState::SessionInterrupted
                );
                let mut terminal = result.clone();
                terminal.state = CommandState::Failed;
                terminal.result = Some(body.result);
                async move { Json(terminal) }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--server",
        &url,
    ]);
    let registration = temp.path().join("registration.json");
    std::fs::write(
        &registration,
        json!({"url":url,"password":"test"}).to_string(),
    )
    .unwrap();
    args.opencode_registration = Some(registration);
    let file = temp.path().join("journal");
    let journal = Journal::open(&file, &url, runner).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.recovery_required = false;
    record.agent = Some(
        serde_json::from_value(
            json!({"workspace":{"path":path,"branch":"chat-existing-checkout",
        "base_commit":""},"endpoint":url,"session_attempted":true,"prompt_attempted":true}),
        )
        .unwrap(),
    );
    journal.save(&record).unwrap();
    journal.begin_chat_checkout(&record).unwrap();
    drop(journal);
    let journal = Journal::open(&file, &url, runner).unwrap();
    let client = FactoryClient::new(&url, "test-command-control-token-at-least-32").unwrap();
    let reg = RegistrationId::new();
    crate::process_command(
        &client,
        &journal,
        &args,
        reg,
        &crate::health::Health::default(),
        &crate::startup::Readiness::default(),
        &mut Default::default(),
        command.clone(),
    )
    .await
    .unwrap();
    let saved = journal.record(command.id).unwrap().unwrap();
    assert!(saved.reported);
    assert_eq!(saved.command.state, CommandState::Failed);
    assert!(
        matches!(saved.result,Some(CommandOutput::Agent{agent}) if agent.phase==AgentPhase::Interrupted)
    );
    let lock = git::lock(path).unwrap();
    assert!(
        !crate::journal::chat_sync::checkout_turns(&file, path, &lock, false)
            .unwrap()
            .active
    );
    assert!(!factory_platform::checkout_claims::active(&lock).unwrap());
    server.abort();
}
#[test]
fn terminal_ack_confirms_server_state_without_discarding_an_existing_local_result() {
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    }))
    .unwrap();
    let local = CommandOutput::Agent {
        agent: AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase: AgentPhase::Succeeded,
            summary: "Retained local work".into(),
        },
    };
    let mut record: Record =
        serde_json::from_value(json!({"command":command,"ack_request":RequestId::new(),
        "result_request":RequestId::new(),"result":local,"reported":false}))
        .unwrap();
    assert!(!terminal_ack(&mut record, &command));
    let mut completed = command;
    completed.state = CommandState::Failed;
    completed.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: completed.session_id(),
            message_id: agent_message_id(completed.id),
            phase: AgentPhase::Failed,
            summary: "Command closed by Factory".into(),
        },
    });
    assert!(terminal_ack(&mut record, &completed));
    assert_eq!(record.result, Some(local));
    assert_eq!(record.command.result, completed.result);
    assert!(record.reported);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pausing_git_only_merger_is_held_without_start_publication_or_native_requests() {
    let temp = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let source = CommandId::new();
    let command:RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"role":"merger","prompt":format!("{DIRECT_MERGE_PREFIX}{source}"),"profile":ExecutionProfile::default()}
    })).unwrap();
    assert!(crate::publication::is_approved_publication(&command));
    let control = StreamControl {
        stream_id: command.stream_id,
        request_id: RequestId::new(),
        command_id: Some(command.id),
        action: ControlAction::Pause,
        state: PauseState::Requested,
        summary: "Stop requested".into(),
        previous_status: StreamState::Running,
        proof: None,
        retry: None,
    };
    let received = Arc::new(Mutex::new(Vec::new()));
    let reports = received.clone();
    let served_control = control.clone();
    let acknowledged = command.clone();
    // All other routes deliberately return 404: reconciliation must neither
    // authorize a model start nor submit an integration or touch OpenCode.
    let app = Router::new()
        .route(
            "/v1/runners/{runner}/commands/{id}/control",
            get(move || {
                let control = served_control.clone();
                async move { Json(Some(control)) }
            })
            .post(move |Json(report): Json<ReportControl>| {
                let reports = reports.clone();
                let mut control = control.clone();
                async move {
                    control.state = report.state;
                    reports.lock().unwrap().push(report);
                    Json(control)
                }
            }),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/ack",
            axum::routing::post(move || {
                let command = acknowledged.clone();
                async move { Json(command) }
            }),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/termination",
            get(|| async { Json(None::<RuntimeTermination>) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--server",
        &endpoint,
    ]);
    let path = temp.path().join("journal");
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    // This is an existing admitted journal entry, not an accepted command
    // recovered onto a machine which never received it.
    record.recovery_required = false;
    let factory = FactoryClient::new(&endpoint, "test-command-control-token-at-least-32").unwrap();
    for result in [
        None,
        Some(CommandOutput::Agent {
            agent: AgentProgress {
                session_id: command.session_id(),
                message_id: agent_message_id(command.id),
                phase: AgentPhase::Succeeded,
                summary: "Locally saved result".into(),
            },
        }),
    ] {
        record.result = result.clone();
        journal.save(&record).unwrap();
        if result.is_some() {
            deliver_retained(
                &factory,
                &journal,
                record.clone(),
                &args,
                RegistrationId::new(),
            )
            .await
            .unwrap();
        } else {
            assert_eq!(
                crate::process_command(
                    &factory,
                    &journal,
                    &args,
                    RegistrationId::new(),
                    &crate::health::Health::default(),
                    &crate::startup::Readiness::default(),
                    &mut Default::default(),
                    command.clone()
                )
                .await
                .unwrap(),
                crate::dispatch::PassState::Waiting
            );
        }
        record = journal.record(command.id).unwrap().unwrap();
        assert_eq!(
            record.result, result,
            "A pause must not discard a pending result"
        );
        assert!(record.agent.is_none());
        assert!(!record.reported);
    }
    assert_eq!(received.lock().unwrap().len(), 2);
    for report in received.lock().unwrap().iter() {
        assert_eq!(report.state, PauseState::HeldBeforeExecution);
        assert!(report.proof.is_none());
    }
    drop(journal);
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    assert!(journal
        .record(command.id)
        .unwrap()
        .unwrap()
        .result
        .is_some());
    server.abort();
}
