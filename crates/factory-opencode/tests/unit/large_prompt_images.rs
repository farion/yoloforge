use super::*;
use axum::{extract::DefaultBodyLimit, routing::post, Json, Router};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[tokio::test]
async fn large_prompt_images_reach_native_admission_unchanged() {
    let received = Arc::new(Mutex::new(Vec::<Value>::new()));
    let captured = received.clone();
    let router = Router::new().route(
        "/api/session/ses_images/prompt",
        post(move |Json(body): Json<Value>| {
            let captured = captured.clone();
            async move {
                let reply = json!({"data":{"id":body["id"],"payload":{"text":body["text"]}}});
                captured.lock().unwrap().push(body);
                Json(reply)
            }
        })
        .layer(DefaultBodyLimit::max(factory_core::TASK_INPUT_BODY_BYTES)),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(
        format!("http://{}", listener.local_addr().unwrap()),
        "test".into(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    for (count, size) in [(1, 4 * 1024 * 1024 + 1), (4, 8 * 1024 * 1024)] {
        let mut bytes = vec![37; size];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        let images = (0..count)
            .map(|index| {
                factory_core::PromptImage::from_bytes(format!("{index}.png"), &bytes).unwrap()
            })
            .collect::<Vec<_>>();
        client
            .prompt_with_images("ses_images", "msg_images", "inspect", &images)
            .await
            .unwrap();
        let body = received.lock().unwrap().pop().unwrap();
        assert_eq!(body["files"].as_array().unwrap().len(), count);
        for (index, image) in images.iter().enumerate() {
            assert_eq!(body["files"][index]["uri"], image.uri());
            assert_eq!(body["files"][index]["name"], image.name);
        }
    }
    server.abort();
}
