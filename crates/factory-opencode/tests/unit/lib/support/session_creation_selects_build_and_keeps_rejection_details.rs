#[tokio::test]
async fn session_creation_selects_build_and_keeps_rejection_details() {
    use axum::{http::StatusCode, routing::post, Json, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let attempts = Arc::new(AtomicUsize::new(0));
    let calls = attempts.clone();
    let app=Router::new().route("/api/session",post(move |Json(body):Json<serde_json::Value>| {
        assert_eq!(body["agent"],"build");
        assert_eq!(body["location"]["directory"],"/factory/project");
        assert_eq!(body["metadata"]["factory_command"],"command");
        calls.fetch_add(1,Ordering::SeqCst);
        async {
            (StatusCode::BAD_REQUEST,Json(serde_json::json!({"issues":[{
                "path":["model","id"],"code":"invalid_type","input":"secret","message":"secret"
            }]})))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(
        format!("http://{}", listener.local_addr().unwrap()),
        "test".into(),
    )
    .unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let error = client
        .create_session(
            "ses_test",
            "/factory/project",
            "command",
            "provider",
            "model",
            Some(serde_json::json!([])),
            false,
        )
        .await
        .unwrap_err();
    let failure = error.downcast_ref::<RequestFailure>().unwrap();
    assert!(failure.permanent());
    assert!(failure
        .to_string()
        .contains("POST /api/session (model.id: invalid_type)"));
    assert!(!failure.to_string().contains("secret"));
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        1,
        "A rejected request is not repeated by the adapter"
    );
    task.abort();
}
