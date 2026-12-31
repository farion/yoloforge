#[tokio::test]
async fn session_escape_interrupt_retries_failed_delivery_but_never_a_later_turn() {
    use axum::{
        http::StatusCode,
        routing::{get, post},
        Json, Router,
    };
    use std::sync::{Arc, Mutex};
    // Failed delivery remains retryable. An idle retry is a native no-op;
    // a newer turn must never receive the old interruption.
    let state = Arc::new(Mutex::new((100.0, true, 0)));
    let native = state.clone();
    let calls = state.clone();
    let router = Router::new()
        .route(
            "/api/session/ses_test",
            get(move || {
                let busy = native.lock().unwrap().0;
                async move {
                    Json(serde_json::json!({"data":{"id":"ses_test","time":{"busy":
                        if busy == 0.0 { None } else { Some(busy) }
                    }}}))
                }
            }),
        )
        .route(
            "/api/session/ses_test/interrupt",
            post(move || {
                let mut state = calls.lock().unwrap();
                state.2 += 1;
                let interrupted = state.1;
                let status = if state.2 == 1 {
                    StatusCode::SERVICE_UNAVAILABLE
                } else {
                    state.1 = false;
                    StatusCode::OK
                };
                async move {
                    (
                        status,
                        Json(serde_json::json!({"data":{"interrupted":interrupted}})),
                    )
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(
        format!("http://{}", listener.local_addr().unwrap()),
        "test".into(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    assert!(client
        .interrupt_turn_if_current("ses_test", 100.0)
        .await
        .is_err());
    client
        .interrupt_turn_if_current("ses_test", 100.0)
        .await
        .unwrap();
    assert_eq!(state.lock().unwrap().2, 2);
    // Simulate retry after losing the delivery/settlement acknowledgement.
    client
        .interrupt_turn_if_current("ses_test", 100.0)
        .await
        .unwrap();
    assert_eq!(
        *state.lock().unwrap(),
        (100.0, false, 3),
        "Idle retry must remain a native no-op"
    );
    *state.lock().unwrap() = (200.0, true, 3);
    client
        .interrupt_turn_if_current("ses_test", 100.0)
        .await
        .unwrap();
    assert_eq!(
        *state.lock().unwrap(),
        (200.0, true, 3),
        "An old ESC may not stop a later native turn"
    );
    client
        .interrupt_turn_if_current("ses_test", 200.0)
        .await
        .unwrap();
    assert_eq!(
        *state.lock().unwrap(),
        (200.0, false, 4),
        "A new ESC can stop the new turn"
    );
    *state.lock().unwrap() = (0.0, true, 4);
    client
        .interrupt_turn_if_current("ses_test", 200.0)
        .await
        .unwrap();
    assert_eq!(
        *state.lock().unwrap(),
        (0.0, false, 5),
        "A missing busy projection must not acknowledge ESC without dispatching the native stop"
    );
    server.abort();
}
