use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use factory_opencode::OpenCodeClient;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct NativeSession {
    session: Arc<Mutex<Value>>,
    requests: Arc<Mutex<Vec<String>>>,
    patch_status: StatusCode,
    apply_update: bool,
    missing: bool,
}

#[tokio::test]
async fn cancel_inbox_prompt_only_removes_the_exact_pending_item() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let router = Router::new().route(
        "/api/session/{session}/inbox/{message}",
        axum::routing::delete({
            let requests = requests.clone();
            move |Path((session, message)): Path<(String, String)>, headers: HeaderMap| {
                let requests = requests.clone();
                async move {
                    assert_eq!(headers["authorization"], "Basic b3BlbmNvZGU6dGVzdA==");
                    requests.lock().unwrap().push((session, message));
                    StatusCode::NO_CONTENT
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let registration = directory.path().join("registration.json");
    std::fs::write(
        &registration,
        json!({
            "url":format!("http://{}", listener.local_addr().unwrap()),"password":"test",
        })
        .to_string(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = OpenCodeClient::from_registration(&registration).unwrap();
    client
        .cancel_inbox_prompt("ses_test", "msg_failed")
        .await
        .unwrap();
    assert!(client
        .cancel_inbox_prompt("ses_test", "../another")
        .await
        .is_err());
    assert_eq!(
        *requests.lock().unwrap(),
        vec![("ses_test".to_owned(), "msg_failed".to_owned())]
    );
    server.abort();
}

async fn read(
    State(state): State<NativeSession>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> axum::response::Response {
    assert_eq!(id, "ses_test");
    assert_eq!(headers["authorization"], "Basic b3BlbmNvZGU6dGVzdA==");
    state.requests.lock().unwrap().push("GET".into());
    if state.missing {
        return StatusCode::NOT_FOUND.into_response();
    }
    Json(json!({"data":state.session.lock().unwrap().clone()})).into_response()
}

async fn update(
    State(state): State<NativeSession>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> StatusCode {
    assert_eq!(id, "ses_test");
    assert_eq!(headers["authorization"], "Basic b3BlbmNvZGU6dGVzdA==");
    assert_eq!(body.as_object().unwrap().len(), 1);
    state.requests.lock().unwrap().push("PATCH".into());
    if state.apply_update {
        state.session.lock().unwrap()["permissions"] = body["permissions"].clone();
    }
    // Native V2 session.update returns 204, not a Session.Info envelope.
    state.patch_status
}

async fn check_update(
    initial: Value,
    expected: Value,
    patch_status: StatusCode,
    apply_update: bool,
    missing: bool,
    wrong_identity: bool,
) -> (anyhow::Result<()>, Vec<String>) {
    check_permissions(
        initial,
        expected,
        patch_status,
        apply_update,
        missing,
        wrong_identity,
        false,
    )
    .await
}

async fn check_permissions(
    initial: Value,
    expected: Value,
    patch_status: StatusCode,
    apply_update: bool,
    missing: bool,
    wrong_identity: bool,
    reconcile: bool,
) -> (anyhow::Result<()>, Vec<String>) {
    let state = NativeSession {
        session: Arc::new(Mutex::new(json!({
            "id": if wrong_identity { "ses_other" } else { "ses_test" },
            "permissions":initial,
        }))),
        requests: Default::default(),
        patch_status,
        apply_update,
        missing,
    };
    let router = Router::new()
        .route("/api/session/{id}", get(read).patch(update))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let registration = dir.path().join("registration.json");
    std::fs::write(
        &registration,
        json!({
            "url":format!("http://{}", listener.local_addr().unwrap()), "password":"test",
        })
        .to_string(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = OpenCodeClient::from_registration(&registration).unwrap();
    let result = if reconcile {
        client
            .ensure_session_permissions("ses_test", &expected)
            .await
    } else {
        client.set_session_permissions("ses_test", &expected).await
    };
    server.abort();
    let requests = state.requests.lock().unwrap().clone();
    (result, requests)
}

#[tokio::test]
async fn native_no_content_update_is_confirmed_by_reading_exact_session_rules() {
    let legacy = factory_opencode::session_permissions(false, Some(&[]), &[], &[], true).unwrap();
    let mut handoff = legacy.clone();
    handoff.as_array_mut().unwrap().push(json!({
        "action":"factory_handoff", "resource":"*", "effect":"ask",
    }));
    for (initial, expected) in [
        (legacy, handoff.clone()),
        (handoff.clone(), handoff), // Repeating a confirmed update is safe.
        (json!([]), factory_opencode::discussion_permissions()),
    ] {
        let (result, requests) = check_update(
            initial,
            expected,
            StatusCode::NO_CONTENT,
            true,
            false,
            false,
        )
        .await;
        result.unwrap();
        assert_eq!(requests, ["PATCH", "GET"]);
    }
}

#[tokio::test]
async fn successful_http_status_does_not_confirm_missing_wrong_or_unchanged_rules() {
    let expected = json!([{"action":"factory_handoff","resource":"*","effect":"ask"}]);
    for (initial, apply, missing, wrong_identity) in [
        (json!([]), false, false, false),
        (json!([]), true, true, false),
        (json!([]), true, false, true),
        (
            json!([{"action":"factory_handoff","resource":"*","effect":"allow"}]),
            false,
            false,
            false,
        ),
    ] {
        let (result, requests) = check_update(
            initial,
            expected.clone(),
            StatusCode::NO_CONTENT,
            apply,
            missing,
            wrong_identity,
        )
        .await;
        assert!(result.is_err());
        assert_eq!(requests, ["PATCH", "GET"]);
    }
}

#[tokio::test]
async fn rejected_update_is_not_hidden_by_matching_existing_permissions() {
    let rules = json!([{"action":"factory_handoff","resource":"*","effect":"ask"}]);
    for status in [
        StatusCode::FORBIDDEN,
        StatusCode::NOT_FOUND,
        StatusCode::INTERNAL_SERVER_ERROR,
    ] {
        let (result, requests) =
            check_update(rules.clone(), rules.clone(), status, false, false, false).await;
        assert!(result.is_err());
        assert_eq!(requests, ["PATCH"]);
    }
}

#[tokio::test]
async fn reconciliation_only_skips_writes_for_exact_matching_sessions() {
    let rules = json!([{"action":"factory_handoff","resource":"*","effect":"ask"}]);
    let (result, requests) = check_permissions(
        rules.clone(),
        rules.clone(),
        StatusCode::FORBIDDEN,
        false,
        false,
        false,
        true,
    )
    .await;
    result.unwrap();
    assert_eq!(requests, ["GET"]);

    for (status, apply, wrong_identity, succeeds, expected_requests) in [
        (
            StatusCode::NO_CONTENT,
            true,
            false,
            true,
            vec!["GET", "PATCH", "GET"],
        ),
        (
            StatusCode::NO_CONTENT,
            false,
            false,
            false,
            vec!["GET", "PATCH", "GET"],
        ),
        (
            StatusCode::NO_CONTENT,
            true,
            true,
            false,
            vec!["GET", "PATCH", "GET"],
        ),
        (
            StatusCode::FORBIDDEN,
            false,
            false,
            false,
            vec!["GET", "PATCH"],
        ),
        (
            StatusCode::NOT_FOUND,
            false,
            false,
            false,
            vec!["GET", "PATCH"],
        ),
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            false,
            false,
            false,
            vec!["GET", "PATCH"],
        ),
    ] {
        let initial = if wrong_identity {
            rules.clone()
        } else {
            json!([])
        };
        let (result, requests) = check_permissions(
            initial,
            rules.clone(),
            status,
            apply,
            false,
            wrong_identity,
            true,
        )
        .await;
        assert_eq!(result.is_ok(), succeeds, "{result:?}");
        assert_eq!(requests, expected_requests);
    }

    let (result, requests) = check_permissions(
        rules.clone(),
        rules,
        StatusCode::NOT_FOUND,
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(result.is_err());
    assert_eq!(requests, ["GET", "PATCH"]);
}
