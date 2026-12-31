#[tokio::test]
async fn manual_prompt_recovery_keeps_identity_inputs_and_single_native_admission() {
    use axum::{
        extract::State,
        http::StatusCode,
        response::IntoResponse,
        routing::{get, post},
        Json, Router,
    };
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Native {
        projected: Option<Value>,
        inbox: Option<Value>,
        posts: usize,
        active: bool,
        read_failure: bool,
        lose_reply: bool,
    }
    for staged in [false, true] {
        for scenario in [
            "missing",
            "lost_reply",
            "projected",
            "inbox",
            "active",
            "read_failure",
            "mismatch",
        ] {
            let files = vec![factory_core::PromptFile {
                name: "note.txt".into(),
                mime: "text/plain".into(),
                data: "dGVzdA==".into(),
            }];
            let images = vec![factory_core::PromptImage::from_bytes(
                "pixel.png".into(),
                b"\x89PNG\r\n\x1a\n",
            )
            .unwrap()];
            let payload = json!({"text":"continue", "metadata":{
                "factory_images":factory_core::image_digest(&images),
                "factory_files":factory_core::files_digest(&files),
            }});
            let native=Arc::new(Mutex::new(Native {
            projected:(scenario=="projected").then(||payload.clone()),
            inbox:matches!(scenario,"inbox"|"mismatch").then(||json!({
                "id":"msg_retry", "payload":if scenario=="mismatch" {json!({"text":"different"})} else {payload.clone()},
            })),
            active:scenario=="active", read_failure:scenario=="read_failure",
            lose_reply:scenario=="lost_reply", ..Native::default()
        }));
            let server=Router::new()
            .route("/api/session/ses_retry/message/msg_retry", get(|State(state):State<Arc<Mutex<Native>>>| async move {
                let state=state.lock().unwrap();
                if state.read_failure {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
                match &state.projected {
                    Some(message)=>Json(json!({"data":message})).into_response(),
                    None=>StatusCode::NOT_FOUND.into_response(),
                }
            }))
            .route("/api/session/ses_retry/inbox", get(|State(state):State<Arc<Mutex<Native>>>| async move {
                let state=state.lock().unwrap();
                Json(json!({"data":state.inbox.iter().collect::<Vec<_>>()}))
            }))
            .route("/api/session/active", get(|State(state):State<Arc<Mutex<Native>>>| async move {
                Json(json!({"data":if state.lock().unwrap().active {json!({"ses_retry":{}})} else {json!({})}}))
            }))
            .route("/api/session/ses_retry/form", get(||async {Json(json!({"data":[]}))}))
            .route("/api/session/ses_retry/permission", get(||async {Json(json!({"data":[]}))}))
            .route("/api/session/ses_retry/prompt", post(move |State(state):State<Arc<Mutex<Native>>>, Json(body):Json<Value>| async move {
                let mut state=state.lock().unwrap();
                state.posts+=1;
                assert_eq!(body["id"],"msg_retry");
                assert_eq!(body["text"],"continue");
                assert_eq!(body["delivery"],if staged {"queue"} else {"steer"});
                if staged { assert_eq!(body["resume"],false,"A cancellable staged prompt must not wake execution"); }
                assert_eq!(body["files"].as_array().unwrap().len(),2);
                let item=json!({"id":body["id"],"payload":body});
                state.inbox=Some(item.clone());
                if state.lose_reply {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
                Json(json!({"data":item})).into_response()
            }))
            .with_state(native.clone());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let client = OpenCodeClient::from_credentials(
                format!("http://{}", listener.local_addr().unwrap()),
                "test".into(),
            )
            .unwrap();
            let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
            let first = if staged {
                client
                    .reconcile_staged_prompt(
                        "ses_retry",
                        "msg_retry",
                        "continue",
                        &images,
                        &files,
                        true,
                    )
                    .await
            } else {
                client
                    .reconcile_materialized_prompt(
                        "ses_retry",
                        "msg_retry",
                        "continue",
                        &images,
                        &files,
                    )
                    .await
            };
            if matches!(scenario, "lost_reply" | "read_failure" | "mismatch") {
                assert!(first.is_err(), "{scenario}");
            } else {
                assert_eq!(first.unwrap(), scenario != "active", "{scenario}");
            }
            if !matches!(scenario, "read_failure" | "mismatch") {
                for _ in 0..2 {
                    let recovered = if staged {
                        client
                            .reconcile_staged_prompt(
                                "ses_retry",
                                "msg_retry",
                                "continue",
                                &images,
                                &files,
                                true,
                            )
                            .await
                    } else {
                        client
                            .reconcile_materialized_prompt(
                                "ses_retry",
                                "msg_retry",
                                "continue",
                                &images,
                                &files,
                            )
                            .await
                    };
                    assert_eq!(recovered.unwrap(), scenario != "active");
                }
            }
            assert_eq!(
                native.lock().unwrap().posts,
                usize::from(matches!(scenario, "missing" | "lost_reply")),
                "{scenario}"
            );
            server.abort();
        }
    }
}
