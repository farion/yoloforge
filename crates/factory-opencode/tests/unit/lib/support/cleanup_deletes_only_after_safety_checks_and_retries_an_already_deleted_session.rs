#[tokio::test]
async fn cleanup_deletes_only_after_safety_checks_and_retries_an_already_deleted_session() {
    use axum::{
        extract::Query, http::StatusCode, response::IntoResponse, routing::get, Json, Router,
    };
    use serde_json::json;
    use std::{
        collections::HashMap,
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        },
    };

    let deletes = Arc::new(AtomicUsize::new(0));
    let read = deletes.clone();
    let delete = deletes.clone();
    let server = Router::new()
        .route(
            "/api/session/ses_old",
            get(move || async move {
                if read.load(Ordering::SeqCst) != 0 {
                    return StatusCode::NOT_FOUND.into_response();
                }
                Json(
                    json!({"data":{"id":"ses_old","metadata":{"factory_command":"root"},
                "location":{"directory":"/old-checkout"}}}),
                )
                .into_response()
            })
            .delete(move || async move {
                delete.fetch_add(1, Ordering::SeqCst);
                StatusCode::NO_CONTENT
            }),
        )
        .route(
            "/api/session/active",
            get(|| async { Json(json!({"data":{}})) }),
        )
        .route(
            "/api/session/ses_old/{resource}",
            get(|| async { Json(json!({"data":[]})) }),
        )
        .route(
            "/api/session",
            get(|Query(query): Query<HashMap<String, String>>| async move {
                assert_eq!(query.get("parentID").map(String::as_str), Some("ses_old"));
                Json(json!({"data":[],"cursor":{"next":null}}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url, "cleanup-test".into()).unwrap();
    assert!(client
        .delete_idle_factory_session("ses_old", "root", |_| false)
        .await
        .is_err());
    assert_eq!(deletes.load(Ordering::SeqCst), 0);
    for _ in 0..2 {
        client
            .delete_idle_factory_session("ses_old", "root", |session| {
                session["location"]["directory"] == "/old-checkout"
            })
            .await
            .unwrap();
    }
    assert_eq!(deletes.load(Ordering::SeqCst), 1);
    server.abort();
}
