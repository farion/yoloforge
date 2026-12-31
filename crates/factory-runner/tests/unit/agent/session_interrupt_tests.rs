use super::*;
use axum::{
    extract::{Request, State},
    http::{Method, StatusCode},
    response::IntoResponse,
    Json, Router,
};
use clap::Parser;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

struct Native {
    command: RunnerCommand,
    directory: String,
    mode: &'static str,
    stop: Option<RequestId>,
    settled: usize,
    inbox: Vec<Value>,
    queue: Option<QueuedSessionPrompt>,
    posts: Vec<Value>,
    deletes: Vec<String>,
    interrupts: usize,
    wakes: usize,
    info: usize,
    info_entered: Arc<tokio::sync::Notify>,
    settled_session_present: Option<bool>,
}

async fn api(
    State(state): State<Arc<Mutex<Native>>>,
    request: Request,
) -> axum::response::Response {
    let path = request.uri().path().to_owned();
    let method = request.method().clone();
    let query = request.uri().query().map(str::to_owned);
    let bytes = axum::body::to_bytes(request.into_body(), 65_536)
        .await
        .unwrap();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    if path.ends_with("/interrupt") && path.starts_with("/v1/") {
        let mut native = state.lock().unwrap();
        if !body["settled"].is_null() {
            assert_eq!(body["settled"], json!(native.stop));
            native.stop = None;
            native.settled += 1;
            native.settled_session_present = body["native_session_present"].as_bool();
        }
        return Json(json!(native.stop)).into_response();
    }
    if path.ends_with("/session-interrupts") {
        let native = state.lock().unwrap();
        let queue = if native.stop.is_some() {
            vec![native.command.id]
        } else {
            vec![]
        };
        return axum::response::sse::Sse::new(futures_util::stream::once(std::future::ready(
            Ok::<_, std::convert::Infallible>(
                axum::response::sse::Event::default()
                    .event("queue")
                    .json_data(queue)
                    .unwrap(),
            ),
        )))
        .into_response();
    }
    if path.ends_with("/prompt-queue") {
        let native = state.lock().unwrap();
        return Json(json!(native
            .queue
            .as_ref()
            .filter(|q| body["after"].as_u64().unwrap() < q.sequence)))
        .into_response();
    }
    if path.ends_with("/prompt-delivery") {
        return Json(json!([])).into_response();
    }
    if path.ends_with("/prompt-steering") {
        return Json(Value::Null).into_response();
    }
    if path == "/api/info" {
        let slow = {
            let mut native = state.lock().unwrap();
            native.info += 1;
            if matches!(native.mode, "slow-readiness" | "priority-slow-readiness") {
                native.stop = Some(RequestId::new());
                native.info_entered.notify_one();
                true
            } else {
                false
            }
        };
        if slow {
            return std::future::pending().await;
        }
        return Json(json!({"version":factory_opencode::distribution::VERSION})).into_response();
    }
    let session = state.lock().unwrap().command.session_id();
    if path == format!("/api/session/{session}/prompt") {
        let delayed = {
            let mut native = state.lock().unwrap();
            native.posts.push(body.clone());
            if native.mode == "late-admission" {
                assert_eq!(
                    body["resume"], false,
                    "A POST on the wire must not start a cancelled prompt"
                );
                native.stop = Some(RequestId::new());
                true
            } else {
                false
            }
        };
        if delayed {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
        state
            .lock()
            .unwrap()
            .inbox
            .push(json!({"id":body["id"],"type":"user",
            "delivery":body["delivery"],"payload":{"text":body["text"]}}));
        return Json(json!({"data":{"id":body["id"],"payload":{"text":body["text"]}}}))
            .into_response();
    }
    if path == format!("/api/session/{session}") {
        let native = state.lock().unwrap();
        return Json(json!({"data":{"id":session,"metadata":{"factory_command":native.command.session_root().to_string()},
            "location":{"directory":native.directory},"model":{"providerID":"openai","id":"test"},
            "outcome":"interrupted",
            "time":if native.mode=="running-turn" {json!({"busy":100.0})} else {Value::Null}
        }})).into_response(); // Other cases deliberately have no time.busy.
    }
    if path == format!("/api/session/{session}/interrupt") {
        assert_eq!(query.as_deref(), Some("resume=false"));
        state.lock().unwrap().interrupts += 1;
        return Json(json!({"interrupted":true})).into_response();
    }
    if path.contains("/inbox/") {
        let id = path.rsplit('/').next().unwrap();
        let mut native = state.lock().unwrap();
        if method == Method::DELETE {
            native.deletes.push(id.into());
            native.inbox.retain(|item| item["id"] != id);
        } else if method == Method::PATCH {
            native.wakes += 1;
        } else {
            panic!("Unexpected inbox method {method}");
        }
        return StatusCode::NO_CONTENT.into_response();
    }
    if path.ends_with("/inbox") {
        return Json(json!({"data":state.lock().unwrap().inbox})).into_response();
    }
    if path == "/api/session/active" {
        return Json(json!({"data":{}})).into_response();
    }
    if path.ends_with("/form") || path.ends_with("/permission") {
        return Json(json!({"data":[]})).into_response();
    }
    if path.contains("/message/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    panic!("Unexpected request {method} {path}");
}

async fn cancellation_case(mode: &'static str) {
    let dir = tempfile::tempdir().unwrap();
    // Persist the same canonical identity that execution_workspace returns.
    // Temporary paths can be aliases on macOS and Windows.
    let root = dir.path().canonicalize().unwrap();
    let project = ProjectId::new();
    let main = root.join(".project-main").join(project.to_string());
    std::fs::create_dir_all(&main).unwrap();
    crate::workspace::git(&main, &["init", "-b", "main"]).unwrap();
    let workspace = crate::workspace::git_path(&main).unwrap().into_owned();
    let runner = RunnerId::new();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "workspace_spec":{"project_id":project,"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,
            "base_branch":"main","setup":{"runner_id":runner,"repository_source":"",
                "repository_path":workspace,"service_registration":""}},
        "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"current",
            "profile":{"provider_id":"openai","model_id":"test","toolchain":"","start_command":"","test_command":""}}
    })).unwrap();
    let message = agent_message_id(command.id);
    let other = json!({"id":"msg_factory_queue_other","type":"user","delivery":"queue","payload":{"text":"unchanged"}});
    let queued = QueuedSessionPrompt {
        sequence: 17,
        input: factory_protocol::PromptSession {
            request_id: RequestId::new(),
            prompt: "next prompt".into(),
            images: vec![],
            files: vec![],
        },
    };
    let followup_id = queued_prompt_message_id(queued.input.request_id);
    let state = Arc::new(Mutex::new(Native {
        command: command.clone(),
        directory: workspace.clone(),
        mode,
        stop: (!matches!(
            mode,
            "slow-readiness" | "priority-slow-readiness" | "late-admission" | "normal-staging"
        ))
        .then(RequestId::new),
        settled: 0,
        inbox: if matches!(mode, "current-followup" | "future-followup") {
            vec![
                json!({"id":followup_id,"type":"user",
                "delivery":if mode=="future-followup" {"queue"} else {"steer"},
                "payload":{"text":"current"}}),
                other.clone(),
            ]
        } else if matches!(mode, "native-inbox" | "priority-lane" | "lost-journal") {
            vec![
                json!({"id":message,"type":"user",
            "delivery":"steer","payload":{"text":"current"}}),
                other.clone(),
            ]
        } else {
            vec![]
        },
        queue: (mode == "retained-factory-queue").then_some(queued.clone()),
        posts: vec![],
        deletes: vec![],
        interrupts: 0,
        wakes: 0,
        info: 0,
        info_entered: Arc::default(),
        settled_session_present: None,
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(api).with_state(state.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let registration = dir.path().join("native.json");
    std::fs::write(
        &registration,
        json!({"url":endpoint,"password":"test"}).to_string(),
    )
    .unwrap();
    let journal_path = dir.path().join("journal");
    let journal = Journal::open(&journal_path, &endpoint, runner).unwrap();
    let mut incoming = command.clone();
    if mode != "lost-journal" {
        incoming.state = CommandState::Pending;
    }
    let mut record = journal.receive(incoming).unwrap();
    record.command = command.clone();
    journal.save(&record).unwrap();
    if !matches!(
        mode,
        "missing-registration" | "slow-readiness" | "priority-slow-readiness" | "lost-journal"
    ) {
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":workspace,"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,"base_commit":""},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":matches!(mode,"native-inbox"|"priority-lane"),
            "model":["openai","test"]
        })).unwrap());
        if matches!(mode, "current-followup" | "future-followup") {
            record.agent.as_mut().unwrap().queued_prompt =
                Some((queued.sequence, queued.input.request_id));
        }
        journal.save(&record).unwrap();
    }
    let mut args = if mode == "missing-registration" {
        Args::try_parse_from([
            "factory-runner",
            "--id",
            &runner.to_string(),
            "--name",
            "test",
        ])
        .unwrap()
    } else {
        Args::try_parse_from([
            "factory-runner",
            "--id",
            &runner.to_string(),
            "--name",
            "test",
            "--opencode-registration",
            registration.to_str().unwrap(),
        ])
        .unwrap()
    };
    args.workspace_root = Some(root);
    let factory = FactoryClient::new(&endpoint, &"t".repeat(32)).unwrap();
    let registration_id = RegistrationId::new();
    if mode == "priority-lane" {
        let _ = tokio::time::timeout(
            std::time::Duration::from_millis(400),
            interrupts(&factory, &journal, &args, registration_id),
        )
        .await;
        assert!(journal.initial_prompt_cancelled(command.id).unwrap());
        let native = state.lock().unwrap();
        assert_eq!(native.settled, 1);
        assert_eq!(native.interrupts, 1);
        assert_eq!(native.inbox, vec![other]);
        assert!(
            native.posts.is_empty(),
            "Cancellation must run without a command/preparation/maintenance pass"
        );
        server.abort();
        return;
    }
    let output = {
        let run = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            step(
                &journal,
                &mut record,
                &args,
                Some((&factory, registration_id)),
            ),
        );
        if mode == "priority-slow-readiness" {
            let entered = state.lock().unwrap().info_entered.clone();
            let lane = journal.maintenance_lane().unwrap();
            let priority = async {
                tokio::time::timeout(std::time::Duration::from_secs(2), entered.notified())
                    .await
                    .expect("The command must reach OpenCode readiness before cancellation");
                let _ = tokio::time::timeout(
                    std::time::Duration::from_millis(400),
                    interrupts(&factory, &lane, &args, registration_id),
                )
                .await;
            };
            let (output, ()) = tokio::join!(run, priority);
            output
        } else {
            run.await
        }
    }
    .expect("Cancellation cannot wait for readiness or delivery")
    .unwrap();
    if mode == "normal-staging" {
        assert!(matches!(
            output.phase,
            AgentPhase::Running | AgentPhase::Starting
        ));
        assert!(!journal.initial_prompt_cancelled(command.id).unwrap());
        let native = state.lock().unwrap();
        assert_eq!(native.posts.len(), 1);
        assert_eq!(native.posts[0]["resume"], false);
        assert_eq!(
            native.wakes, 1,
            "A non-cancelled staged prompt must still start"
        );
        assert_eq!(native.settled, 0);
        server.abort();
        return;
    }
    if matches!(mode, "current-followup" | "future-followup") {
        assert_eq!(output.phase, AgentPhase::Running);
        assert!(!journal.initial_prompt_cancelled(command.id).unwrap());
        let native = state.lock().unwrap();
        if mode == "future-followup" {
            assert_eq!(
                native.inbox.len(),
                2,
                "Stopping the current turn must preserve future queued requests"
            );
            assert_eq!(native.inbox[0]["id"], followup_id);
            assert_eq!(native.inbox[0]["delivery"], "queue");
            assert_eq!(native.inbox[1], other);
            assert!(native.deletes.is_empty());
        } else {
            assert_eq!(
                native.inbox,
                vec![other],
                "The cancelled current request must not be resumed from the inbox"
            );
            assert_eq!(native.deletes, vec![followup_id]);
        }
        assert_eq!(native.interrupts, 1);
        assert_eq!(native.wakes, 0);
        server.abort();
        return;
    }
    assert!(journal.initial_prompt_cancelled(command.id).unwrap());
    assert_eq!(state.lock().unwrap().settled, 1);
    assert_eq!(
        state.lock().unwrap().settled_session_present,
        Some(!matches!(
            mode,
            "missing-registration" | "slow-readiness" | "priority-slow-readiness"
        ))
    );
    if mode == "retained-factory-queue" {
        assert_eq!(output.phase, AgentPhase::Running);
        drop(journal);
        let journal = Journal::open(&journal_path, &endpoint, runner).unwrap();
        let mut record = journal.record(command.id).unwrap().unwrap();
        for _ in 0..2 {
            step(
                &journal,
                &mut record,
                &args,
                Some((&factory, registration_id)),
            )
            .await
            .unwrap();
        }
        let native = state.lock().unwrap();
        assert_eq!(native.posts.len(), 1);
        assert_eq!(
            native.posts[0]["id"],
            queued_prompt_message_id(queued.input.request_id)
        );
        assert_eq!(native.posts[0]["text"], queued.input.prompt);
        assert_eq!(native.posts[0]["delivery"], "queue");
        assert_eq!(
            serde_json::to_value(native.queue.as_ref().unwrap()).unwrap(),
            serde_json::to_value(queued).unwrap()
        );
    } else {
        assert_eq!(output.phase, AgentPhase::Failed);
        drop(journal);
        let journal = Journal::open(&journal_path, &endpoint, runner).unwrap();
        let mut record = journal.record(command.id).unwrap().unwrap();
        let output = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(
            output.phase,
            AgentPhase::Failed,
            "Restart cannot resubmit a cancelled prompt"
        );
        let native = state.lock().unwrap();
        assert_eq!(native.wakes, 0);
        if matches!(mode, "native-inbox" | "lost-journal") {
            assert_eq!(native.inbox, vec![other]);
            assert_eq!(native.deletes, vec![message]);
            assert_eq!(
                native.interrupts, 1,
                "A missing busy timestamp must not swallow ESC"
            );
        } else if mode == "late-admission" {
            assert_eq!(native.posts.len(), 1);
            assert!(
                native.inbox.is_empty(),
                "Late admission must be removed before queue processing"
            );
        } else {
            assert!(native.posts.is_empty());
            if mode == "running-turn" {
                assert_eq!(
                    native.interrupts, 1,
                    "A separate activity snapshot cannot suppress the native stop"
                );
            }
        }
    }
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupt_before_registration_never_submits_after_restart() {
    cancellation_case("missing-registration").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupt_preempts_a_hung_opencode_readiness_request() {
    cancellation_case("slow-readiness").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupt_deletes_only_current_native_inbox_input_without_a_busy_timestamp() {
    cancellation_case("native-inbox").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupt_drains_late_staged_admission_without_waking_or_replaying_it() {
    cancellation_case("late-admission").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupt_preserves_factory_queue_and_delivers_next_prompt_after_restart() {
    cancellation_case("retained-factory-queue").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn priority_interrupt_lane_stops_native_work_without_waiting_for_command_or_maintenance() {
    cancellation_case("priority-lane").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn staged_prompt_still_starts_when_no_interrupt_is_requested() {
    cancellation_case("normal-staging").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn priority_lane_receipt_cannot_hide_cancellation_from_a_hung_startup_turn() {
    cancellation_case("priority-slow-readiness").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupt_stops_the_owned_native_turn_even_when_its_execution_journal_is_missing() {
    cancellation_case("lost-journal").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupt_dispatches_for_a_pinned_turn_without_gating_on_activity_telemetry() {
    cancellation_case("running-turn").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupt_withdraws_current_followup_before_stopping_its_turn() {
    cancellation_case("current-followup").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupt_preserves_a_future_followup_while_stopping_the_current_turn() {
    cancellation_case("future-followup").await;
}
#[tokio::test]
async fn interrupt_transport_reconnect_keeps_the_current_registration() {
    use axum::{
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::get,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    let attempts = Arc::new(AtomicUsize::new(0));
    let (observed, mut observations) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route(
        "/v1/runners/{runner}/session-interrupts",
        get(move |headers: HeaderMap| {
            let (attempts, observed) = (attempts.clone(), observed.clone());
            async move {
                observed
                    .send(
                        headers
                            .get("x-factory-runner-registration")
                            .map(|v| v.to_str().unwrap().to_owned()),
                    )
                    .unwrap();
                if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                    StatusCode::SERVICE_UNAVAILABLE.into_response()
                } else {
                    ([("content-type", "text/event-stream")], "data: []\n\n").into_response()
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let directory = tempfile::tempdir().unwrap();
    let journal = Journal::open(&directory.path().join("journal"), &endpoint, runner).unwrap();
    let args =
        Args::try_parse_from(["runner", "--id", &runner.to_string(), "--name", "test"]).unwrap();
    let factory = FactoryClient::new(&endpoint, &"t".repeat(32)).unwrap();
    let run = interrupts(&factory, &journal, &args, registration);
    tokio::pin!(run);
    let observed = async {
        for _ in 0..2 {
            assert_eq!(
                observations.recv().await.unwrap(),
                Some(registration.to_string())
            );
        }
    };
    tokio::select! {
        result=&mut run=>panic!("A transient interrupt receive failure must not stop active worker lanes: {result:?}"),
        result=tokio::time::timeout(std::time::Duration::from_secs(5),observed)=>result.unwrap(),
    }
    server.abort();
}
