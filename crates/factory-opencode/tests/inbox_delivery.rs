use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, patch, post},
    Json, Router,
};
use factory_opencode::OpenCodeClient;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Native {
    item: Option<Value>,
    admissions: usize,
    wakes: usize,
    patches: usize,
    consume_on_patch: bool,
    deny_patch: bool,
}

// Match OpenCode 2.4.1: PATCH only changes queue <-> steer; POST with
// the same user ID reconciles admission and wakes unless resume=false.
#[tokio::test]
async fn staged_chat_delivery_and_restart_recovery_obey_native_transitions() {
    for scenario in ["new", "legacy_steer", "consumed", "patch_race", "denied"] {
        let native = Arc::new(Mutex::new(Native {
            consume_on_patch: scenario == "patch_race",
            deny_patch: scenario == "denied",
            ..Native::default()
        }));
        let router = Router::new()
            .route("/api/session/ses_chat/message/msg_chat", get(|| async { StatusCode::NOT_FOUND }))
            .route("/api/session/active", get(|| async { Json(json!({"data":{}})) }))
            .route("/api/session/ses_chat/form", get(|| async { Json(json!({"data":[]})) }))
            .route("/api/session/ses_chat/permission", get(|| async { Json(json!({"data":[]})) }))
            .route("/api/session/ses_chat/inbox", get(|State(n): State<Arc<Mutex<Native>>>| async move {
                Json(json!({"data": n.lock().unwrap().item.iter().collect::<Vec<_>>()}))
            }))
            .route("/api/session/ses_chat/prompt", post(|State(n): State<Arc<Mutex<Native>>>, Json(body): Json<Value>| async move {
                let mut n = n.lock().unwrap();
                assert_eq!(body["id"], "msg_chat");
                if n.item.is_none() {
                    n.admissions += 1;
                    let mut payload = body.clone();
                    for field in ["id", "delivery", "resume"] { payload.as_object_mut().unwrap().remove(field); }
                    n.item = Some(json!({"id":body["id"],"type":"user","delivery":body["delivery"],"payload":payload}));
                }
                assert_eq!(n.item.as_ref().unwrap()["payload"]["text"], body["text"]);
                for (field, value) in n.item.as_ref().unwrap()["payload"].as_object().unwrap() {
                    assert_eq!(&body[field], value, "Wake must preserve native payload fields");
                }
                if body["resume"] != false { n.wakes += 1; }
                Json(json!({"data":n.item}))
            }))
            .route("/api/session/ses_chat/inbox/msg_chat", patch(|State(n): State<Arc<Mutex<Native>>>, Json(body): Json<Value>| async move {
                let mut n = n.lock().unwrap();
                n.patches += 1;
                if n.deny_patch { return StatusCode::FORBIDDEN.into_response(); }
                if n.consume_on_patch { n.item = None; }
                let Some(item) = n.item.as_mut() else { return StatusCode::CONFLICT.into_response() };
                if item["delivery"] == body["delivery"] { return StatusCode::CONFLICT.into_response(); }
                item["delivery"] = body["delivery"].clone();
                if body["delivery"] == "steer" { n.wakes += 1; }
                StatusCode::NO_CONTENT.into_response()
            }))
            .with_state(native.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = OpenCodeClient::from_credentials(
            format!("http://{}", listener.local_addr().unwrap()),
            "test".into(),
        )
        .unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        if scenario == "new" {
            assert!(client
                .reconcile_staged_prompt("ses_chat", "msg_chat", "hello", &[], &[], true)
                .await
                .unwrap());
        } else {
            client
                .stage_materialized_prompt("ses_chat", "msg_chat", "hello", &[], &[])
                .await
                .unwrap();
        }
        {
            let mut n = native.lock().unwrap();
            assert_eq!(
                n.item.as_ref().unwrap()["delivery"],
                "queue",
                "Staging must permit queue -> steer"
            );
            assert_eq!(
                n.wakes, 0,
                "Cancellation must remain possible before execution"
            );
            if scenario == "legacy_steer" {
                let item = n.item.as_mut().unwrap();
                item["delivery"] = json!("steer");
                item["payload"]["files"] =
                    json!([{"uri":"data:text/plain;base64,dGVzdA==","name":"note.txt"}]);
                item["payload"]["metadata"] = json!({"custom":"preserved"});
            }
            if scenario == "consumed" {
                n.item = None;
            }
        }
        let result = client.steer_inbox_prompt("ses_chat", "msg_chat").await;
        if scenario == "denied" {
            assert!(result.unwrap_err().to_string().contains("403"));
        } else {
            assert_eq!(
                result.unwrap(),
                !matches!(scenario, "consumed" | "patch_race")
            );
            if matches!(scenario, "new" | "legacy_steer") {
                assert!(client
                    .steer_inbox_prompt("ses_chat", "msg_chat")
                    .await
                    .unwrap());
                assert_eq!(
                    native.lock().unwrap().wakes,
                    2,
                    "Restart wakes the existing input"
                );
            }
        }
        let n = native.lock().unwrap();
        assert_eq!(n.admissions, 1, "Never create a replacement prompt");
        assert_eq!(
            n.patches,
            usize::from(matches!(scenario, "new" | "patch_race" | "denied"))
        );
        server.abort();
    }
}
