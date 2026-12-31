use super::*;
use axum::{
    extract::{Request, State},
    response::IntoResponse,
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct Delivery {
    pending: factory_protocol::directs::SessionSelectionUpdate,
    model: Arc<Mutex<Value>>,
    events: Arc<Mutex<Vec<&'static str>>>,
    settled: Arc<Mutex<bool>>,
    confirm: bool,
}

async fn api(State(state): State<Delivery>, request: Request) -> axum::response::Response {
    let path = request.uri().path().to_owned();
    if path.ends_with("/selection") {
        let bytes = axum::body::to_bytes(request.into_body(), 65536)
            .await
            .unwrap();
        let poll: factory_protocol::directs::SessionSelectionPoll =
            serde_json::from_slice(&bytes).unwrap();
        if let Some(settled) = poll.settled {
            assert_eq!(settled, state.pending.request_id);
            assert_eq!(state.model.lock().unwrap()["id"], "fast");
            state.events.lock().unwrap().push("acknowledged");
            *state.settled.lock().unwrap() = true;
        }
        let pending = (!*state.settled.lock().unwrap()).then_some(state.pending);
        return Json(pending).into_response();
    }
    if path == "/api/session/ses_selection/model" && request.method() == "POST" {
        let bytes = axum::body::to_bytes(request.into_body(), 65536)
            .await
            .unwrap();
        let input: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            input["model"],
            json!({"providerID":"openai","id":"fast","variant":"low"})
        );
        state.events.lock().unwrap().push("native-switch");
        if state.confirm {
            *state.model.lock().unwrap() = input["model"].clone();
        }
        return axum::http::StatusCode::NO_CONTENT.into_response();
    }
    if path == "/api/session/ses_selection" && request.method() == "GET" {
        state.events.lock().unwrap().push("native-receipt");
        return Json(json!({"data":{"id":"ses_selection","model":*state.model.lock().unwrap()}}))
            .into_response();
    }
    panic!(
        "Unexpected request, including any interrupt: {} {}",
        request.method(),
        path
    );
}

async fn delivery_case(confirm: bool) {
    let state = Delivery {
        pending: factory_protocol::directs::SessionSelectionUpdate {
            request_id: RequestId::new(),
            model: factory_protocol::models::ModelSelection {
                access_id: "openai".into(),
                model_id: "fast".into(),
            },
            reasoning_variant: Some("low".into()),
        },
        model: Arc::new(Mutex::new(json!({"providerID":"openai","id":"base"}))),
        events: Arc::new(Mutex::new(vec![])),
        settled: Arc::new(Mutex::new(false)),
        confirm,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(api).with_state(state.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let factory = FactoryClient::new(&endpoint, &"t".repeat(32)).unwrap();
    let client = OpenCodeClient::from_credentials(endpoint, "test".into()).unwrap();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    }))
    .unwrap();
    deliver_selection(
        &factory,
        RegistrationId::new(),
        &command,
        &client,
        "ses_selection",
    )
    .await;
    assert_eq!(*state.settled.lock().unwrap(), confirm);
    let expected = if confirm {
        vec!["native-switch", "native-receipt", "acknowledged"]
    } else {
        vec!["native-switch", "native-receipt"]
    };
    assert_eq!(*state.events.lock().unwrap(), expected);
    server.abort();
}

#[tokio::test]
async fn live_selection_acknowledges_only_after_native_receipt_without_interrupting() {
    delivery_case(true).await;
}

#[tokio::test]
async fn live_selection_keeps_delivery_pending_when_native_ignores_the_switch() {
    delivery_case(false).await;
}
