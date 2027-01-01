#[tokio::test]
async fn remote_mcp_same_directory_isolates_commands_and_renews_only_on_registration_change() {
    let runner = RunnerId::new();
    let first = RegistrationId::new();
    let second = RegistrationId::new();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().fallback(move |request: Request| {
        let tx = tx.clone();
        async move {
            let path = request.uri().path().to_owned();
            if path.ends_with("/mcp/openart") {
                let id = path.split('/').nth(5).unwrap();
                let registration = request.headers()[factory_protocol::RUNNER_HEADER]
                    .to_str()
                    .unwrap();
                let token = if registration == first.to_string() {
                    "a"
                } else {
                    assert_eq!(registration, second.to_string());
                    "b"
                };
                return Json(json!({"path":format!("/mcp-runtime/{runner}/{id}/openart"),
                    "token":token.repeat(64)}))
                .into_response();
            }
            assert_eq!(request.method(), axum::http::Method::PUT);
            assert!(request.uri().query().unwrap().contains("shared"));
            let bytes = axum::body::to_bytes(request.into_body(), 8192)
                .await
                .unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            tx.send((path, body["config"].clone())).unwrap();
            axum::http::StatusCode::NO_CONTENT.into_response()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url.clone(), "test".into()).unwrap();
    let factory = FactoryClient::new(&url, &"a".repeat(32)).unwrap();
    let mut record: Record = serde_json::from_value(json!({
        "command":{"id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"prompt":"hello","profile":ExecutionProfile::default(),
                "remote_mcps":[{"id":"openart","name":"OpenArt","revision":3}]}},
        "ack_request":factory_core::RequestId::new(),"result_request":factory_core::RequestId::new(),
        "reported":false,"agent":{"workspace":{"path":"/shared","branch":"test","base_commit":"a".repeat(40)},
            "endpoint":url,"session_attempted":true,"prompt_attempted":false}
    })).unwrap();
    let mut other = record.clone();
    other.command.id = CommandId::new();
    for current in [&mut record, &mut other] {
        prompt_permissions::start_remote_mcps(&client, current, Some((&factory, first)));
        register_prompt_mcps(&client, current, Some((&factory, first)))
            .await
            .unwrap();
        current.agent.as_mut().unwrap().prompt_attempted = true;
    }
    for registration in [first, second, second] {
        register_prompt_mcps(&client, &mut record, Some((&factory, registration)))
            .await
            .unwrap();
    }
    let mut seen = std::collections::BTreeMap::new();
    for _ in 0..3 {
        let (path, config) = tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv())
            .await
            .unwrap()
            .unwrap();
        let command = [&record.command, &other.command]
            .into_iter()
            .find(|c| config["url"] == format!("{url}/mcp-runtime/{runner}/{}/openart", c.id))
            .unwrap();
        let names = crate::local_mcp::runtime_names(
            command.agent_spec.as_ref().unwrap(),
            runner,
            true,
            false,
            Some(command.id),
        );
        assert_eq!(path, format!("/api/experimental/mcp/{}", names[0]));
        seen.entry(path)
            .or_insert_with(Vec::new)
            .push(config["headers"]["Authorization"].clone());
    }
    assert_eq!(seen.len(), 2);
    let tokens = seen.values().find(|v| v.len() == 2).unwrap();
    assert_eq!(
        tokens,
        &vec![
            json!(format!("Bearer {}", "a".repeat(64))),
            json!(format!("Bearer {}", "b".repeat(64)))
        ]
    );
    assert!(record.agent.unwrap().prompt_attempted);
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_or_failed_mcp_registration_does_not_hold_continuation_delivery() {
    for lose_receipt in [false, true] {
        let registrations = Arc::new(AtomicUsize::new(0));
        let deliveries = Arc::new(AtomicUsize::new(0));
        let registering = Arc::new(tokio::sync::Notify::new());
        let delivered = Arc::new(tokio::sync::Notify::new());
        let finished = Arc::new(tokio::sync::Notify::new());
        let runner = RunnerId::new();
        let command: RunnerCommand = serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"prompt":"Weiter mit der Nutzernachricht","profile":ExecutionProfile::default(),
                "continuation":{"root_command_id":CommandId::new(),"previous_command_id":CommandId::new()},
                "local_mcps":[{"id":"test","name":"Test","command":["test"],"all_runners":true,"runners":[]}]}
        })).unwrap();
        let expected_id = agent_message_id(command.id);
        let prepared = "Weiter mit der Nutzernachricht\nBereitgestellte Anhänge";
        let app = Router::new().fallback({
            let (registrations, deliveries) = (registrations.clone(), deliveries.clone());
            let (registering, delivered, finished) =
                (registering.clone(), delivered.clone(), finished.clone());
            move |request: Request| {
                let (registrations, deliveries, expected_id) = (
                    registrations.clone(),
                    deliveries.clone(),
                    expected_id.clone(),
                );
                let (registering, delivered, finished) =
                    (registering.clone(), delivered.clone(), finished.clone());
                async move {
                    if request.uri().path().starts_with("/api/experimental/mcp/") {
                        registrations.fetch_add(1, Ordering::SeqCst);
                        registering.notify_one();
                        delivered.notified().await;
                        finished.notify_one();
                        return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
                    }
                    assert!(request.uri().path().ends_with("/prompt"));
                    // Force the runtime PUT to remain in flight until the
                    // exact prepared prompt reaches the admission endpoint.
                    registering.notified().await;
                    let body = axum::body::to_bytes(request.into_body(), 16_384)
                        .await
                        .unwrap();
                    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(body["id"], expected_id);
                    assert_eq!(body["text"], prepared);
                    assert_eq!(deliveries.fetch_add(1, Ordering::SeqCst), 0);
                    delivered.notify_one();
                    if lose_receipt {
                        axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response()
                    } else {
                        Json(json!({"data":{"id":expected_id,"payload":{"text":prepared}}}))
                            .into_response()
                    }
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = OpenCodeClient::from_credentials(endpoint.clone(), "test".into()).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("journal.db");
        let journal = Journal::open(&path, "http://localhost:7432", runner).unwrap();
        let mut record = journal.receive(command.clone()).unwrap();
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":"/prepared","branch":"test","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":false,"input_prompt":prepared,
            "mcp_retry_after_ms":18446744073709551615u64
        })).unwrap());
        journal.save(&record).unwrap();
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            register_prompt_mcps(&client, &mut record, None)
                .await
                .unwrap();
            admit_prepared_prompt(&client, &journal, &mut record, prepared).await
        })
        .await
        .expect("MCP runtime registration must not delay prompt admission");
        assert_eq!(record.agent.as_ref().unwrap().mcp_retry_after_ms, 0);
        assert_eq!(result.is_err(), lose_receipt);
        tokio::time::timeout(std::time::Duration::from_secs(2), finished.notified())
            .await
            .unwrap();
        drop(journal);
        let journal = Journal::open(&path, "http://localhost:7432", runner).unwrap();
        let mut record = journal.receive(command).unwrap();
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        register_prompt_mcps(&client, &mut record, None)
            .await
            .unwrap();
        admit_prepared_prompt(&client, &journal, &mut record, prepared)
            .await
            .unwrap();
        assert_eq!(
            registrations.load(Ordering::SeqCst),
            1,
            "No registration retry after a failed PUT"
        );
        assert_eq!(
            deliveries.load(Ordering::SeqCst),
            1,
            "Lost receipts must reconcile, not duplicate delivery"
        );
        server.abort();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupted_implementation_resumes_retained_workspace_once_across_runner_restarts() {
    let directory = tempfile::tempdir().unwrap();
    let work = directory.path().join("work");
    std::fs::create_dir(&work).unwrap();
    std::fs::write(work.join("partial.txt"), "retained implementation").unwrap();
    let runner = RunnerId::new();
    let mut original: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
        "agent_spec":{"role":"implementer","defer_publication":true,
            "prompt":"Complete the feature","profile":ExecutionProfile::default()}
    }))
    .unwrap();
    let mut continuation = original.clone();
    continuation.id = CommandId::new();
    let spec = continuation.agent_spec.as_mut().unwrap();
    spec.prompt = INTENT_RECOVERY_PROMPT.into();
    spec.continuation = Some(SessionContinuation {
        root_command_id: original.id,
        previous_command_id: original.id,
    });
    let delivered = Arc::new(AtomicUsize::new(0));
    let deliveries = delivered.clone();
    let expected_session = original.session_id();
    let expected_message = agent_message_id(continuation.id);
    let app = Router::new().fallback(move |request: Request| {
        let deliveries = deliveries.clone();
        let expected_session = expected_session.clone();
        let expected_message = expected_message.clone();
        async move {
            assert_eq!(request.method(), axum::http::Method::POST);
            assert_eq!(
                request.uri().path(),
                format!("/api/session/{expected_session}/prompt")
            );
            let body = axum::body::to_bytes(request.into_body(), 16_384)
                .await
                .unwrap();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["id"], expected_message);
            assert_eq!(body["text"], INTENT_RECOVERY_PROMPT);
            deliveries.fetch_add(1, Ordering::SeqCst);
            Json(json!({"data":{"id":expected_message,"payload":{"text":INTENT_RECOVERY_PROMPT}}}))
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_credentials(endpoint.clone(), "test".into()).unwrap();
    let path = directory.path().join("journal.db");
    let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let mut previous = journal.receive(original.clone()).unwrap();
    previous.agent = Some(
        serde_json::from_value(json!({
            "workspace":{"path":work,"branch":"retained","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true
        }))
        .unwrap(),
    );
    previous.result = Some(CommandOutput::Agent {
        agent: progress(
            &original,
            AgentPhase::Failed,
            format!("{SESSION_STOPPED_PREFIX}\nPartial work retained"),
        ),
    });
    previous.archive.finished = true;
    journal.save(&previous).unwrap();
    drop(journal);
    let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let previous = journal.record(original.id).unwrap().unwrap();
    original.state = CommandState::Failed;
    original.result = previous.result.clone();
    assert!(resumable_interrupted_implementation(&original));
    let mut next = journal.receive(continuation.clone()).unwrap();
    next.agent = previous.agent.clone();
    next.agent.as_mut().unwrap().prompt_attempted = false;
    journal.save(&next).unwrap();
    drop(journal);
    // Restart before admission: the continuation retains the original
    // session/workspace and sends only the recovery prompt, not the task.
    let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let mut next = journal.receive(continuation.clone()).unwrap();
    admit_prepared_prompt(&client, &journal, &mut next, INTENT_RECOVERY_PROMPT)
        .await
        .unwrap();
    drop(journal);
    // Restart after admission: its durable write-ahead receipt prevents a
    // second send, including when a native admission response was lost.
    let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let mut next = journal.receive(continuation).unwrap();
    admit_prepared_prompt(&client, &journal, &mut next, INTENT_RECOVERY_PROMPT)
        .await
        .unwrap();
    assert_eq!(delivered.load(Ordering::SeqCst), 1);
    assert_eq!(next.command.session_id(), original.session_id());
    assert_eq!(
        next.agent.unwrap().workspace,
        previous.agent.unwrap().workspace
    );
    assert_eq!(
        std::fs::read_to_string(work.join("partial.txt")).unwrap(),
        "retained implementation"
    );
    server.abort();
}

async fn api(State(fake): State<Fake>, request: Request) -> axum::response::Response {
    if request.method() == axum::http::Method::PATCH && request.uri().path().contains("/inbox/") {
        assert!(request
            .uri()
            .path()
            .ends_with(&agent_message_id(fake.command.id)));
        return axum::http::StatusCode::NO_CONTENT.into_response();
    }
    if request.method() != axum::http::Method::GET {
        fake.posts.fetch_add(1, Ordering::SeqCst);
        if request.uri().path().ends_with("/interrupt") {
            assert_eq!(request.uri().query(), Some("resume=false"));
            if fake.mode.load(Ordering::SeqCst) == 42 {
                return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            if fake.mode.load(Ordering::SeqCst) == 44 {
                fake.mode.store(43, Ordering::SeqCst);
            }
            return Json(json!({"data":{"interrupted":true}})).into_response();
        }
        if matches!(fake.mode.load(Ordering::SeqCst), 29 | 32 | 33) {
            let body = axum::body::to_bytes(request.into_body(), 16_384)
                .await
                .unwrap();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["id"], "msg_factory_signal_final");
            assert!(body["text"]
                .as_str()
                .unwrap()
                .contains("factory_turn_signal"));
            fake.mode.store(30, Ordering::SeqCst);
            return Json(json!({"data":{"id":body["id"],"payload":{"text":body["text"]}}}))
                .into_response();
        }
        if fake.mode.load(Ordering::SeqCst) == 27 && request.uri().path() == "/api/session" {
            fake.mode.store(28, Ordering::SeqCst);
            return Json(json!({"data":{"id":fake.command.session_id()}})).into_response();
        }
        if matches!(fake.mode.load(Ordering::SeqCst), 22 | 37) {
            let lose_receipt = fake.mode.load(Ordering::SeqCst) == 37;
            let body = axum::body::to_bytes(request.into_body(), 16_384)
                .await
                .unwrap();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["id"], agent_message_id(fake.command.id));
            assert_eq!(
                body["text"],
                fake.command.agent_spec.as_ref().unwrap().prompt
            );
            fake.mode.store(23, Ordering::SeqCst);
            if lose_receipt {
                return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            return Json(json!({"data":{"id":body["id"],"payload":{"text":body["text"]}}}))
                .into_response();
        }
        return axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let path = request.uri().path();
    let id = fake.command.session_id();
    let spec = fake.command.agent_spec.as_ref().unwrap();
    let mode = fake.mode.load(Ordering::SeqCst);
    let value = if path == "/api/info" {
        fake.info_reads.fetch_add(1, Ordering::SeqCst);
        if mode == 11 {
            return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        if mode == 12 {
            return Json(json!({"version":"9.0.0"})).into_response();
        }
        if mode == 13 {
            return Json(json!({"broken":"response"})).into_response();
        }
        json!({"version":factory_opencode::distribution::VERSION})
    } else if path == "/api/model/default" {
        json!({"location":{"directory":"/prepared"},"data":{"providerID":"openai","id":if mode==0 {"test"}else{"changed-default"}}})
    } else if path == "/factory-continuity" {
        if matches!(mode, 41 | 48) {
            return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        json!({"claimed":matches!(mode,38|39|40|47),"active":mode==39})
    } else if path == "/api/session/active" {
        if matches!(mode, 6 | 15 | 17 | 24 | 34 | 39 | 42 | 44 | 46 | 49) {
            json!({"data":{id.clone():{}}})
        } else {
            json!({"data":{}})
        }
    } else if path == format!("/api/session/{id}") {
        if mode == 14 {
            return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        if matches!(mode, 0 | 27 | 45 | 46 | 47 | 48) {
            return axum::http::StatusCode::NOT_FOUND.into_response();
        }
        let mut session = json!({"data":{"id":id,"title":"OpenCode: Implement archive capture","metadata":{"factory_command":fake.command.session_root()},"location":{"directory":"/prepared"},
            "cost":0,"tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},
            "permissions":if spec.read_only {json!([{"action":"*","resource":"*","effect":"deny"}])}else{json!(null)},
            "model":{"providerID":spec.profile.provider_id,"id":if matches!(mode,28|49|53) {"other"} else {spec.profile.model_id.as_str()}},"outcome":if matches!(mode,4|6|7|8|36|43) {"interrupted"} else {"succeeded"}}});
        match mode {
            50 => session["data"]["metadata"]["factory_command"] = json!(CommandId::new()),
            51 => session["data"]["location"]["directory"] = json!("/different"),
            52 => session["data"]["id"] = json!("ses_different"),
            _ => {}
        }
        if matches!(mode, 30 | 31 | 32 | 33 | 34 | 35) {
            session["data"]["metadata"]["factory_turn_signal"] = json!({
                "status": if mode == 31 {"idle"} else if mode == 32 {"invalid"} else {"needs_input"},
                "reason":"Offered Intent creation needs approval","message_id":"msg_signal_source"});
        } else if mode == 53 && !factory_protocol::directs::is_chat(&fake.command) {
            // The retained turn finished on the switched model. Factory roles
            // also need a signal from this turn to finish without a repair POST.
            session["data"]["metadata"]["factory_turn_signal"] = json!({
                "status": "completed",
                "reason": "The requested work is finished",
                "message_id": "msg_final"
            });
        }
        session
    } else if path.ends_with("/form") && matches!(mode, 9 | 35 | 40) {
        json!({"data":[{"id":"frm_waiting","sessionID":id,"fields":[{"key":"q0","type":"string","title":"Your decision"}]}]})
    } else if path.ends_with("/form/frm_waiting") && mode == 10 {
        json!({"data":{"id":"frm_waiting","sessionID":id,"fields":[{"key":"q0","type":"string","title":"Your decision"}],
            "state":{"status":"answered","answer":{"q0":"Yes"}}}})
    } else if path.ends_with("/form/frm_waiting") {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    } else if path.ends_with("/inbox") && mode == 7 {
        json!({"data":[{"id":"msg_pending"}]})
    } else if path.ends_with("/inbox") && matches!(mode, 16 | 24) {
        json!({"data":[{"id":agent_message_id(fake.command.id),"type":"user","payload":{"text":spec.prompt}}]})
    } else if path.ends_with(&format!("/message/{}", agent_message_id(fake.command.id))) {
        if matches!(mode, 1 | 8 | 16 | 17 | 18 | 19 | 20 | 21 | 22 | 24 | 37) {
            return axum::http::StatusCode::NOT_FOUND.into_response();
        }
        let text = if mode == 3 {
            "different".into()
        } else if mode == 36 {
            format!("{}\nFactory handoff instructions", spec.prompt)
        } else {
            spec.prompt.clone()
        };
        json!({"data":{"id":agent_message_id(fake.command.id),"type":"user","time":{"created":10},"text":text}})
    } else if path.ends_with("/message/msg_signal_source") {
        json!({"data":{"id":"msg_signal_source","type":"assistant","time":{"created":if mode==33 {5} else {20}}}})
    } else if path.ends_with("/message/msg_final") && mode == 53 {
        json!({"data":final_reply()})
    } else if path.ends_with("/message") {
        if request.uri().query() == Some("limit=1") && matches!(mode, 18 | 19 | 20 | 21 | 22) {
            return Json(json!({"data":[]})).into_response();
        }
        if request.uri().query() == Some("order=desc&limit=32") {
            return Json(if mode==5 {json!({"invalid":true})} else {json!({"data":[{"id":"msg_excerpt","type":"assistant","content":[{"type":"text","text":"durable output"}]}],"cursor":{"next":null}})}).into_response();
        }
        if mode == 54 {
            json!({"data":[{"id":"msg_previous","type":"assistant","finish":"stop","time":{"created":5,"completed":6},"content":[{"type":"text","text":"Previous turn finished"}]}]})
        } else {
            json!({"data":[final_reply()]})
        }
    } else if path == format!("/api/experimental/session/{id}/log") {
        if mode == 20 {
            return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        if mode == 21 {
            return "data: broken\n\n".into_response();
        }
        return format!("data: {{\"type\":\"session.created\",\"durable\":{{\"aggregateID\":\"{id}\",\"seq\":0,\"version\":1}},\"data\":{{\"sessionID\":\"{id}\"}}}}\n\n\
            data: {{\"type\":\"log.synced\",\"aggregateID\":\"{id}\",\"seq\":{}}}\n\n",
            if mode == 19 {1} else {0}).into_response();
    } else {
        json!({"data":[]})
    };
    Json(value).into_response()
}

fn final_reply() -> serde_json::Value {
    json!({
        "id": "msg_final",
        "type": "assistant",
        "finish": "stop",
        "time": {"created": 30, "completed": 31},
        "content": [{"type": "text", "text": "Finished and tested"}]
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn connection_hiccup_preserves_confirmed_execution_and_never_reposts() {
    reconcile(false, None).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn live_model_switch_preserves_running_tools_and_session_identity_across_restart() {
    for role in [None, Some(factory_protocol::directs::ROLE)] {
        reconcile(false, role).await;
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn restart_reconciles_uncertain_session_and_prompt_without_reposting() {
    reconcile(false, None).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn missing_explicit_model_never_uses_default_even_after_restart() {
    reconcile(true, None).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn reviewer_recovers_missing_session_and_unadmitted_prompt_without_replaying_workers() {
    reconcile(false, Some("reviewer")).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn automatic_project_controllers_recover_without_replaying_workers_or_active_prompts() {
    for role in [
        "orchestrator",
        "orchestrator-question",
        "supervisor",
        "memorizer",
        "orchestrator-memory",
    ] {
        reconcile(false, Some(role)).await;
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn initial_worker_recovers_only_with_empty_native_history_and_durable_log() {
    reconcile_case(false, None, true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn manual_prompt_stays_starting_until_its_own_message_is_delivered() {
    for role in [
        factory_protocol::directs::ROLE,
        factory_protocol::releases::AGENT_ROLE,
    ] {
        reconcile_case(false, Some(role), false).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn implementer_recovery_redelivers_missing_prompt_in_existing_session_across_restarts() {
    for manual in [true, false] {
        for role in ["", "implementer"] {
            reconcile_case_with_recovery(false, Some(role), false, Some(manual)).await;
        }
    }
}

async fn assert_recovered_prompt_completes(
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    mode: &AtomicUsize,
    posts: &AtomicUsize,
) {
    let delivery_count = posts.load(Ordering::SeqCst);
    mode.store(54, Ordering::SeqCst);
    let old_reply = step(journal, record, args, None).await.unwrap();
    assert_eq!(
        old_reply.phase,
        AgentPhase::Finalizing,
        "The previous turn cannot finish the recovered prompt"
    );
    mode.store(53, Ordering::SeqCst);
    let completed = step(journal, record, args, None).await.unwrap();
    assert_eq!(
        completed.phase,
        AgentPhase::Succeeded,
        "{}",
        completed.summary
    );
    assert_eq!(completed.summary, "Finished and tested");
    assert_eq!(
        posts.load(Ordering::SeqCst),
        delivery_count,
        "No extra prompt on completion"
    );
}

async fn reconcile(automatic_model: bool, controller_role: Option<&str>) {
    reconcile_case(automatic_model, controller_role, false).await;
}

async fn reconcile_case(automatic_model: bool, role: Option<&str>, initial_worker: bool) {
    reconcile_case_with_recovery(automatic_model, role, initial_worker, None).await;
}
