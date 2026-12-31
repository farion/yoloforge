#[tokio::test]
async fn switches_model_and_checks_the_native_session_receipt() {
    use axum::{http::StatusCode, routing::get, Json, Router};
    use std::sync::{Arc, Mutex};
    let active = Arc::new(Mutex::new(
        serde_json::json!({"providerID":"old","id":"old"}),
    ));
    let read = Arc::clone(&active);
    let server = Router::new()
        .route(
            "/api/session/ses_test/model",
            axum::routing::post(move |Json(body): Json<serde_json::Value>| async move {
                if body["model"]["id"] != "ignored" {
                    let mut selected = body["model"].clone();
                    if selected["id"] == "native-default" {
                        selected["variant"] = "default".into();
                    }
                    *active.lock().unwrap() = selected;
                }
                StatusCode::NO_CONTENT
            }),
        )
        .route(
            "/api/session/ses_test",
            get(move || async move {
                Json(serde_json::json!({"data":{"id":"ses_test","model":*read.lock().unwrap()}}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url, "test".into()).unwrap();
    client
        .set_session_model("ses_test", "provider", "selected")
        .await
        .unwrap();
    client
        .set_session_model_variant("ses_test", "provider", "selected-fast", Some("low"))
        .await
        .unwrap();
    let selected = client.session("ses_test").await.unwrap().unwrap();
    assert_eq!(
        selected["model"],
        serde_json::json!({"providerID":"provider","id":"selected-fast","variant":"low"})
    );
    client
        .set_session_model_variant("ses_test", "provider", "selected-fast", None)
        .await
        .unwrap();
    assert!(client.session("ses_test").await.unwrap().unwrap()["model"]["variant"].is_null());
    client
        .set_session_model_variant("ses_test", "provider", "native-default", None)
        .await
        .unwrap();
    let session = client.session("ses_test").await.unwrap().unwrap();
    assert!(OpenCodeClient::session_reasoning_matches(&session, None));
    for explicit in ["none", "low", "high"] {
        assert!(client
            .set_session_model_variant("ses_test", "provider", "native-default", Some(explicit))
            .await
            .is_err());
    }
    assert!(!OpenCodeClient::session_reasoning_matches(&selected, None));
    assert!(client
        .set_session_model("ses_test", "provider", "ignored")
        .await
        .is_err());
    server.abort();
}
