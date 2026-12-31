use super::*;

#[test]
fn stateless_factory_merger_only_grants_exact_git_commands_for_pinned_inputs() {
    let base = "a".repeat(40);
    let source = "b".repeat(64);
    let policy = super::merger_permissions(&[&base, &source]).unwrap();
    let rules = policy.as_array().unwrap();
    assert_eq!(
        rules[0],
        serde_json::json!({"action":"*","resource":"*","effect":"deny"})
    );
    let mut shell = Vec::new();
    for rule in &rules[1..] {
        assert_eq!(rule["effect"], "allow");
        match rule["action"].as_str().unwrap() {
            "shell" => shell.push(rule["resource"].as_str().unwrap()),
            "read" | "glob" | "grep" | "edit" | "write" | "patch" | "apply_patch" => (),
            other => panic!("Unexpected Merger capability: {other}"),
        }
    }
    for command in &shell {
        assert!(command.starts_with("git "));
        assert!(command
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b' ')));
    }
    for oid in [&base, &source] {
        assert!(shell.contains(&format!("git merge --no-edit {oid}").as_str()));
    }
    assert!(shell.contains(&"git add -u") && shell.contains(&"git commit --no-edit"));
    for forbidden in [
        "sh .factory/validate.sh",
        "python3 -m unittest",
        "git push",
        "git status --short && python3 test.py",
        "git merge --no-edit HEAD",
    ] {
        assert!(!shell.contains(&forbidden));
    }
    assert!(super::merger_permissions(&["*"]).is_err());
}

#[test]
fn orchestrator_first_start_creates_its_owned_directory_hierarchy_and_preserves_it() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("factory-control").join("model-profile");
    let (plugin, grants) = super::orchestrator_directories(&directory).unwrap();
    for path in [
        directory.parent().unwrap(),
        directory.as_path(),
        plugin.as_path(),
        grants.as_path(),
    ] {
        assert!(path.is_dir());
        factory_platform::ensure_private(path).unwrap();
    }
    std::fs::write(grants.join("retained.json"), "original grant").unwrap();
    assert_eq!(
        super::orchestrator_directories(&directory).unwrap(),
        (plugin, grants.clone())
    );
    assert_eq!(
        std::fs::read_to_string(grants.join("retained.json")).unwrap(),
        "original grant"
    );
}

#[tokio::test]
async fn orchestrator_resumes_accepted_input_without_replaying_or_interrupting_work() {
    use axum::{
        extract::State,
        http::{Method, StatusCode, Uri},
        response::IntoResponse,
        Json, Router,
    };
    use factory_opencode::InteractiveTurn;
    use serde_json::{json, Value};
    use std::sync::Mutex;
    struct Native {
        inbox: Option<Value>,
        active: bool,
        delivered: bool,
        question: Option<&'static str>,
        failed_read: Option<&'static str>,
        lose_receipt: bool,
        wakes: usize,
    }
    async fn native(
        State(state): State<Arc<Mutex<Native>>>,
        method: Method,
        uri: Uri,
        body: axum::body::Bytes,
    ) -> axum::response::Response {
        let mut state = state.lock().unwrap();
        let path = uri.path();
        if method == Method::GET {
            if state
                .failed_read
                .is_some_and(|suffix| path.ends_with(suffix))
            {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            let data = match path {
                "/api/session/ses_orchestrator/inbox" => {
                    json!(state.inbox.iter().collect::<Vec<_>>())
                }
                "/api/session/active" => {
                    if state.active {
                        json!({"ses_orchestrator":{}})
                    } else {
                        json!({})
                    }
                }
                "/api/session/ses_orchestrator/form"
                | "/api/session/ses_orchestrator/permission" => {
                    if state.question.is_some_and(|kind| path.ends_with(kind)) {
                        json!([{"id":"waiting"}])
                    } else {
                        json!([])
                    }
                }
                "/api/session/ses_orchestrator/message/msg_orchestrator" => {
                    if !state.delivered {
                        return StatusCode::NOT_FOUND.into_response();
                    }
                    json!({"id":"msg_orchestrator","type":"user","text":"evaluate intent","time":{"created":100}})
                }
                "/api/session/ses_orchestrator/message" => json!([]),
                "/api/session/ses_orchestrator" => json!({"id":"ses_orchestrator",
                    "time":{"busy":110,"idle":if state.active {0} else {200}},
                    "outcome":if state.delivered && !state.active {Some("succeeded")} else {None}}),
                _ => panic!("Unexpected native read: {path}"),
            };
            return Json(json!({"data":data})).into_response();
        }
        assert!(
            !state.active && state.question.is_none(),
            "Never interrupt active work or skip user input"
        );
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["delivery"], "steer");
        let item = state
            .inbox
            .take()
            .expect("Wake only an existing native input");
        assert_eq!(item["id"], "msg_orchestrator");
        if method == Method::POST {
            assert_eq!(path, "/api/session/ses_orchestrator/prompt");
            assert_eq!(body["id"], item["id"]);
            assert_eq!(body["text"], item["payload"]["text"]);
            assert_eq!(body["resume"], true);
            assert_eq!(
                item["delivery"], "steer",
                "Same-mode recovery uses native ID deduplication"
            );
        } else {
            assert_eq!(method, Method::PATCH);
            assert_eq!(path, "/api/session/ses_orchestrator/inbox/msg_orchestrator");
            assert_eq!(item["delivery"], "queue");
        }
        state.wakes += 1;
        state.delivered = true;
        state.active = true;
        if state.lose_receipt {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        if method == Method::PATCH {
            return StatusCode::NO_CONTENT.into_response();
        }
        Json(json!({"data":item})).into_response()
    }
    for delivery in ["steer", "queue"] {
        for scenario in [
            "idle",
            "active",
            "form",
            "permission",
            "foreign",
            "inbox_failed",
            "active_failed",
            "lost_receipt",
        ] {
            let state = Arc::new(Mutex::new(Native {
                inbox: Some(
                    json!({"id":if scenario=="foreign" {"msg_other"} else {"msg_orchestrator"},
                    "type":"user","delivery":delivery,"payload":{"text":"evaluate intent"}}),
                ),
                active: scenario == "active",
                delivered: false,
                question: match scenario {
                    "form" => Some("form"),
                    "permission" => Some("permission"),
                    _ => None,
                },
                failed_read: match scenario {
                    "inbox_failed" => Some("/inbox"),
                    "active_failed" => Some("/active"),
                    _ => None,
                },
                lose_receipt: scenario == "lost_receipt",
                wakes: 0,
            }));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let client = OpenCodeClient::from_credentials(url.clone(), "test".into()).unwrap();
            let app = Router::new().fallback(native).with_state(state.clone());
            let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let result =
                super::orchestrator_turn(&client, "ses_orchestrator", "msg_orchestrator").await;
            let blocked = matches!(
                scenario,
                "active" | "form" | "permission" | "foreign" | "inbox_failed" | "active_failed"
            );
            assert_eq!(
                state.lock().unwrap().wakes,
                usize::from(!blocked),
                "{delivery}: {scenario}"
            );
            match scenario {
                "inbox_failed" | "active_failed" | "lost_receipt" => {
                    assert!(result.is_err(), "{scenario}")
                }
                "active" => assert_eq!(result.unwrap(), InteractiveTurn::Delivering),
                "form" | "permission" => assert_eq!(result.unwrap(), InteractiveTurn::NeedsInput),
                "foreign" => assert_eq!(result.unwrap(), InteractiveTurn::Recovering),
                _ => assert_eq!(result.unwrap(), InteractiveTurn::Working),
            }
            if scenario != "foreign" {
                {
                    let mut state = state.lock().unwrap();
                    if blocked {
                        state.active = false;
                    }
                    state.question = None;
                    state.failed_read = None;
                    state.lose_receipt = false;
                }
                // A fresh worker/client retains the exact accepted input.
                let client = OpenCodeClient::from_credentials(url, "test".into()).unwrap();
                for _ in 0..2 {
                    assert_eq!(
                        super::orchestrator_turn(&client, "ses_orchestrator", "msg_orchestrator")
                            .await
                            .unwrap(),
                        InteractiveTurn::Working,
                        "{delivery}: {scenario}"
                    );
                    assert_eq!(state.lock().unwrap().wakes, 1, "Only one turn may start");
                }
                state.lock().unwrap().active = false;
                assert_eq!(
                    super::orchestrator_turn(&client, "ses_orchestrator", "msg_orchestrator")
                        .await
                        .unwrap(),
                    InteractiveTurn::Succeeded
                );
                assert_eq!(
                    state.lock().unwrap().wakes,
                    1,
                    "Completed input is never replayed"
                );
            }
            server.abort();
        }
    }
}

#[test]
fn orchestrator_retains_model_answer_or_concrete_native_error_without_git() {
    let response = serde_json::json!([
        {"id":"prompt","type":"user","text":"name this"},
        {"id":"interim","type":"assistant","text":"interim"},
        {"id":"answer","type":"assistant","content":[{"type":"text","text":"{\"intent_title\":\"Factory Orchestrator\"}"}]},
        {"id":"idle","type":"idle","outcome":"succeeded"}
    ]);
    assert_eq!(
        super::orchestrator_result(response.as_array().unwrap(), true),
        "{\"intent_title\":\"Factory Orchestrator\"}"
    );
    let error = serde_json::json!([
        {"type":"idle","outcome":"failed","error":{"message":"Provider rejected the selected model"}}
    ]);
    assert_eq!(
        super::orchestrator_result(error.as_array().unwrap(), false),
        "Provider rejected the selected model"
    );
    assert_eq!(
        super::orchestrator_result(&[], true),
        "Orchestrator returned no answer"
    );
    assert_eq!(
        super::orchestrator_result(&[], false),
        "Factory-Orchestrator: OpenCode-Ausführung fehlgeschlagen."
    );
}

#[test]
fn storage_and_contract_errors_are_not_reported_as_connection_loss() {
    use factory_core::CommandKind;
    let internal = anyhow::anyhow!("tickets_status_check rejected integration_agent_merge")
        .context("Merger receipt");
    assert_eq!(
        super::execution_failure_blocker(&internal, CommandKind::RunAgent, false),
        "internal_failure"
    );
    let observation: anyhow::Error =
        factory_opencode::ObservationReadFailed("connection refused".into()).into();
    assert_eq!(
        super::execution_failure_blocker(&observation, CommandKind::RunAgent, false),
        "opencode_unavailable"
    );
    assert_eq!(
        super::execution_failure_blocker(&internal, CommandKind::PrepareWorkspace, false),
        "workspace_failed"
    );
    assert_eq!(
        super::execution_failure_blocker(&internal, CommandKind::RunAgent, true),
        "claude_agent_unconfigured"
    );
}

#[test]
fn archive_batches_keep_full_live_tail_and_the_added_prompt_within_message_limit() {
    let messages = (0..17)
        .map(|id| serde_json::json!({"id":format!("msg_{id}"),"text":"native"}))
        .collect::<Vec<_>>();
    let batches = super::archive_batches(
        "ses_integrator",
        46,
        1,
        messages.clone(),
        true,
        8 * 1024 * 1024,
    )
    .unwrap();
    assert_eq!(
        batches.iter().map(|b| b.messages.len()).collect::<Vec<_>>(),
        vec![16, 1]
    );
    assert_eq!(
        batches.iter().map(|b| b.revision).collect::<Vec<_>>(),
        vec![47, 48]
    );
    assert!(!batches[0].final_scan_complete);
    assert!(batches[1].final_scan_complete);
    assert_eq!(
        batches
            .into_iter()
            .flat_map(|b| b.messages)
            .collect::<Vec<_>>(),
        messages
    );
}

#[test]
fn archive_batches_bound_encoded_bytes_without_dropping_or_truncating_native_messages() {
    let messages = (0..5)
        .map(|id| serde_json::json!({"id":id,"text":"ä\\\"\n".repeat(12)}))
        .collect::<Vec<_>>();
    let batches =
        super::archive_batches("ses_integrator", 9, 1, messages.clone(), false, 400).unwrap();
    assert!(batches.len() > 1);
    for batch in &batches {
        assert!(serde_json::to_vec(batch).unwrap().len() <= 400);
        assert!(!batch.final_scan_complete);
    }
    assert_eq!(
        batches
            .into_iter()
            .flat_map(|b| b.messages)
            .collect::<Vec<_>>(),
        messages
    );
    let too_large = serde_json::json!({"id":"large","text":"x".repeat(500)});
    assert!(super::archive_batches("ses_integrator", 0, 1, vec![too_large], false, 400).is_err());
}

#[test]
fn archive_batches_empty_final_page_still_acknowledges_completion() {
    let batches = super::archive_batches("ses_integrator", 46, 1, vec![], true, 400).unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].revision, 47);
    assert!(batches[0].messages.is_empty());
    assert!(batches[0].final_scan_complete);
}

#[tokio::test]
async fn native_archive_keeps_prompt_before_answer_even_outside_the_live_page() {
    use super::*;
    use axum::{routing::get, Json, Router};
    use serde_json::json;
    use std::sync::atomic::AtomicUsize;
    let prompt = json!({"id":"msg_current","type":"user","text":"Bitte ändern",
        "metadata":{"factory_files":["native-attachment"]},"time":{"created":1}});
    let native = prompt.clone();
    let reads = Arc::new(AtomicUsize::new(0));
    let observed = reads.clone();
    let router = Router::new().route(
        "/api/session/ses_engineer/message/msg_current",
        get(move || {
            let native = native.clone();
            observed.fetch_add(1, Ordering::SeqCst);
            async move { Json(json!({"data":native})) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(
        format!("http://{}", listener.local_addr().unwrap()),
        "test".into(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let answer = json!({"id":"reply","type":"assistant","finish":"stop","model":{"id":"gpt-6.1-sol"},
        "time":{"created":2,"completed":3},"content":[{"type":"text","text":"Geändert"}]});
    let mut tail = vec![answer.clone()];
    include_live_prompt(&client, "ses_engineer", "msg_current", &mut tail)
        .await
        .unwrap();
    assert_eq!(
        tail,
        vec![prompt, answer],
        "Preserve the exact native messages and completion metadata"
    );
    include_live_prompt(&client, "ses_engineer", "msg_current", &mut tail)
        .await
        .unwrap();
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "Do not reread or duplicate a prompt already present"
    );
    let batches = archive_batches("ses_engineer", 7, 100, tail.clone(), false, 8192).unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].messages, tail);
    assert!(!batches[0].final_scan_complete);
    server.abort();
}

#[test]
fn factory_agents_and_tools_are_published_as_explicit_private_location_configuration() {
    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path().join("factory-merger/project/repository");
    let private = temp.path().join("runtime/config");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir(private.parent().unwrap()).unwrap();
    factory_platform::private_dir(&private).unwrap();
    std::fs::write(workspace.join("opencode.json"), "user configuration").unwrap();
    let config = serde_json::json!({"plugins":["/private/factory-tools"],
        "agents":{"build":{"mode":"primary","system":"test build configuration"}}});
    super::write_location_config(&private, &workspace, &config).unwrap();
    let file =
        factory_opencode::isolated_runtime::location_config_file(&private, &workspace).unwrap();
    let loaded: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(loaded, config);
    assert_eq!(loaded["agents"]["build"]["mode"], "primary");
    assert_eq!(loaded["plugins"][0], "/private/factory-tools");
    assert_eq!(
        std::fs::read_to_string(workspace.join("opencode.json")).unwrap(),
        "user configuration"
    );
    assert!(!workspace.parent().unwrap().join("opencode.json").exists());
    let modified = std::fs::metadata(&file).unwrap().modified().unwrap();
    super::write_location_config(&private, &workspace, &config).unwrap();
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        modified,
        "Polling must not continuously reload unchanged configuration"
    );
}
