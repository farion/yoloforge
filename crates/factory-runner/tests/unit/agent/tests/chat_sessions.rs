#[tokio::test(flavor = "multi_thread")]
async fn chat_directory_errors_are_terminal_before_native_startup_for_new_and_accepted_prompts() {
    use clap::Parser;
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let missing = dir.path().join("missing-project");
    let root = dir.path().join("runner root");
    let journal = Journal::open(&dir.path().join("journal"), "http://127.0.0.1:1", runner).unwrap();
    // No service registration: the directory failure must not be hidden
    // behind OpenCode readiness, Factory preparation or a retry loop.
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        root.to_str().unwrap(),
    ])
    .unwrap();
    for state in ["pending", "accepted"] {
        let command: RunnerCommand = serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":state,"created_unix_ms":1,
            "workspace_spec":{"project_id":ProjectId::new(),"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,
                "base_branch":"main","setup":{"runner_id":runner,"repository_source":"",
                    "repository_path":missing,"service_registration":""}},
            "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"hello","profile":ExecutionProfile::default()}
        })).unwrap();
        let mut record = journal.receive(command).unwrap();
        let failed = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(failed.phase, AgentPhase::Failed);
        assert!(
            failed.summary.contains("Runner-Projektrepository fehlt"),
            "Report the missing Runner repository, not a personal path prerequisite"
        );
        assert!(
            record.agent.is_none(),
            "No session or prompt may have been attempted"
        );
        assert!(!missing.exists(), "Never create a replacement checkout");
        assert!(!crate::workspace::has_plan(&journal, &record.command).unwrap());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn new_chat_resolves_runner_main_and_delivers_without_intent_preparation_or_factory_metadata()
{
    use clap::Parser;
    use std::sync::Mutex;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("runner root");
    let runner = RunnerId::new();
    let project = ProjectId::new();
    let cache = crate::project_sync::repo(&root, project).unwrap();
    crate::project_sync::init(&cache, "").unwrap();
    let tree = crate::workspace::git(&cache, &["mktree"]).unwrap();
    let commit = crate::workspace::git_env(
        &cache,
        &["commit-tree", &tree, "-m", "fixture"],
        &[
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
        ],
    )
    .unwrap();
    crate::workspace::git(&cache, &["update-ref", "refs/heads/main", &commit]).unwrap();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
        "workspace_spec":{"project_id":project,"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,
            "base_branch":"main"},
        "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"hello",
            "profile":{"provider_id":"openai","model_id":"test","toolchain":"","start_command":"","test_command":""},
            "local_mcps":[{"id":"not-allowed","name":"Optional","command":["missing"],"all_runners":false,"runners":[]}],
            "remote_mcps":[{"id":"invalid/id","name":"Historical MCP","revision":1}]}
    })).unwrap();
    let session_id = command.session_id();
    let message_id = agent_message_id(command.id);
    let session = Arc::new(Mutex::new(None::<serde_json::Value>));
    let prompts = Arc::new(AtomicUsize::new(0));
    let unexpected = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new().fallback({
        let (session, prompts, unexpected) = (session.clone(), prompts.clone(), unexpected.clone());
        let (session_id, message_id) = (session_id.clone(), message_id.clone());
        move |request: Request| {
            let (session, prompts, unexpected) = (session.clone(), prompts.clone(), unexpected.clone());
            let (session_id, message_id) = (session_id.clone(), message_id.clone());
            async move {
                let path = request.uri().path().to_owned();
                if request.method() == axum::http::Method::POST {
                    let body = axum::body::to_bytes(request.into_body(), 16_384).await.unwrap();
                    let mut body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    if path == "/api/session" {
                        assert_eq!(body["id"], session_id);
                        assert_eq!(body["agent"], "build");
                        assert_eq!(body["metadata"]["factory_direct"], true);
                        assert!(body.get("system").is_none());
                        assert!(session.lock().unwrap().is_none(), "Exactly one new session");
                        assert!(!body["permissions"].as_array().unwrap().iter().any(|rule|
                            rule["action"] == "question" && rule["effect"] == "deny"));
                        body["outcome"] = json!("succeeded");
                        *session.lock().unwrap() = Some(body);
                        return Json(json!({"data":{"id":session_id}})).into_response();
                    }
                    assert_eq!(path, format!("/api/session/{session_id}/prompt"));
                    assert_eq!(body["id"], message_id, "Never send a synthetic Factory repair prompt");
                    assert_eq!(body["text"], "hello");
                    assert_eq!(prompts.fetch_add(1, Ordering::SeqCst), 0);
                    return Json(json!({"data":{"id":message_id,"payload":{"text":"hello"}}})).into_response();
                }
                if path == "/api/info" { return Json(json!({"version":factory_opencode::distribution::VERSION})).into_response(); }
                if path == "/api/session/active" {
                    // Another session remains busy throughout this test.
                    return Json(json!({"data":{"ses_unrelated_busy":{}}})).into_response();
                }
                if path == format!("/api/session/{session_id}") {
                    return match session.lock().unwrap().clone() {
                        Some(value) => Json(json!({"data":value})).into_response(),
                        None => axum::http::StatusCode::NOT_FOUND.into_response(),
                    };
                }
                if ["form", "permission", "inbox"].iter().any(|kind| path == format!("/api/session/{session_id}/{kind}")) {
                    return Json(json!({"data":[]})).into_response();
                }
                if path == format!("/api/session/{session_id}/message/{message_id}") {
                    return Json(json!({"data":{"id":message_id,"type":"user","text":"hello","time":{"created":10}}})).into_response();
                }
                if path == format!("/api/session/{session_id}/message") {
                    assert_eq!(request.uri().query(), Some("type=assistant&order=desc&limit=1"), "No full-history export");
                    return Json(json!({"data":[{"id":"msg_answer","type":"assistant","finish":"stop",
                        "time":{"created":20,"completed":21},"content":[{"type":"text","text":"Hello back"}]}]})).into_response();
                }
                unexpected.lock().unwrap().push(path);
                axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let registration = dir.path().join("native.json");
    std::fs::write(
        &registration,
        serde_json::to_vec(&json!({"url":endpoint,"password":"test"})).unwrap(),
    )
    .unwrap();
    let journal = Journal::open(&dir.path().join("journal"), "http://127.0.0.1:1", runner).unwrap();
    let mut record = journal.receive(command).unwrap();
    let main = crate::workspace::chat_workspace(&journal, &record.command, &root).unwrap();
    let checkout = std::path::Path::new(&main.path);
    std::fs::write(checkout.join("dirty.txt"), "existing changes").unwrap();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        root.to_str().unwrap(),
        "--opencode-registration",
        registration.to_str().unwrap(),
    ])
    .unwrap();
    let mut checked = None;
    let startup = crate::startup::Updates::default();
    let mut observed = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        for _ in 0..3 {
            observed.push(
                step_with_startup(&journal, &mut record, &args, None, &startup, &mut checked)
                    .await
                    .unwrap(),
            );
        }
    })
    .await
    .expect("A new Chat cannot wait for another session, Factory preparation or MCPs");
    assert_eq!(observed[0].summary, SESSION_CREATED_WITHOUT_PROMPT);
    assert_eq!(observed[1].phase, AgentPhase::Running);
    assert_eq!(observed[2].phase, AgentPhase::Succeeded);
    assert_eq!(observed[2].summary, "Hello back");
    assert_eq!(prompts.load(Ordering::SeqCst), 1);
    assert!(
        unexpected.lock().unwrap().is_empty(),
        "Only this session's native endpoints may be requested"
    );
    assert!(!crate::workspace::has_plan(&journal, &record.command).unwrap());
    assert!(record.checkpoint.is_none());
    assert_eq!(record.agent.as_ref().unwrap().workspace, main);
    assert_eq!(
        crate::workspace::git(checkout, &["rev-parse", "HEAD"]).unwrap(),
        commit
    );
    assert_eq!(
        std::fs::read_to_string(checkout.join("dirty.txt")).unwrap(),
        "existing changes"
    );
    server.abort();
}

#[test]
fn chat_tool_visibility_upgrade_keeps_explicit_server_authorization_and_native_user_denials() {
    let spec: AgentSpec = serde_json::from_value(json!({
        "role":factory_protocol::directs::ROLE,"prompt":"continue","profile":ExecutionProfile::default(),
        "continuation":{"root_command_id":CommandId::new(),"previous_command_id":CommandId::new()}
    })).unwrap();
    let legacy = json!([
        {"action":"skill","resource":"*","effect":"deny"},
        {"action":factory_protocol::directs::INTENT_APPROVAL,"resource":"*","effect":"ask"},
        {"action":factory_protocol::directs::PROPOSE_FINISH,"resource":"*","effect":"ask"}
    ]);
    let mut desired = legacy.clone();
    desired
        .as_array_mut()
        .unwrap()
        .splice(1..1, chat_analysis_permissions());
    assert!(legacy_chat_permissions(
        &spec,
        Some(&legacy),
        Some(&desired)
    ));
    let mut pre_admin = desired.clone();
    pre_admin.as_array_mut().unwrap().retain(|rule| {
        !factory_protocol::chat_admin::TOOLS
            .iter()
            .any(|name| rule["action"] == *name)
    });
    assert!(legacy_chat_permissions(
        &spec,
        Some(&pre_admin),
        Some(&desired)
    ));
    pre_admin
        .as_array_mut()
        .unwrap()
        .push(json!({"action":"factory_admin_manage","resource":"*","effect":"deny"}));
    assert!(!legacy_chat_permissions(
        &spec,
        Some(&pre_admin),
        Some(&desired)
    ));
    let mut custom = legacy.clone();
    custom
        .as_array_mut()
        .unwrap()
        .push(json!({"action":"factory_release_detail","resource":"*","effect":"deny"}));
    assert!(!legacy_chat_permissions(
        &spec,
        Some(&custom),
        Some(&desired)
    ));
    let rules = chat_analysis_permissions();
    for action in [
        "factory_release_detail",
        "factory_server_logs",
        "factory_runner_logs",
        "factory_list_runners",
        "factory_project_knowledge",
        "factory_read_value",
        "factory_admin_context",
        "factory_admin_manage",
    ] {
        assert!(rules
            .iter()
            .any(|rule| rule["action"] == action && rule["effect"] == "allow"));
    }
    for action in [
        "factory_*",
        "factory_start_release",
        "factory_intent_action",
        "factory_publish_github_release",
        "shell",
    ] {
        assert!(!rules.iter().any(|rule| rule["action"] == action));
    }
}

#[test]
fn existing_chat_question_permissions_upgrade_only_the_exact_generated_legacy_rules() {
    let mut spec: AgentSpec = serde_json::from_value(json!({
        "role":factory_protocol::directs::ROLE,"prompt":"continue","profile":ExecutionProfile::default(),
        "continuation":{"root_command_id":CommandId::new(),"previous_command_id":CommandId::new()}
    })).unwrap();
    let desired = json!([
        {"action":factory_protocol::directs::INTENT_APPROVAL,"resource":"*","effect":"ask"},
        {"action":factory_protocol::directs::PROPOSE_FINISH,"resource":"*","effect":"ask"}
    ]);
    let mut legacy = desired.clone();
    legacy.as_array_mut().unwrap().insert(
        0,
        json!({"action":"question","resource":"*","effect":"deny"}),
    );
    assert!(legacy_chat_permissions(
        &spec,
        Some(&legacy),
        Some(&desired)
    ));
    legacy
        .as_array_mut()
        .unwrap()
        .push(json!({"action":"shell","resource":"*","effect":"deny"}));
    assert!(
        !legacy_chat_permissions(&spec, Some(&legacy), Some(&desired)),
        "Do not replace native user permissions"
    );
    legacy.as_array_mut().unwrap().pop();
    spec.continuation = None;
    assert!(!legacy_chat_permissions(
        &spec,
        Some(&legacy),
        Some(&desired)
    ));
}
