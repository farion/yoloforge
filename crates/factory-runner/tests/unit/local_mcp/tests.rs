use super::*;
use axum::{extract::Request, response::IntoResponse, Json, Router};
use factory_core::{CommandId, RunnerId, StreamId};
use serde_json::json;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    Arc,
};

async fn configure(
    client: &OpenCodeClient,
    directory: &str,
    factory: Option<(&FactoryClient, RegistrationId)>,
    command: &RunnerCommand,
) -> Result<Vec<crate::lifecycle::Task<()>>> {
    let spec = command.agent_spec.as_ref().unwrap();
    let mut tasks = configure_remote(client, directory, factory, command, spec);
    tasks.extend(configure_local(client, directory, command, spec));
    Ok(tasks)
}

#[tokio::test]
async fn remote_cleanup_follows_pending_registration_without_holding_other_commands() {
    let (release, wait) = tokio::sync::oneshot::channel();
    let writes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let first = writes.clone();
    let name = CommandId::new().to_string();
    let put = remote_write(name.clone(), move |_| async move {
        wait.await.unwrap();
        first.lock().unwrap().push("put");
    });
    let last = writes.clone();
    let delete = remote_write(name, move |_| async move {
        last.lock().unwrap().push("delete");
    });
    let other = remote_write(CommandId::new().to_string(), |_| async {});
    tokio::time::timeout(Duration::from_secs(2), other)
        .await
        .unwrap()
        .unwrap();
    assert!(writes.lock().unwrap().is_empty());
    release.send(()).unwrap();
    delete.await.unwrap();
    put.await.unwrap();
    assert_eq!(*writes.lock().unwrap(), ["put", "delete"]);
}

#[test]
fn optional_mcp_runtime_grants_skip_unsupported_denied_and_invalid_entries_individually() {
    let runner = RunnerId::new();
    let mut spec: AgentSpec = serde_json::from_value(json!({
        "role":factory_protocol::directs::ROLE,"prompt":"hello","profile":factory_core::ExecutionProfile::default(),
        "local_mcps":[
            {"id":"allowed","name":"Allowed","command":["test"],"all_runners":true,"runners":[]},
            {"id":"denied","name":"Denied","command":["test"],"all_runners":false,"runners":[]},
            {"id":"invalid/id","name":"Old entry","command":["test"],"all_runners":true,"runners":[]}
        ],
        "remote_mcps":[{"id":"remote","name":"Remote","revision":1},
            {"id":"invalid/id","name":"Old remote","revision":1}]
    })).unwrap();
    let id = Some(CommandId::new());
    let expected = vec![
        name(&spec.local_mcps[0]).unwrap(),
        remote_name(&spec.remote_mcps[0], id).unwrap(),
    ];
    assert_eq!(runtime_names(&spec, runner, true, false, id), expected);
    let other = runtime_names(&spec, runner, true, false, Some(CommandId::new()));
    assert_eq!(other[0], expected[0]);
    assert_ne!(other[1], expected[1]);
    assert_eq!(
        runtime_names(&spec, runner, true, false, None)[1],
        "yfr-remote-1"
    );
    assert!(
        runtime_names(&spec, runner, false, false, id).is_empty(),
        "Native OpenCode skips Factory MCPs"
    );
    assert!(
        runtime_names(&spec, runner, true, true, id).is_empty(),
        "Unsupported containment skips MCPs"
    );
    spec.read_only = true;
    assert!(
        runtime_names(&spec, runner, true, false, id).is_empty(),
        "Skipping tools cannot broaden access"
    );
}

#[tokio::test]
async fn slow_local_and_remote_registration_does_not_delay_prompt() {
    let runner = RunnerId::new();
    let id = CommandId::new();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
        "kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"profile":{"provider_id":"test","model_id":"test","toolchain":"","start_command":"","test_command":""},
            "prompt":"test","remote_mcps":[{"id":"github","name":"GitHub","revision":2}],
            "local_mcps":[{"id":"local","name":"Local","command":["missing-program"],
                "all_runners":true,"runners":[]}]}
    })).unwrap();
    let local = name(&command.agent_spec.as_ref().unwrap().local_mcps[0]).unwrap();
    let name = remote_name(
        &command.agent_spec.as_ref().unwrap().remote_mcps[0],
        Some(id),
    )
    .unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let connections = Arc::new(AtomicUsize::new(0));
    let submitted = Arc::new(AtomicBool::new(false));
    let (release, waiting) = tokio::sync::watch::channel(false);
    let app = Router::new().fallback({
        let (name, reads, connections, submitted) = (name.clone(), reads.clone(), connections.clone(), submitted.clone());
        move |request: Request| {
            let (name, reads, connections, submitted) = (name.clone(), reads.clone(), connections.clone(), submitted.clone());
            let local = local.clone();
            let mut waiting = waiting.clone();
            async move {
                match request.uri().path() {
                    "/api/mcp" => {
                        reads.fetch_add(1, SeqCst);
                        // A readiness check would hang instead of submitting.
                        std::future::pending::<axum::response::Response>().await
                    }
                    path if path.ends_with("/mcp/github") => {
                        // Even the Factory lease can be slow or unavailable.
                        waiting.wait_for(|released| *released).await.unwrap();
                        Json(json!({
                            "path":format!("/mcp-runtime/{runner}/{id}/github"),"token":"a".repeat(64)
                        })).into_response()
                    }
                    path if path == format!("/api/experimental/mcp/{name}")
                        || path == format!("/api/experimental/mcp/{local}") => {
                        connections.fetch_add(1, SeqCst);
                        // Unlike a status read, the registration request
                        // itself can wait on OpenCode's MCP handshake.
                        waiting.wait_for(|released| *released).await.unwrap();
                        axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response()
                    }
                    "/api/session/ses_test/prompt" => {
                        submitted.store(true, SeqCst);
                        Json(json!({"data":{"id":"msg_test","payload":{"text":"test"}}})).into_response()
                    }
                    _ => axum::http::StatusCode::NOT_FOUND.into_response(),
                }
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url.clone(), "test".into()).unwrap();
    let factory = FactoryClient::new(&url, &"a".repeat(32)).unwrap();
    let tasks = tokio::time::timeout(Duration::from_secs(2), async {
        let tasks = configure(
            &client,
            "C:/prepared",
            Some((&factory, RegistrationId::new())),
            &command,
        )
        .await
        .unwrap();
        client.prompt("ses_test", "msg_test", "test").await.unwrap();
        tasks
    })
    .await
    .unwrap();
    assert!(submitted.load(SeqCst));
    release.send(true).unwrap();
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(connections.load(SeqCst), 2);
    assert_eq!(reads.load(SeqCst), 0);
    assert!(submitted.load(SeqCst));
    server.abort();
}

#[tokio::test]
async fn denied_and_failed_remote_leases_never_block_prompt_delivery() {
    for status in [401, 403, 404, 429, 503] {
        let leases = Arc::new(AtomicUsize::new(0));
        let prompts = Arc::new(AtomicUsize::new(0));
        let app = Router::new().fallback({
            let (leases, prompts) = (leases.clone(), prompts.clone());
            move |request: Request| {
                let (leases, prompts) = (leases.clone(), prompts.clone());
                async move {
                    if request.uri().path().ends_with("/mcp/github") {
                        leases.fetch_add(1, SeqCst);
                        return axum::http::StatusCode::from_u16(status)
                            .unwrap()
                            .into_response();
                    }
                    if request.uri().path().ends_with("/prompt") {
                        prompts.fetch_add(1, SeqCst);
                        return Json(json!({"data":{"id":"msg_test","payload":{"text":"test"}}}))
                            .into_response();
                    }
                    panic!("Denied MCP must never be connected: {}", request.uri());
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = OpenCodeClient::from_credentials(url.clone(), "test".into()).unwrap();
        let factory = FactoryClient::new(&url, &"a".repeat(32)).unwrap();
        let command: RunnerCommand = serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"profile":{"provider_id":"test","model_id":"test","toolchain":"","start_command":"","test_command":""},
                "prompt":"test","remote_mcps":[{"id":"github","name":"GitHub","revision":1}]}
        })).unwrap();
        let tasks = configure(
            &client,
            "/prepared",
            Some((&factory, RegistrationId::new())),
            &command,
        )
        .await
        .unwrap();
        client.prompt("ses_test", "msg_test", "test").await.unwrap();
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(
            prompts.load(SeqCst),
            1,
            "HTTP {status} must not withhold the message"
        );
        assert_eq!(
            leases.load(SeqCst),
            1,
            "Failed optional MCP has no retry loop"
        );
        server.abort();
    }
}

#[tokio::test]
async fn only_selected_mcps_are_registered_and_remote_access_is_revalidated() {
    let reads = Arc::new(AtomicUsize::new(0));
    let leases = Arc::new(AtomicUsize::new(0));
    let allowed = Arc::new(AtomicBool::new(true));
    let runner = RunnerId::new();
    let id = CommandId::new();
    let mut command: RunnerCommand = serde_json::from_value(json!({
        "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
        "kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"profile":{"provider_id":"test","model_id":"test","toolchain":"","start_command":"","test_command":""},"prompt":"test",
            "remote_mcps":[{"id":"github","name":"GitHub","revision":1}]}
    })).unwrap();
    let local = LocalMcp {
        id: "local".into(),
        name: "Local".into(),
        // Even a missing executable is OpenCode's connection error, not
        // a reason for the Runner to withhold the prompt.
        command: vec!["/missing/mcp-program".into()],
        runners: vec![runner],
        all_runners: false,
        excluded_runners: Vec::new(),
    };
    let local_name = name(&local).unwrap();
    let remote_name = remote_name(
        &command.agent_spec.as_ref().unwrap().remote_mcps[0],
        Some(id),
    )
    .unwrap();
    command.agent_spec.as_mut().unwrap().local_mcps.push(local);
    let connections = Arc::new(AtomicUsize::new(0));
    let app = Router::new().fallback({
        let (reads, leases, allowed, connections) = (reads.clone(), leases.clone(), allowed.clone(), connections.clone());
        move |request: Request| {
            let (reads, leases, allowed, connections, local, remote) =
                (reads.clone(), leases.clone(), allowed.clone(), connections.clone(), local_name.clone(), remote_name.clone());
            async move {
                match request.uri().path() {
                    "/api/mcp" => {
                        reads.fetch_add(1, SeqCst);
                        assert!(request.uri().query().unwrap_or_default().contains("prepared"));
                        axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response()
                    }
                    path if path.ends_with("/mcp/github") => {
                        leases.fetch_add(1, SeqCst);
                        if allowed.load(SeqCst) {
                            Json(json!({"path":format!("/mcp-runtime/{runner}/{id}/github"),"token":"a".repeat(64)})).into_response()
                        } else { axum::http::StatusCode::FORBIDDEN.into_response() }
                    }
                    path if path == format!("/api/experimental/mcp/{local}")
                        || path == format!("/api/experimental/mcp/{remote}") => {
                        assert_eq!(request.method(), axum::http::Method::PUT);
                        assert!(request.uri().query().unwrap_or_default().contains("prepared"));
                        connections.fetch_add(1, SeqCst);
                        axum::http::StatusCode::NO_CONTENT.into_response()
                    }
                    _ => axum::http::StatusCode::NOT_FOUND.into_response(),
                }
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url.clone(), "test".into()).unwrap();
    let factory = FactoryClient::new(&url, &"a".repeat(32)).unwrap();
    let registration = RegistrationId::new();
    let tasks = configure(
        &client,
        "/prepared",
        Some((&factory, registration)),
        &command,
    )
    .await
    .unwrap();
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(
        connections.load(SeqCst),
        2,
        "only the selected local and remote MCP"
    );
    assert_eq!(reads.load(SeqCst), 0);
    assert_eq!(leases.load(SeqCst), 1);
    allowed.store(false, SeqCst);
    let tasks = configure(
        &client,
        "/prepared",
        Some((&factory, registration)),
        &command,
    )
    .await
    .unwrap();
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(reads.load(SeqCst), 0);
    assert_eq!(leases.load(SeqCst), 2);
    assert_eq!(
        connections.load(SeqCst),
        3,
        "denied remote MCP does not prevent the local MCP"
    );
    command.agent_spec.as_mut().unwrap().local_mcps.clear();
    command.agent_spec.as_mut().unwrap().remote_mcps.clear();
    configure(&client, "/prepared", None, &command)
        .await
        .unwrap();
    assert_eq!(
        connections.load(SeqCst),
        3,
        "empty selection configures no MCPs"
    );
    assert_eq!(leases.load(SeqCst), 2);
    server.abort();
}
