use super::*;
use axum::{routing::get, Json, Router};
use serde_json::json;

#[tokio::test]
async fn archive_keeps_native_order_keys_separate_from_message_content_and_arrival() {
    let server = Router::new().route(
        "/api/session/ses_order/message",
        get(|| async {
            Json(json!({
                "data":[{"id":"new","type":"user","text":"new","time":{"created":1}},
                    {"id":"reply","type":"assistant","content":[]}],"cursor":{"next":null},
                "positions":{"new":47,"reply":49}
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(
        format!("http://{}", listener.local_addr().unwrap()),
        "test".into(),
    )
    .unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let (mut messages, next) = client.archive_page("ses_order", None).await.unwrap();
    assert!(next.is_none());
    assert_eq!(
        factory_core::conversation_order::unwrap(&mut messages[0]),
        Ok(Some(47))
    );
    assert_eq!(
        messages[0],
        json!({"id":"new","type":"user","text":"new","time":{"created":1}})
    );
    assert_eq!(
        factory_core::conversation_order::unwrap(&mut messages[1]),
        Ok(Some(49))
    );
    assert_eq!(
        messages[1],
        json!({"id":"reply","type":"assistant","content":[]})
    );
    task.abort();
}

#[test]
fn archive_rejects_missing_partial_or_invalid_source_keys_before_wrapping() {
    let client =
        OpenCodeClient::from_credentials("http://localhost:1".into(), "test".into()).unwrap();
    assert!(client.attach_positions(&json!({}), &mut []).is_err());
    assert!(client
        .attach_positions(&json!({"positions":{}}), &mut [])
        .is_ok());
    let originals = vec![
        json!({"id":"first","metadata":{"original":true}}),
        json!({"id":"last"}),
    ];
    for page in [
        json!({}),
        json!({"positions":{"first":0}}),
        json!({"positions":{"first":0,"foreign":1}}),
        json!({"positions":{"first":0,"last":2147483647u64}}),
        json!({"positions":{"first":0,"last":0}}),
    ] {
        let mut messages = originals.clone();
        assert!(client.attach_positions(&page, &mut messages).is_err());
        assert_eq!(
            messages, originals,
            "invalid pages must not mutate the durable payload"
        );
    }
    let mut messages = originals.clone();
    client
        .attach_positions(&json!({"positions":{"first":0,"last":47}}), &mut messages)
        .unwrap();
    for ((message, original), position) in messages.iter_mut().zip(originals).zip([0, 47]) {
        assert_eq!(
            factory_core::conversation_order::unwrap(message),
            Ok(Some(position))
        );
        assert_eq!(*message, original);
    }
}
