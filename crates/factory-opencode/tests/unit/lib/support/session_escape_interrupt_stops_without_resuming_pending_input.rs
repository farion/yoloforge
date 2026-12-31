#[tokio::test]
async fn session_escape_interrupt_stops_without_resuming_pending_input() {
    use axum::{extract::Query, routing::post, Json, Router};
    use std::{
        collections::BTreeMap,
        sync::{Arc, Mutex},
    };
    let queries = Arc::new(Mutex::new(Vec::new()));
    let observed = queries.clone();
    let router = Router::new().route(
        "/api/session/ses_test/interrupt",
        post(move |Query(query): Query<BTreeMap<String, String>>| {
            observed.lock().unwrap().push(query["resume"].clone());
            async { Json(serde_json::json!({"data":{"interrupted":true}})) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(
        format!("http://{}", listener.local_addr().unwrap()),
        "test".into(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    client.interrupt_turn("ses_test").await.unwrap();
    assert!(client.interrupt_and_resume("ses_test").await.unwrap());
    assert_eq!(
        *queries.lock().unwrap(),
        ["false", "true"],
        "ESC must stop; only an explicit interrupt-and-resume may continue steering/control input"
    );
    assert!(client.interrupt_turn("../other").await.is_err());
    server.abort();
}
