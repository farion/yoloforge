use super::*;

#[tokio::test]
async fn active_predecessor_is_not_failed_interrupted_or_given_another_prompt() {
    use axum::{routing::get, Json, Router};
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
    let command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"accepted", "created_unix_ms":1,
        "agent_spec":{"prompt":"Continue existing work", "profile":ExecutionProfile::default()}
    })).unwrap();
    let session = command.session_id();
    let active = Arc::new(AtomicBool::new(true));
    let observed = active.clone();
    let permission = serde_json::json!({"id":"per_handoff","action":FACTORY_HANDOFF_ACTION,
        "source":{"type":"tool","messageID":"msg_previous","id":"call_handoff"},
        "resources":["call_handoff"],"metadata":{"factory_handoff":{}}});
    let endpoint = format!("/api/session/{session}");
    let app = Router::new().route(&format!("{endpoint}/form"),
        get(|| async { Json(serde_json::json!({"data":[]})) }))
    .route(&format!("{endpoint}/permission"),
        get(move || { let permission = permission.clone();
            async move { Json(serde_json::json!({"data":[permission]})) } }))
    .route("/api/session/active", get(move || {
        let data = if observed.load(Ordering::SeqCst) {
            serde_json::json!({session.clone(): {}})
        } else { serde_json::json!({}) };
        async move { Json(serde_json::json!({"data":data})) }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(
        format!("http://{}", listener.local_addr().unwrap()), "test".into()).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::open(&dir.path().join("journal.db"), "http://localhost:7432", command.runner_id).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    for _ in 0..3 {
        let result = continuation_busy(&client, &command).await.unwrap().unwrap();
        assert_eq!(result.phase, AgentPhase::Starting);
        assert!(result.summary.contains(&command.session_id()));
        assert_eq!(refresh_session_questions(&client, &mut record).await.unwrap(), 1);
        let question = &record.question_snapshot.as_ref().unwrap()[0];
        assert_eq!(question.payload["action"], FACTORY_HANDOFF_ACTION);
        assert_eq!(question.payload["source"]["messageID"], "msg_previous");
        assert!(record.agent.is_none(), "No prompt/session admission may be fabricated");
    }
    active.store(false, Ordering::SeqCst);
    assert!(continuation_busy(&client, &command).await.unwrap().is_none());
    assert_eq!(refresh_session_questions(&client, &mut record).await.unwrap(), 1,
        "A native restart must not hide the permission that still needs its automatic reply");
    server.abort();
}

#[test]
fn mcp_change_requires_known_prior_scope_and_preserves_other_rules() {
    let names = |name: &str| vec![name.to_owned()];
    let old = names("old");
    let new = names("new");
    let extra = serde_json::json!({"action":"shell","resource":"*","effect":"ask"});
    let permissions = |names: &[String]| {
        let mut rules = factory_opencode::session_permissions(false,None,&[],names,true).unwrap();
        rules.as_array_mut().unwrap().push(extra.clone());
        rules
    };
    assert!(mcp_permission_change(&old,&new,Some(&permissions(&old)),Some(&permissions(&new))));
    assert!(mcp_permission_change(&old,&[],Some(&permissions(&old)),Some(&permissions(&[]))));
    let mut guarded = Some(permissions(&old));
    prepend_mcp_denials(&mut guarded, &managed_mcp_denials());
    assert!(mcp_permission_change(&old,&[],guarded.as_ref(),Some(&permissions(&[]))));
    assert!(!mcp_permission_change(&old,&new,Some(&permissions(&new)),Some(&permissions(&new))));
    let mut unrelated = permissions(&old);
    unrelated.as_array_mut().unwrap().pop();
    assert!(!mcp_permission_change(&old,&new,Some(&unrelated),Some(&permissions(&new))));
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
    let next = QueuedSessionPrompt { sequence: 17, input: factory_protocol::PromptSession {
        request_id: RequestId::new(), prompt: "Arrived at turn completion".into(),
        images: vec![], files: vec![],
    }};
    let expected = next.clone();
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let fail_request = fail.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let app = Router::new().route("/v1/runners/{runner}/commands/{command}/prompt-queue",
        post(move |Json(poll): Json<SessionPromptQueuePoll>| {
            let expected = expected.clone();
            let failed = fail_request.swap(false, Ordering::SeqCst);
            observed.fetch_add(1, Ordering::SeqCst);
            async move {
                if failed { return StatusCode::SERVICE_UNAVAILABLE.into_response(); }
                assert_eq!(poll.ownership_epoch, 1);
                assert!(poll.after == 0 || poll.after == expected.sequence);
                // This is the transaction boundary: an arrival before the
                // seal must be returned even when sealing was requested.
                Json(if poll.after == 0 { Some(expected) } else { None }).into_response()
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let factory = FactoryClient::new(&format!("http://{}", listener.local_addr().unwrap()), &"t".repeat(32)).unwrap();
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
    assert!(seal_followups(&factory, registration, &record).await.is_err(),
        "A failed poll must not authorize completion");
    assert!(!seal_followups(&factory, registration, &record).await.unwrap(),
        "An accepted prompt racing with completion keeps the command alive");
    let queued = poll_followup(&factory, registration, &record, false).await.unwrap().unwrap();
    assert_eq!(queued.input.request_id, next.input.request_id, "Retry returns the same request");
    record.agent.as_mut().unwrap().queued_prompt = Some((queued.sequence, queued.input.request_id));
    // The serialized execution is the journal's restart state. Inbox
    // delivery remains independently recoverable by the native wake test.
    let restarted: Record = serde_json::from_slice(&serde_json::to_vec(&record).unwrap()).unwrap();
    assert!(poll_followup(&factory, registration, &restarted, false).await.unwrap().is_none());
    assert!(seal_followups(&factory, registration, &restarted).await.unwrap());
    assert_eq!(calls.load(Ordering::SeqCst), 5);
    server.abort();
}

#[tokio::test]
async fn followup_resumes_after_turn_end_and_restart_without_resubmitting() {
    use axum::{extract::Path, http::StatusCode, routing::{get, patch, post}};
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
        .route("/api/session/active", get({
            let native = native.clone();
            move || { let active = native.lock().unwrap().active; async move {
                Json(json!({"data":if active { json!({"ses_test":{}}) } else { json!({}) }}))
            }}
        }))
        .route("/api/session/ses_test/inbox", get({
            let native = native.clone();
            move || { let inbox = native.lock().unwrap().inbox.clone(); async move {
                Json(json!({"data":inbox}))
            }}
        }))
        .route("/api/session/ses_test/form", get(||async {Json(json!({"data":[]}))}))
        .route("/api/session/ses_test/permission", get(||async {Json(json!({"data":[]}))}))
        .route("/api/session/ses_test/prompt", post({
            let native = native.clone();
            move |Json(body): Json<serde_json::Value>| async move {
                let mut state = native.lock().unwrap();
                let item = state.inbox.iter().find(|item| item["id"] == body["id"])
                    .expect("Wake must reconcile an existing prompt").clone();
                assert_eq!(item["payload"]["text"], body["text"]);
                assert_eq!(body["resume"], true);
                state.wakes += 1;
                state.active = true;
                Json(json!({"data":item}))
            }
        }))
        .route("/api/session/ses_test/message/{id}", get({
            let native = native.clone();
            move |Path(id): Path<String>| { let item = native.lock().unwrap().delivered.iter()
                .find(|m| m["id"] == id).cloned(); async move {
                match item {
                    Some(item) => Json(json!({"data":item})).into_response(),
                    None => StatusCode::NOT_FOUND.into_response(),
                }
            }}
        }))
        .route("/api/session/ses_test/inbox/{id}", patch({
            let native = native.clone();
            move |Path(id): Path<String>, Json(body): Json<serde_json::Value>| async move {
                assert_eq!(body, json!({"delivery":"steer"}));
                let mut state = native.lock().unwrap();
                assert!(!state.active, "Normal Send must not steer an active turn");
                state.patches += 1;
                if std::mem::take(&mut state.fail_before) { return StatusCode::SERVICE_UNAVAILABLE; }
                let index = state.inbox.iter().position(|m| m["id"] == id).unwrap();
                if state.inbox[index]["delivery"] == "steer" { return StatusCode::CONFLICT; }
                if std::mem::take(&mut state.deliver_race) {
                    let item = state.inbox.remove(index);
                    state.delivered.push(item);
                    return StatusCode::NOT_FOUND;
                }
                state.inbox[index]["delivery"] = json!("steer");
                if std::mem::take(&mut state.fail_after) { return StatusCode::SERVICE_UNAVAILABLE; }
                state.active = true;
                StatusCode::NO_CONTENT
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let registration = dir.path().join("registration.json");
    std::fs::write(&registration, json!({"url":format!("http://{}", listener.local_addr().unwrap()),
        "password":"test"}).to_string()).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_registration(&registration).unwrap();
    assert!(resume_followups(&client, "ses_test", 0).await.unwrap());
    assert_eq!(native.lock().unwrap().patches, 0, "Queue during the running turn");
    // The turn finishes after admission. The durable inbox, not a local
    // notification or the last assistant response, drives the next step.
    native.lock().unwrap().active = false;
    assert!(resume_followups(&client, "ses_test", 1).await.unwrap());
    assert_eq!(native.lock().unwrap().patches, 0, "Expose real forms without bypassing them");
    native.lock().unwrap().fail_before = true;
    assert!(resume_followups(&client, "ses_test", 0).await.is_err());
    native.lock().unwrap().fail_after = true;
    assert!(resume_followups(&client, "ses_test", 0).await.is_err());
    drop(client);
    let client = OpenCodeClient::from_registration(&registration).unwrap();
    assert!(resume_followups(&client, "ses_test", 0).await.unwrap());
    {
        let mut state = native.lock().unwrap();
        assert_eq!(state.patches, 2, "Only queue -> steer is a native transition");
        assert_eq!(state.wakes, 1, "A lost transition receipt resumes the existing prompt by ID");
        assert_eq!(state.inbox[1]["id"], first);
        assert_eq!(state.inbox[2]["delivery"], "queue", "Do not promote later prompts");
        let item = state.inbox.remove(1);
        state.delivered.push(item);
        state.active = false;
        state.deliver_race = true;
    }
    assert!(resume_followups(&client, "ses_test", 0).await.unwrap(),
        "Delivery between inbox read and PATCH is reconciled by the same message ID");
    assert!(!resume_followups(&client, "ses_test", 0).await.unwrap());
    assert_eq!(native.lock().unwrap().delivered.len(), 2);
    server.abort();
}

#[tokio::test]
async fn followup_queues_by_default_and_only_explicit_steering_promotes_it() {
    use axum::{extract::Path, http::StatusCode, routing::{get, patch, post}};
    let dir = tempfile::tempdir().unwrap();
    let input = factory_protocol::PromptSession {
        request_id: RequestId::new(), prompt: "Follow up".into(), images: vec![],
        files: vec![PromptFile::from_bytes("clip.mkv".into(), b"Details").unwrap(),
            PromptFile::from_bytes("notes.txt".into(), b"Context").unwrap()],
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
        .route("/api/session/ses_test/inbox", get(move || {
            let mut data = vec![json!({"type":"user", "id":other_id, "delivery":"queue"})];
            data.extend(inbox.lock().unwrap().iter().cloned());
            async move { Json(json!({"data":data})) }
        }))
        .route("/api/session/ses_test/message/{id}", get(|| async { StatusCode::NOT_FOUND }))
        .route("/api/session/ses_test/interrupt", post(move |axum::extract::Query(query): axum::extract::Query<std::collections::BTreeMap<String, String>>| {
            assert_eq!(query.get("resume").map(String::as_str), Some("false"));
            stop_count.fetch_add(1, Ordering::SeqCst);
            async { Json(json!({"data":{"interrupted":true}})) }
        }))
        .route("/api/session/ses_test/inbox/{id}", patch(move |Path(id): Path<String>, Json(body): Json<serde_json::Value>| async move {
            let mut guard = update_inbox.lock().unwrap();
            let item = guard.as_mut().unwrap();
            assert_eq!(item["id"], id);
            assert_eq!(item["delivery"], "queue", "Do not repeat a confirmed promotion");
            assert_eq!(observed_stops.load(Ordering::SeqCst), 0, "Steering must not abort the current model or tool step");
            assert_eq!(body, json!({"delivery":"steer"}));
            item["delivery"] = body["delivery"].clone();
            StatusCode::SERVICE_UNAVAILABLE // Native state changed, but the reply was lost.
        }))
        .route("/api/session/ses_test/prompt", post(move |Json(body): Json<serde_json::Value>| async move {
            assert_eq!(body["id"], expected);
            assert_eq!(body["delivery"], "queue");
            assert_eq!(body["files"].as_array().unwrap().len(), 1);
            assert_eq!(body["files"][0]["name"], "notes.txt");
            assert!(body["text"].as_str().unwrap().contains("00.mkv"));
            assert!(body["metadata"]["factory_files"].is_string());
            let mut inbox = projected.lock().unwrap();
            assert!(inbox.is_none(), "An admitted prompt must not be submitted again");
            *inbox = Some(json!({"type":"user","id":expected,"delivery":"queue","payload":body}));
            StatusCode::SERVICE_UNAVAILABLE
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let registration = dir.path().join("registration.json");
    std::fs::write(&registration, json!({"url":format!("http://{}", listener.local_addr().unwrap()),"password":"test"}).to_string()).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_registration(&registration).unwrap();
    let next = QueuedSessionPrompt { sequence: 1, input };
    crate::workspace::git(dir.path(), &["init"]).unwrap();
    let command = CommandId::new();
    let prompt = crate::input_files::prepare(dir.path(), command, &next.input.prompt, &next.input.files).unwrap();
    assert!(deliver_followup(&client, "ses_test", &next, &prompt).await.is_err());
    deliver_followup(&client, "ses_test", &next, &prompt).await.unwrap();
    let inbox = client.session_items("ses_test", "inbox").await.unwrap();
    assert_eq!(inbox[0]["delivery"], "queue");
    assert_eq!(inbox[1]["delivery"], "queue", "Retrying normal Send must not promote the prompt");
    // Explicit steering remains separate from the prompt box's normal Send.
    assert!(steer_followup(&client, "ses_test", next.input.request_id).await.is_err());
    steer_followup(&client, "ses_test", next.input.request_id).await.unwrap();
    deliver_followup(&client, "ses_test", &next, &prompt).await.unwrap();
    let inbox = client.session_items("ses_test", "inbox").await.unwrap();
    assert_eq!(inbox[0]["delivery"], "queue", "The other prompt retains its normal delivery");
    assert_eq!(inbox[1]["delivery"], "steer");
    assert_eq!(interrupts.load(Ordering::SeqCst), 0, "Neither Send nor explicit steering may interrupt");
    server.abort();
}

#[tokio::test]
async fn prompt_delivery_reconciles_identity_withdrawal_races_and_native_resume() {
    use axum::{extract::{Path,State,Query}, http::StatusCode, response::IntoResponse, routing::{get,patch,post}};
    #[derive(Default)]
    struct Native {
        inbox:Vec<serde_json::Value>, messages:Vec<serde_json::Value>,
        lose_patch:bool, consume_patch:bool, consume_delete:bool, interrupts:usize,
    }
    type Shared=Arc<std::sync::Mutex<Native>>;
    let native:Shared=Arc::default();
    let mut state=PromptDeliveryState {
        sequence:1,prompt:"same input".into(),attachments:vec!["notes.txt".into()],
        command_id:CommandId::new(),prompt_request_id:RequestId::new(),operation_id:RequestId::new(),
        requested:PromptDelivery::Steer,actual:"queue".into(),pending:true,error:None,interrupt_dispatched:false,
    };
    let id=queued_prompt_message_id(state.prompt_request_id);
    let other=queued_prompt_message_id(RequestId::new());
    native.lock().unwrap().inbox=vec![
        json!({"id":id,"type":"user","delivery":"queue","payload":{"text":"same input"}}),
        json!({"id":other,"type":"user","delivery":"queue"}),
    ];
    let app=Router::new()
        .route("/api/session/ses_test/inbox",get(|State(s):State<Shared>|async move{
            Json(json!({"data":s.lock().unwrap().inbox}))
        }))
        .route("/api/session/ses_test/message/{id}",get(|State(s):State<Shared>,Path(id):Path<String>|async move{
            let state=s.lock().unwrap();
            if let Some(message)=state.messages.iter().find(|m|m["id"]==id) {
                Json(json!({"data":message})).into_response()
            }else{StatusCode::NOT_FOUND.into_response()}
        }))
        .route("/api/session/ses_test/inbox/{id}",patch(|State(s):State<Shared>,Path(id):Path<String>,Json(body):Json<serde_json::Value>|async move{
            let mut state=s.lock().unwrap();
            let Some(index)=state.inbox.iter().position(|m|m["id"]==id)else{return StatusCode::NOT_FOUND.into_response()};
            if state.consume_patch {
                state.consume_patch=false;
                let item=state.inbox.remove(index);state.messages.push(item);
                return StatusCode::NOT_FOUND.into_response();
            }
            state.inbox[index]["delivery"]=body["delivery"].clone();
            if std::mem::take(&mut state.lose_patch) {StatusCode::SERVICE_UNAVAILABLE.into_response()}
            else {Json(json!({"data":state.inbox[index]})).into_response()}
        }).delete(|State(s):State<Shared>,Path(id):Path<String>|async move{
            let mut state=s.lock().unwrap();
            if let Some(index)=state.inbox.iter().position(|m|m["id"]==id){
                let item=state.inbox.remove(index);
                if std::mem::take(&mut state.consume_delete){state.messages.push(item);}
            }
            Json(json!({"data":true}))
        }))
        .route("/api/session/ses_test/interrupt",post(|State(s):State<Shared>,Query(query):Query<std::collections::BTreeMap<String,String>>|async move{
            assert_eq!(query.get("resume").map(String::as_str),Some("true"));
            let mut state=s.lock().unwrap();state.interrupts+=1;
            let mut i=0;
            while i<state.inbox.len(){
                if state.inbox[i]["delivery"]=="steer" {let item=state.inbox.remove(i);state.messages.push(item);}
                else {i+=1;}
            }
            Json(json!({"data":{"interrupted":true}}))
        })).with_state(native.clone());
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir=tempfile::tempdir().unwrap();
    let registration=dir.path().join("registration.json");
    std::fs::write(&registration,json!({"url":format!("http://{}",listener.local_addr().unwrap()),"password":"test"}).to_string()).unwrap();
    let server=tokio::spawn(async move{axum::serve(listener,app).await.unwrap()});
    let client=OpenCodeClient::from_registration(&registration).unwrap();
    native.lock().unwrap().lose_patch=true;
    assert!(reconcile_prompt_delivery(&client,"ses_test",&mut state).await.is_err());
    reconcile_prompt_delivery(&client,"ses_test",&mut state).await.unwrap();
    assert_eq!(state.actual,"steer");assert!(!state.pending);
    assert_eq!(native.lock().unwrap().interrupts,0,"Steering never interrupts model/tools");
    assert_eq!(native.lock().unwrap().inbox[0]["id"],id);
    state.requested=PromptDelivery::Queue;state.pending=true;
    reconcile_prompt_delivery(&client,"ses_test",&mut state).await.unwrap();
    assert_eq!(state.actual,"queue");
    state.requested=PromptDelivery::Steer;state.pending=true;
    native.lock().unwrap().consume_patch=true;
    reconcile_prompt_delivery(&client,"ses_test",&mut state).await.unwrap();
    assert_eq!(state.actual,"delivered");assert!(state.error.is_some());
    assert_eq!(native.lock().unwrap().messages.len(),1);
    // A withdrawal racing consumption keeps the existing chat message.
    {
        let mut n=native.lock().unwrap();let item=n.messages.pop().unwrap();n.inbox.insert(0,item);n.consume_delete=true;
    }
    state.requested=PromptDelivery::Cancel;state.pending=true;
    reconcile_prompt_delivery(&client,"ses_test",&mut state).await.unwrap();
    assert_eq!(state.actual,"delivered");assert!(state.error.as_ref().unwrap().contains("withdrawal"));
    assert_eq!(native.lock().unwrap().messages.len(),1);
    {
        let mut n=native.lock().unwrap();let item=n.messages.pop().unwrap();n.inbox.insert(0,item);
    }
    state.pending=true;state.error=None;
    reconcile_prompt_delivery(&client,"ses_test",&mut state).await.unwrap();
    assert_eq!(state.actual,"cancelled");assert!(!state.pending);
    assert!(native.lock().unwrap().messages.is_empty());
    // A lost DELETE receipt is reconciled as withdrawn, never re-submitted.
    reconcile_prompt_delivery(&client,"ses_test",&mut state).await.unwrap();
    assert_eq!(state.actual,"cancelled");
    state.actual="preparing".into();state.pending=true;
    reconcile_prompt_delivery(&client,"ses_test",&mut state).await.unwrap();
    assert_eq!(state.actual,"cancelled","Withdrawal before native admission never submits the prompt");
    native.lock().unwrap().inbox.insert(0,json!({"id":id,"type":"user","delivery":"queue"}));
    state.requested=PromptDelivery::Steer;state.pending=true;
    reconcile_prompt_delivery(&client,"ses_test",&mut state).await.unwrap();
    client.interrupt_and_resume("ses_test").await.unwrap();
    assert_eq!(native.lock().unwrap().interrupts,1);
    assert_eq!(native.lock().unwrap().inbox[0]["id"],other,"Normal queue input stays waiting on resume");
    state.interrupt_dispatched=true;
    let restarted:PromptDeliveryState=serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert!(restarted.interrupt_dispatched);
    assert_eq!(restarted.operation_id,state.operation_id);
    assert_eq!(queued_prompt_message_id(restarted.prompt_request_id),id);
    assert_eq!(native.lock().unwrap().messages.len(),1);
    server.abort();
}

#[test]
fn prompt_delivery_withdrawal_blocks_wake_and_interrupt_dispatch_survives_restart() {
    let mut state=PromptDeliveryState {
        sequence:2,prompt:"same input".into(),attachments:vec![],command_id:CommandId::new(),
        prompt_request_id:RequestId::new(),operation_id:RequestId::new(),requested:PromptDelivery::Cancel,
        actual:"queue".into(),pending:true,error:Some("DELETE returned HTTP 503; retrying".into()),
        interrupt_dispatched:false,
    };
    assert!(!prompt_delivery_allows_wake(&[state.clone()],2),"Do not automatically execute input while withdrawal retries");
    assert!(prompt_delivery_allows_wake(&[state.clone()],1),"A not-yet-admitted withdrawal must reach the admission skip path");
    for actual in ["delivered","cancelled"] {
        state.actual=actual.into();
        assert!(prompt_delivery_allows_wake(&[state.clone()],2));
    }
    state.actual="steer".into();state.requested=PromptDelivery::Interrupt;
    assert!(should_dispatch_prompt_interrupt(&state));
    state.interrupt_dispatched=true;
    let restored:PromptDeliveryState=serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert!(!should_dispatch_prompt_interrupt(&restored),"Never interrupt already resumed work again after restart");
    state.interrupt_dispatched=false;state.pending=false;
    assert!(!should_dispatch_prompt_interrupt(&state),"A completed one-shot action never becomes a persistent queue mode");
}

#[test]
fn a_form_reply_cannot_complete_an_intent_with_an_old_or_empty_response() {
    let old = json!({"time":{"created":499,"completed":505}});
    let fresh = json!({"time":{"created":502,"completed":510}});
    assert!(!final_response_follows_form(&old, "Before the answer", Some(500)));
    assert!(!final_response_follows_form(&fresh, " \n", Some(500)));
    assert!(!final_response_follows_form(&json!({}), "No timestamp", Some(500)));
    assert!(final_response_follows_form(&fresh, "Continued after your answer", Some(500)));
    assert!(final_response_follows_form(&old, "No question in this turn", None));
}

#[test]
fn archived_continuation_can_narrow_known_legacy_skill_permissions_only() {
    let mut spec = AgentSpec {
        factory_handoff: false,
        user_prompt: None,
        discussion: false,
        defer_publication: false,
        manual_turn: false,
        repo_skills: Some(vec![]), factory_skills: vec![], local_mcps: vec![], remote_mcps: vec![],
        files: vec![], images: vec![], role: String::new(), review_of: None, review_source: None, read_only: false,
        continuation: Some(SessionContinuation {
            root_command_id: CommandId::new(), previous_command_id: CommandId::new(),
        }),
        prompt: String::new(), profile: ExecutionProfile::default(),
    };
    let old = factory_opencode::session_permissions(false, None, &[], &[], true);
    assert!(continuation_permission_upgrade(&spec, &[], &[], old.as_ref()));
    assert!(continuation_permission_upgrade(&spec, &[], &[], None));
    let unrelated = json!([{"action":"shell","resource":"*","effect":"allow"}]);
    assert!(!continuation_permission_upgrade(&spec, &[], &[], Some(&unrelated)));
    let current = factory_opencode::session_permissions(false, Some(&[]), &[], &[], true);
    assert!(!continuation_permission_upgrade(&spec, &[], &[], current.as_ref()));
    spec.factory_handoff = true;
    assert!(continuation_permission_upgrade(&spec, &[], &[], current.as_ref()));
    assert!(!continuation_permission_upgrade(&spec, &[], &[], Some(&unrelated)));
    spec.factory_handoff = false;
    spec.repo_skills = Some(vec!["new-skill".into()]);
    assert!(!continuation_permission_upgrade(&spec, &[], &[], old.as_ref()));
    spec.continuation = None;
    assert!(!continuation_permission_upgrade(&spec, &[], &[], None));
}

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
    let args = Args::try_parse_from(["factory-runner","--id",&runner.to_string(),"--name","test",
        "--workspace-root",root.to_str().unwrap()]).unwrap();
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
        assert!(failed.summary.contains("Runner-Projektrepository fehlt"), "Report the missing Runner repository, not a personal path prerequisite");
        assert!(record.agent.is_none(), "No session or prompt may have been attempted");
        assert!(!missing.exists(), "Never create a replacement checkout");
        assert!(!crate::workspace::has_plan(&journal, &record.command).unwrap());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn new_chat_resolves_runner_main_and_delivers_without_intent_preparation_or_factory_metadata() {
    use clap::Parser;
    use std::sync::Mutex;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("runner root");
    let runner = RunnerId::new();
    let project = ProjectId::new();
    let cache = crate::project_sync::repo(&root, project).unwrap();
    crate::project_sync::init(&cache, "").unwrap();
    let tree = crate::workspace::git(&cache, &["mktree"]).unwrap();
    let commit = crate::workspace::git_env(&cache, &["commit-tree", &tree, "-m", "fixture"], &[
        ("GIT_AUTHOR_NAME", "Test"), ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
        ("GIT_COMMITTER_NAME", "Test"), ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
    ]).unwrap();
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
    std::fs::write(&registration, serde_json::to_vec(&json!({"url":endpoint,"password":"test"})).unwrap()).unwrap();
    let journal = Journal::open(&dir.path().join("journal"), "http://127.0.0.1:1", runner).unwrap();
    let mut record = journal.receive(command).unwrap();
    let main = crate::workspace::chat_workspace(&journal, &record.command, &root).unwrap();
    let checkout = std::path::Path::new(&main.path);
    std::fs::write(checkout.join("dirty.txt"), "existing changes").unwrap();
    let args = Args::try_parse_from(["factory-runner","--id",&runner.to_string(),"--name","test",
        "--workspace-root",root.to_str().unwrap(),
        "--opencode-registration",registration.to_str().unwrap()]).unwrap();
    let mut checked = None;
    let startup = crate::startup::Updates::default();
    let mut observed = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        for _ in 0..3 {
            observed.push(step_with_startup(&journal, &mut record, &args, None, &startup, &mut checked).await.unwrap());
        }
    }).await.expect("A new Chat cannot wait for another session, Factory preparation or MCPs");
    assert_eq!(observed[0].summary, SESSION_CREATED_WITHOUT_PROMPT);
    assert_eq!(observed[1].phase, AgentPhase::Running);
    assert_eq!(observed[2].phase, AgentPhase::Succeeded);
    assert_eq!(observed[2].summary, "Hello back");
    assert_eq!(prompts.load(Ordering::SeqCst), 1);
    assert!(unexpected.lock().unwrap().is_empty(), "Only this session's native endpoints may be requested");
    assert!(!crate::workspace::has_plan(&journal, &record.command).unwrap());
    assert!(record.checkpoint.is_none());
    assert_eq!(record.agent.as_ref().unwrap().workspace, main);
    assert_eq!(crate::workspace::git(checkout, &["rev-parse", "HEAD"]).unwrap(), commit);
    assert_eq!(std::fs::read_to_string(checkout.join("dirty.txt")).unwrap(), "existing changes");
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
    desired.as_array_mut().unwrap().splice(1..1, chat_analysis_permissions());
    assert!(legacy_chat_permissions(&spec, Some(&legacy), Some(&desired)));
    let mut pre_admin=desired.clone();
    pre_admin.as_array_mut().unwrap().retain(|rule|
        !factory_protocol::chat_admin::TOOLS.iter().any(|name|rule["action"]==*name));
    assert!(legacy_chat_permissions(&spec,Some(&pre_admin),Some(&desired)));
    pre_admin.as_array_mut().unwrap().push(json!({"action":"factory_admin_manage","resource":"*","effect":"deny"}));
    assert!(!legacy_chat_permissions(&spec,Some(&pre_admin),Some(&desired)));
    let mut custom = legacy.clone();
    custom.as_array_mut().unwrap().push(json!({"action":"factory_release_detail","resource":"*","effect":"deny"}));
    assert!(!legacy_chat_permissions(&spec, Some(&custom), Some(&desired)));
    let rules = chat_analysis_permissions();
    for action in ["factory_release_detail", "factory_server_logs", "factory_runner_logs",
        "factory_list_runners", "factory_project_knowledge", "factory_read_value",
        "factory_admin_context", "factory_admin_manage"] {
        assert!(rules.iter().any(|rule| rule["action"] == action && rule["effect"] == "allow"));
    }
    for action in ["factory_*", "factory_start_release", "factory_intent_action",
        "factory_publish_github_release", "shell"] {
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
    legacy.as_array_mut().unwrap().insert(0, json!({"action":"question","resource":"*","effect":"deny"}));
    assert!(legacy_chat_permissions(&spec, Some(&legacy), Some(&desired)));
    legacy.as_array_mut().unwrap().push(json!({"action":"shell","resource":"*","effect":"deny"}));
    assert!(!legacy_chat_permissions(&spec, Some(&legacy), Some(&desired)), "Do not replace native user permissions");
    legacy.as_array_mut().unwrap().pop();
    spec.continuation = None;
    assert!(!legacy_chat_permissions(&spec, Some(&legacy), Some(&desired)));
}

#[derive(Clone)]
struct Fake {
    command: RunnerCommand,
    mode: Arc<AtomicUsize>,
    posts: Arc<AtomicUsize>,
    info_reads: Arc<AtomicUsize>,
}
