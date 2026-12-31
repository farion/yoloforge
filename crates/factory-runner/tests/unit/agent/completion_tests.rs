use super::*;
use axum::{
    extract::{Request, State},
    response::IntoResponse,
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Native {
    prompts: Arc<Mutex<Vec<Value>>>,
    message: Arc<Mutex<Option<Value>>>,
}

async fn native(State(state): State<Native>, request: Request) -> axum::response::Response {
    if request.method() == "POST" && request.uri().path().ends_with("/prompt") {
        let bytes = axum::body::to_bytes(request.into_body(), 65536)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        let result = json!({"data":{"id":body["id"],"payload":{"text":body["text"]}}});
        state.prompts.lock().unwrap().push(body);
        return Json(result).into_response();
    }
    if request.uri().path().ends_with("/message/msg_handoff") {
        return match state.message.lock().unwrap().clone() {
            Some(message) => Json(json!({"data":message})).into_response(),
            None => axum::http::StatusCode::NOT_FOUND.into_response(),
        };
    }
    panic!(
        "Unexpected native request: {} {}",
        request.method(),
        request.uri()
    );
}

fn command() -> RunnerCommand {
    serde_json::from_value(json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"accepted", "created_unix_ms":1,
        "agent_spec":{"role":"implementer","factory_handoff":true,"defer_publication":true,
            "prompt":"Implement image zoom after architecture approval",
            "profile":ExecutionProfile::default()}
    }))
    .unwrap()
}

fn handoff(record: &Record, at: u64) -> crate::questions::Receipt {
    serde_json::from_value(json!({
        "question":{
            "id":QuestionId::new(), "command_id":record.command.id,
            "session_id":record.command.session_id(), "revision":1,
            "external":{"external_id":"per_handoff","kind":"permission","payload":{
                "id":"per_handoff","sessionID":record.command.session_id(),
                "action":FACTORY_HANDOFF_ACTION,
                "source":{"type":"tool","messageID":"msg_handoff","id":"call_handoff"},
                "resources":["call_handoff"],"metadata":{"factory_handoff":{}}
            }},
            "state":"answered","answer":{"decision":"once"},"answer_request":RequestId::new()
        },
        "delivery_request":RequestId::new(),"state":"answered","reported":true,
        "answered_at_ms":at,"reply_started_at_ms":at
    }))
    .unwrap()
}

fn form(record: &Record, at: u64) -> crate::questions::Receipt {
    let mut value = serde_json::to_value(handoff(record, at)).unwrap();
    value["question"]["external"] = json!({
        "external_id":"frm_architecture","kind":"form","payload":{"sessionID":record.command.session_id()}
    });
    value["question"]["answer"] =
        json!({"response":"Was ist das Risiko? Sind die Sachen Open Source?"});
    serde_json::from_value(value).unwrap()
}

fn completed_message() -> Value {
    json!({"id":"msg_handoff","type":"assistant","time":{"created":200},
        "content":[{"type":"tool","id":"call_handoff","name":FACTORY_HANDOFF_ACTION,
            "state":{"status":"completed","input":{}}}]})
}

fn session() -> Value {
    json!({"permissions":[{"action":FACTORY_HANDOFF_ACTION,"resource":"*","effect":"ask"}]})
}

#[tokio::test]
async fn custom_followup_keeps_automatic_implementation_open_until_current_handoff() {
    let state = Native::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(native).with_state(state.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_credentials(endpoint.clone(), "test".into()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let command = command();
    assert!(agent_can_handoff(&command));
    let journal = Journal::open(&path, "http://localhost:7432", command.runner_id).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.agent = Some(
        serde_json::from_value(json!({
            "workspace":{"path":"/prepared","branch":"test","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true
        }))
        .unwrap(),
    );
    record.replies.insert(RequestId::new(), form(&record, 150));
    let answer = json!({"id":"msg_explanation","type":"assistant",
        "content":[{"type":"text","text":"Beide sind Open Source. Die Architekturfreigabe steht noch aus."}]});
    let result = continue_without_handoff(
        &client,
        &journal,
        &mut record,
        Some(100.0),
        &answer,
        &session(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        result.phase,
        AgentPhase::Running,
        "An explanation must never release Review"
    );
    assert!(!record.command.agent_spec.as_ref().unwrap().manual_turn);
    journal.save(&record).unwrap();
    drop(journal);
    let journal = Journal::open(&path, "http://localhost:7432", command.runner_id).unwrap();
    let mut record = journal.receive(command).unwrap();
    continue_without_handoff(
        &client,
        &journal,
        &mut record,
        Some(100.0),
        &answer,
        &session(),
    )
    .await
    .unwrap()
    .unwrap();
    {
        let prompts = state.prompts.lock().unwrap();
        assert_eq!(
            prompts[0], prompts[1],
            "Lost delivery/restart reuses one native message ID"
        );
        let text = prompts[0]["text"].as_str().unwrap();
        assert!(text.contains("question-Tool"));
        assert!(text.contains("Custom-Antwort ist nicht automatisch Zustimmung"));
        assert!(text.contains("Nach der Entscheidung automatisch umsetzen und testen"));
        assert!(text.contains("Keinen manuellen Modus"));
    }
    // Another explanatory answer remains in the same automatic implementation.
    let mut second = answer.clone();
    second["id"] = json!("msg_more_explanation");
    assert!(continue_without_handoff(
        &client,
        &journal,
        &mut record,
        Some(100.0),
        &second,
        &session()
    )
    .await
    .unwrap()
    .is_some());
    *state.message.lock().unwrap() = Some(completed_message());
    record
        .replies
        .insert(RequestId::new(), handoff(&record, 180));
    assert!(
        continue_without_handoff(
            &client,
            &journal,
            &mut record,
            Some(100.0),
            &second,
            &session()
        )
        .await
        .unwrap()
        .is_none(),
        "Actual handoff permits normal automatic snapshot and Review"
    );
    assert_eq!(state.prompts.lock().unwrap().len(), 3);
    // A later form answer or queued user prompt invalidates the old handoff.
    record.replies.insert(RequestId::new(), form(&record, 190));
    assert!(
        !crate::questions::completed_handoff(&client, &record, Some(100.0))
            .await
            .unwrap()
    );
    record
        .replies
        .insert(RequestId::new(), handoff(&record, 210));
    assert!(
        crate::questions::completed_handoff(&client, &record, Some(100.0))
            .await
            .unwrap()
    );
    assert!(
        !crate::questions::completed_handoff(&client, &record, Some(201.0))
            .await
            .unwrap()
    );
    assert!(!crate::questions::completed_handoff(&client, &record, None)
        .await
        .unwrap());
    record.replies.insert(RequestId::new(), form(&record, 220));
    record
        .replies
        .insert(RequestId::new(), handoff(&record, 230));
    assert!(
        !crate::questions::completed_handoff(&client, &record, Some(100.0))
            .await
            .unwrap(),
        "Late permission delivery must not revive a tool called before the latest form answer"
    );
    let mut fresh = completed_message();
    fresh["time"]["created"] = json!(240);
    *state.message.lock().unwrap() = Some(fresh);
    assert!(
        crate::questions::completed_handoff(&client, &record, Some(100.0))
            .await
            .unwrap()
    );
    // A native tool error, mismatched source, or ordinary permission cannot authorize Review.
    for pointer in [
        "/id",
        "/type",
        "/content/0/name",
        "/content/0/id",
        "/content/0/state/status",
        "/content/0/state/input",
    ] {
        let mut message = completed_message();
        message["time"]["created"] = json!(240);
        *message.pointer_mut(pointer).unwrap() = json!("different");
        *state.message.lock().unwrap() = Some(message);
        assert!(
            !crate::questions::completed_handoff(&client, &record, Some(100.0))
                .await
                .unwrap(),
            "{pointer}"
        );
    }
    let mut message = completed_message();
    message["time"]["created"] = json!(240);
    *state.message.lock().unwrap() = Some(message);
    let mut receipt = serde_json::to_value(handoff(&record, 250)).unwrap();
    receipt["state"] = json!("unknown");
    record.replies.clear();
    record.replies.insert(
        RequestId::new(),
        serde_json::from_value(receipt.clone()).unwrap(),
    );
    assert!(
        crate::questions::completed_handoff(&client, &record, Some(100.0))
            .await
            .unwrap(),
        "A lost HTTP acknowledgement is reconciled from the exact completed native tool"
    );
    for (pointer, value) in [
        ("/question/command_id", json!(CommandId::new())),
        ("/question/session_id", json!("ses_other")),
        ("/question/answer", json!({"decision":"always"})),
        ("/question/external/payload/action", json!("shell")),
        (
            "/question/external/payload/metadata/factory_handoff",
            json!({"target":"other"}),
        ),
        (
            "/question/external/payload/resources",
            json!(["different_tool"]),
        ),
        ("/state", json!("rejected")),
    ] {
        let mut other = receipt.clone();
        *other.pointer_mut(pointer).unwrap() = value;
        record.replies.clear();
        record
            .replies
            .insert(RequestId::new(), serde_json::from_value(other).unwrap());
        assert!(
            !crate::questions::completed_handoff(&client, &record, Some(100.0))
                .await
                .unwrap(),
            "{pointer}"
        );
    }
    // Missing handoff configuration is a concrete technical failure, not a
    // request for user approval, a successful turn or an endless repair loop.
    let result = continue_without_handoff(
        &client,
        &journal,
        &mut record,
        Some(100.0),
        &second,
        &json!({}),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(result.phase, AgentPhase::Failed);
    assert!(result.summary.contains("nicht eingerichtet"));
    assert_eq!(state.prompts.lock().unwrap().len(), 3);
    server.abort();
}

#[tokio::test]
async fn completion_guard_does_not_change_other_roles_or_manual_turns() {
    let client =
        OpenCodeClient::from_credentials("http://127.0.0.1:1".into(), "test".into()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let base = command();
    let journal = Journal::open(
        &dir.path().join("journal.db"),
        "http://localhost:7432",
        base.runner_id,
    )
    .unwrap();
    for variant in [
        "manual",
        "discussion",
        "reviewer",
        "direct",
        "legacy",
        "read_only",
    ] {
        let mut command = base.clone();
        command.id = CommandId::new();
        let spec = command.agent_spec.as_mut().unwrap();
        match variant {
            "manual" => spec.manual_turn = true,
            "discussion" => spec.discussion = true,
            "legacy" => spec.factory_handoff = false,
            "read_only" => spec.read_only = true,
            role => spec.role = role.into(),
        }
        let mut record = journal.receive(command).unwrap();
        assert!(
            continue_without_handoff(
                &client,
                &journal,
                &mut record,
                Some(100.0),
                &json!({}),
                &session()
            )
            .await
            .unwrap()
            .is_none(),
            "{variant}"
        );
    }
}
