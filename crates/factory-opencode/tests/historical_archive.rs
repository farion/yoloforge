use axum::{routing::get, Json, Router};
use factory_opencode::OpenCodeClient;
use serde_json::json;

#[tokio::test]
async fn historical_messages_in_current_projection_keep_all_content_and_native_positions() {
    let messages = vec![
        json!({"id":"msg_old_user","type":"user","time":{"created":1},
            "text":"Historical user input","metadata":{"historical":"retained"}}),
        json!({"id":"msg_old_assistant","type":"assistant","time":{"created":2},
            "content":[{"type":"text","text":"Historical result"},
                {"type":"tool","name":"shell","state":{"status":"completed",
                    "input":{"command":"echo history"},"content":[{"type":"text","text":"history"}]}}],
            "providerState":{"opaque":"retained"},"metadata":null}),
    ];
    let response = json!({"data":messages,"cursor":{"next":null},
        "positions":{"msg_old_user":7,"msg_old_assistant":8}});
    let router = Router::new().route(
        "/api/session/ses_history/message",
        get(move || {
            let response = response.clone();
            async { Json(response) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(
        format!("http://{}", listener.local_addr().unwrap()),
        "test".into(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let (mut archived, next) = client.archive_page("ses_history", None).await.unwrap();
    assert!(next.is_none());
    for (index, message) in archived.iter_mut().enumerate() {
        assert_eq!(
            factory_core::conversation_order::unwrap(message).unwrap(),
            Some(7 + index as u64)
        );
    }
    assert_eq!(
        archived, messages,
        "No history age or old identity may discard normalized native content"
    );
    server.abort();
}
