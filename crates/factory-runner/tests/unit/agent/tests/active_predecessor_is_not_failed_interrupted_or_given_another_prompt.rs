use super::*;

#[tokio::test]
async fn active_predecessor_is_not_failed_interrupted_or_given_another_prompt() {
    use axum::{routing::get, Json, Router};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"accepted", "created_unix_ms":1,
        "agent_spec":{"prompt":"Continue existing work", "profile":ExecutionProfile::default()}
    }))
    .unwrap();
    let session = command.session_id();
    let active = Arc::new(AtomicBool::new(true));
    let observed = active.clone();
    let permission = serde_json::json!({"id":"per_handoff","action":FACTORY_HANDOFF_ACTION,
        "source":{"type":"tool","messageID":"msg_previous","id":"call_handoff"},
        "resources":["call_handoff"],"metadata":{"factory_handoff":{}}});
    let endpoint = format!("/api/session/{session}");
    let app = Router::new()
        .route(
            &format!("{endpoint}/form"),
            get(|| async { Json(serde_json::json!({"data":[]})) }),
        )
        .route(
            &format!("{endpoint}/permission"),
            get(move || {
                let permission = permission.clone();
                async move { Json(serde_json::json!({"data":[permission]})) }
            }),
        )
        .route(
            "/api/session/active",
            get(move || {
                let data = if observed.load(Ordering::SeqCst) {
                    serde_json::json!({session.clone(): {}})
                } else {
                    serde_json::json!({})
                };
                async move { Json(serde_json::json!({"data":data})) }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(
        format!("http://{}", listener.local_addr().unwrap()),
        "test".into(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::open(
        &dir.path().join("journal.db"),
        "http://localhost:7432",
        command.runner_id,
    )
    .unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    for _ in 0..3 {
        let result = continuation_busy(&client, &command).await.unwrap().unwrap();
        assert_eq!(result.phase, AgentPhase::Starting);
        assert!(result.summary.contains(&command.session_id()));
        assert_eq!(
            refresh_session_questions(&client, &mut record)
                .await
                .unwrap(),
            1
        );
        let question = &record.question_snapshot.as_ref().unwrap()[0];
        assert_eq!(question.payload["action"], FACTORY_HANDOFF_ACTION);
        assert_eq!(question.payload["source"]["messageID"], "msg_previous");
        assert!(
            record.agent.is_none(),
            "No prompt/session admission may be fabricated"
        );
    }
    active.store(false, Ordering::SeqCst);
    assert!(continuation_busy(&client, &command)
        .await
        .unwrap()
        .is_none());
    assert_eq!(
        refresh_session_questions(&client, &mut record)
            .await
            .unwrap(),
        1,
        "A native restart must not hide the permission that still needs its automatic reply"
    );
    server.abort();
}

#[test]
fn mcp_change_requires_known_prior_scope_and_preserves_other_rules() {
    let names = |name: &str| vec![name.to_owned()];
    let old = names("old");
    let new = names("new");
    let extra = serde_json::json!({"action":"shell","resource":"*","effect":"ask"});
    let permissions = |names: &[String]| {
        let mut rules =
            factory_opencode::session_permissions(false, None, &[], names, true).unwrap();
        rules.as_array_mut().unwrap().push(extra.clone());
        rules
    };
    assert!(mcp_permission_change(
        &old,
        &new,
        Some(&permissions(&old)),
        Some(&permissions(&new))
    ));
    assert!(mcp_permission_change(
        &old,
        &[],
        Some(&permissions(&old)),
        Some(&permissions(&[]))
    ));
    let mut guarded = Some(permissions(&old));
    prepend_mcp_denials(&mut guarded, &managed_mcp_denials());
    assert!(mcp_permission_change(
        &old,
        &[],
        guarded.as_ref(),
        Some(&permissions(&[]))
    ));
    assert!(!mcp_permission_change(
        &old,
        &new,
        Some(&permissions(&new)),
        Some(&permissions(&new))
    ));
    let mut unrelated = permissions(&old);
    unrelated.as_array_mut().unwrap().pop();
    assert!(!mcp_permission_change(
        &old,
        &new,
        Some(&unrelated),
        Some(&permissions(&new))
    ));
}
use axum::{
    extract::{Request, State},
    response::IntoResponse,
    Json, Router,
};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

#[tokio::test]
async fn followup_factory_queue_fences_completion_and_reuses_the_saved_cursor() {
    use axum::{http::StatusCode, routing::post};
    let next = QueuedSessionPrompt {
        sequence: 17,
        input: factory_protocol::PromptSession {
            request_id: RequestId::new(),
            prompt: "Arrived at turn completion".into(),
            images: vec![],
            files: vec![],
        },
    };
    let expected = next.clone();
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let fail_request = fail.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let app = Router::new().route(
        "/v1/runners/{runner}/commands/{command}/prompt-queue",
        post(move |Json(poll): Json<SessionPromptQueuePoll>| {
            let expected = expected.clone();
            let failed = fail_request.swap(false, Ordering::SeqCst);
            observed.fetch_add(1, Ordering::SeqCst);
            async move {
                if failed {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                assert_eq!(poll.ownership_epoch, 1);
                assert!(poll.after == 0 || poll.after == expected.sequence);
                // This is the transaction boundary: an arrival before the
                // seal must be returned even when sealing was requested.
                Json(if poll.after == 0 {
                    Some(expected)
                } else {
                    None
                })
                .into_response()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let factory = FactoryClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        &"t".repeat(32),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut record: Record = serde_json::from_value(json!({
        "command": {
            "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
            "ownership_epoch":1, "kind":"run_agent", "state":"accepted", "created_unix_ms":1,
            "agent_spec":{"prompt":"Original request", "manual_turn":true, "profile":ExecutionProfile::default()}
        },
        "ack_request":RequestId::new(), "result_request":RequestId::new(), "result":null, "reported":false,
        "agent": {
            "workspace":{"path":"/prepared","branch":"factory/test","base_commit":"a".repeat(40)},
            "endpoint":"http://localhost", "session_attempted":true, "prompt_attempted":true
        }
    })).unwrap();
    let registration = RegistrationId::new();
    assert!(
        seal_followups(&factory, registration, &record)
            .await
            .is_err(),
        "A failed poll must not authorize completion"
    );
    assert!(
        !seal_followups(&factory, registration, &record)
            .await
            .unwrap(),
        "An accepted prompt racing with completion keeps the command alive"
    );
    let queued = poll_followup(&factory, registration, &record, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        queued.input.request_id, next.input.request_id,
        "Retry returns the same request"
    );
    record.agent.as_mut().unwrap().queued_prompt = Some((queued.sequence, queued.input.request_id));
    // The serialized execution is the journal's restart state. Inbox
    // delivery remains independently recoverable by the native wake test.
    let restarted: Record = serde_json::from_slice(&serde_json::to_vec(&record).unwrap()).unwrap();
    assert!(poll_followup(&factory, registration, &restarted, false)
        .await
        .unwrap()
        .is_none());
    assert!(seal_followups(&factory, registration, &restarted)
        .await
        .unwrap());
    assert_eq!(calls.load(Ordering::SeqCst), 5);
    server.abort();
}

#[tokio::test]
async fn followup_resumes_after_turn_end_and_restart_without_resubmitting() {
    use axum::{
        extract::Path,
        http::StatusCode,
        routing::{get, patch, post},
    };
    #[derive(Default)]
    struct Native {
        active: bool,
        inbox: Vec<serde_json::Value>,
        delivered: Vec<serde_json::Value>,
        patches: usize,
        wakes: usize,
        fail_before: bool,
        fail_after: bool,
        deliver_race: bool,
    }
    let first = queued_prompt_message_id(RequestId::new());
    let second = queued_prompt_message_id(RequestId::new());
    let native = Arc::new(std::sync::Mutex::new(Native {
        active: true,
        inbox: vec![
            json!({"id":"msg_unrelated","type":"user","delivery":"queue"}),
            json!({"id":first,"type":"user","delivery":"queue","payload":{"text":"first"}}),
            json!({"id":second,"type":"user","delivery":"queue","payload":{"text":"second"}}),
        ],
        ..Default::default()
    }));
    let app = Router::new()
        .route(
            "/api/session/active",
            get({
                let native = native.clone();
                move || {
                    let active = native.lock().unwrap().active;
                    async move {
                        Json(
                            json!({"data":if active { json!({"ses_test":{}}) } else { json!({}) }}),
                        )
                    }
                }
            }),
        )
        .route(
            "/api/session/ses_test/inbox",
            get({
                let native = native.clone();
                move || {
                    let inbox = native.lock().unwrap().inbox.clone();
                    async move { Json(json!({"data":inbox})) }
                }
            }),
        )
        .route(
            "/api/session/ses_test/form",
            get(|| async { Json(json!({"data":[]})) }),
        )
        .route(
            "/api/session/ses_test/permission",
            get(|| async { Json(json!({"data":[]})) }),
        )
        .route(
            "/api/session/ses_test/prompt",
            post({
                let native = native.clone();
                move |Json(body): Json<serde_json::Value>| async move {
                    let mut state = native.lock().unwrap();
                    let item = state
                        .inbox
                        .iter()
                        .find(|item| item["id"] == body["id"])
                        .expect("Wake must reconcile an existing prompt")
                        .clone();
                    assert_eq!(item["payload"]["text"], body["text"]);
                    assert_eq!(body["resume"], true);
                    state.wakes += 1;
                    state.active = true;
                    Json(json!({"data":item}))
                }
            }),
        )
        .route(
            "/api/session/ses_test/message/{id}",
            get({
                let native = native.clone();
                move |Path(id): Path<String>| {
                    let item = native
                        .lock()
                        .unwrap()
                        .delivered
                        .iter()
                        .find(|m| m["id"] == id)
                        .cloned();
                    async move {
                        match item {
                            Some(item) => Json(json!({"data":item})).into_response(),
                            None => StatusCode::NOT_FOUND.into_response(),
                        }
                    }
                }
            }),
        )
        .route(
            "/api/session/ses_test/inbox/{id}",
            patch({
                let native = native.clone();
                move |Path(id): Path<String>, Json(body): Json<serde_json::Value>| async move {
                    assert_eq!(body, json!({"delivery":"steer"}));
                    let mut state = native.lock().unwrap();
                    assert!(!state.active, "Normal Send must not steer an active turn");
                    state.patches += 1;
                    if std::mem::take(&mut state.fail_before) {
                        return StatusCode::SERVICE_UNAVAILABLE;
                    }
                    let index = state.inbox.iter().position(|m| m["id"] == id).unwrap();
                    if state.inbox[index]["delivery"] == "steer" {
                        return StatusCode::CONFLICT;
                    }
                    if std::mem::take(&mut state.deliver_race) {
                        let item = state.inbox.remove(index);
                        state.delivered.push(item);
                        return StatusCode::NOT_FOUND;
                    }
                    state.inbox[index]["delivery"] = json!("steer");
                    if std::mem::take(&mut state.fail_after) {
                        return StatusCode::SERVICE_UNAVAILABLE;
                    }
                    state.active = true;
                    StatusCode::NO_CONTENT
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let registration = dir.path().join("registration.json");
    std::fs::write(
        &registration,
        json!({"url":format!("http://{}", listener.local_addr().unwrap()),
        "password":"test"})
        .to_string(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_registration(&registration).unwrap();
    assert!(resume_followups(&client, "ses_test", 0).await.unwrap());
    assert_eq!(
        native.lock().unwrap().patches,
        0,
        "Queue during the running turn"
    );
    // The turn finishes after admission. The durable inbox, not a local
    // notification or the last assistant response, drives the next step.
    native.lock().unwrap().active = false;
    assert!(resume_followups(&client, "ses_test", 1).await.unwrap());
    assert_eq!(
        native.lock().unwrap().patches,
        0,
        "Expose real forms without bypassing them"
    );
    native.lock().unwrap().fail_before = true;
    assert!(resume_followups(&client, "ses_test", 0).await.is_err());
    native.lock().unwrap().fail_after = true;
    assert!(resume_followups(&client, "ses_test", 0).await.is_err());
    drop(client);
    let client = OpenCodeClient::from_registration(&registration).unwrap();
    assert!(resume_followups(&client, "ses_test", 0).await.unwrap());
    {
        let mut state = native.lock().unwrap();
        assert_eq!(
            state.patches, 2,
            "Only queue -> steer is a native transition"
        );
        assert_eq!(
            state.wakes, 1,
            "A lost transition receipt resumes the existing prompt by ID"
        );
        assert_eq!(state.inbox[1]["id"], first);
        assert_eq!(
            state.inbox[2]["delivery"], "queue",
            "Do not promote later prompts"
        );
        let item = state.inbox.remove(1);
        state.delivered.push(item);
        state.active = false;
        state.deliver_race = true;
    }
    assert!(
        resume_followups(&client, "ses_test", 0).await.unwrap(),
        "Delivery between inbox read and PATCH is reconciled by the same message ID"
    );
    assert!(!resume_followups(&client, "ses_test", 0).await.unwrap());
    assert_eq!(native.lock().unwrap().delivered.len(), 2);
    server.abort();
}

#[tokio::test]
async fn followup_queues_by_default_and_only_explicit_steering_promotes_it() {
    use axum::{
        extract::Path,
        http::StatusCode,
        routing::{get, patch, post},
    };
    let dir = tempfile::tempdir().unwrap();
    let input = factory_protocol::PromptSession {
        request_id: RequestId::new(),
        prompt: "Follow up".into(),
        images: vec![],
        files: vec![
            PromptFile::from_bytes("clip.mkv".into(), b"Details").unwrap(),
            PromptFile::from_bytes("notes.txt".into(), b"Context").unwrap(),
        ],
    };
    let id = queued_prompt_message_id(input.request_id);
    let projected = Arc::new(std::sync::Mutex::new(None::<serde_json::Value>));
    let inbox = projected.clone();
    let update_inbox = projected.clone();
    let interrupts = Arc::new(AtomicUsize::new(0));
    let stop_count = interrupts.clone();
    let observed_stops = interrupts.clone();
    let other_id = queued_prompt_message_id(RequestId::new());
    let expected = id.clone();
    let app = Router::new()
        .route(
            "/api/session/ses_test/inbox",
            get(move || {
                let mut data = vec![json!({"type":"user", "id":other_id, "delivery":"queue"})];
                data.extend(inbox.lock().unwrap().iter().cloned());
                async move { Json(json!({"data":data})) }
            }),
        )
        .route(
            "/api/session/ses_test/message/{id}",
            get(|| async { StatusCode::NOT_FOUND }),
        )
        .route(
            "/api/session/ses_test/interrupt",
            post(
                move |axum::extract::Query(query): axum::extract::Query<
                    std::collections::BTreeMap<String, String>,
                >| {
                    assert_eq!(query.get("resume").map(String::as_str), Some("false"));
                    stop_count.fetch_add(1, Ordering::SeqCst);
                    async { Json(json!({"data":{"interrupted":true}})) }
                },
            ),
        )
        .route(
            "/api/session/ses_test/inbox/{id}",
            patch(
                move |Path(id): Path<String>, Json(body): Json<serde_json::Value>| async move {
                    let mut guard = update_inbox.lock().unwrap();
                    let item = guard.as_mut().unwrap();
                    assert_eq!(item["id"], id);
                    assert_eq!(
                        item["delivery"], "queue",
                        "Do not repeat a confirmed promotion"
                    );
                    assert_eq!(
                        observed_stops.load(Ordering::SeqCst),
                        0,
                        "Steering must not abort the current model or tool step"
                    );
                    assert_eq!(body, json!({"delivery":"steer"}));
                    item["delivery"] = body["delivery"].clone();
                    StatusCode::SERVICE_UNAVAILABLE // Native state changed, but the reply was lost.
                },
            ),
        )
        .route(
            "/api/session/ses_test/prompt",
            post(move |Json(body): Json<serde_json::Value>| async move {
                assert_eq!(body["id"], expected);
                assert_eq!(body["delivery"], "queue");
                assert_eq!(body["files"].as_array().unwrap().len(), 1);
                assert_eq!(body["files"][0]["name"], "notes.txt");
                assert!(body["text"].as_str().unwrap().contains("00.mkv"));
                assert!(body["metadata"]["factory_files"].is_string());
                let mut inbox = projected.lock().unwrap();
                assert!(
                    inbox.is_none(),
                    "An admitted prompt must not be submitted again"
                );
                *inbox =
                    Some(json!({"type":"user","id":expected,"delivery":"queue","payload":body}));
                StatusCode::SERVICE_UNAVAILABLE
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let registration = dir.path().join("registration.json");
    std::fs::write(
        &registration,
        json!({"url":format!("http://{}", listener.local_addr().unwrap()),"password":"test"})
            .to_string(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_registration(&registration).unwrap();
    let next = QueuedSessionPrompt { sequence: 1, input };
    crate::workspace::git(dir.path(), &["init"]).unwrap();
    let command = CommandId::new();
    let prompt =
        crate::input_files::prepare(dir.path(), command, &next.input.prompt, &next.input.files)
            .unwrap();
    assert!(deliver_followup(&client, "ses_test", &next, &prompt)
        .await
        .is_err());
    deliver_followup(&client, "ses_test", &next, &prompt)
        .await
        .unwrap();
    let inbox = client.session_items("ses_test", "inbox").await.unwrap();
    assert_eq!(inbox[0]["delivery"], "queue");
    assert_eq!(
        inbox[1]["delivery"], "queue",
        "Retrying normal Send must not promote the prompt"
    );
    // Explicit steering remains separate from the prompt box's normal Send.
    assert!(steer_followup(&client, "ses_test", next.input.request_id)
        .await
        .is_err());
    steer_followup(&client, "ses_test", next.input.request_id)
        .await
        .unwrap();
    deliver_followup(&client, "ses_test", &next, &prompt)
        .await
        .unwrap();
    let inbox = client.session_items("ses_test", "inbox").await.unwrap();
    assert_eq!(
        inbox[0]["delivery"], "queue",
        "The other prompt retains its normal delivery"
    );
    assert_eq!(inbox[1]["delivery"], "steer");
    assert_eq!(
        interrupts.load(Ordering::SeqCst),
        0,
        "Neither Send nor explicit steering may interrupt"
    );
    server.abort();
}

include!("prompt_delivery.rs");
include!("chat_sessions.rs");
#[derive(Clone)]
struct Fake {
    command: RunnerCommand,
    mode: Arc<AtomicUsize>,
    posts: Arc<AtomicUsize>,
    info_reads: Arc<AtomicUsize>,
}
