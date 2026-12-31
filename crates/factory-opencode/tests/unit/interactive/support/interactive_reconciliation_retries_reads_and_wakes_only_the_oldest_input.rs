#[tokio::test]
async fn interactive_reconciliation_retries_reads_and_wakes_only_the_oldest_input() {
    use axum::{
        extract::State,
        http::StatusCode,
        response::IntoResponse,
        routing::{get, patch},
        Json, Router,
    };
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    #[derive(Default)]
    struct Native {
        active: bool,
        questions: bool,
        unavailable: bool,
        inbox: Vec<Value>,
        patches: Vec<String>,
        session_reads: usize,
        execution_race: bool,
        reply: Option<Value>,
        outcome: Option<&'static str>,
    }
    for scenario in [
        "stopped",
        "result",
        "reply",
        "old_reply",
        "question",
        "active",
        "restart",
        "inbox",
        "queued",
        "queued_active",
        "race",
        "delayed_result",
    ] {
        let native = Arc::new(Mutex::new(Native {
            active: matches!(scenario, "active" | "queued_active"),
            questions: scenario == "question",
            unavailable: scenario == "restart",
            execution_race: scenario == "race",
            reply: matches!(scenario, "reply" | "old_reply").then(|| {
                json!({
                    "id":"msg_reply","type":"assistant","finish":"stop",
                    "time":{"created":if scenario=="old_reply" {0} else {2},"completed":3}
                })
            }),
            outcome: (scenario == "result").then_some("succeeded"),
            inbox: if scenario == "inbox" {
                vec![
                    json!({"id":"msg_first","type":"user"}),
                    json!({"id":"msg_second","type":"user"}),
                ]
            } else if matches!(scenario, "queued" | "queued_active") {
                vec![json!({"id":"msg_current","type":"user"})]
            } else {
                vec![]
            },
            ..Native::default()
        }));
        let router=Router::new()
            .route("/api/session/ses_same",get(|State(n):State<Arc<Mutex<Native>>>| async move {
                let mut n=n.lock().unwrap();
                n.session_reads+=1;
                let mut session=json!({"id":"ses_same","time":{"busy":1,"idle":0}});
                if let Some(outcome)=n.outcome {
                    session["outcome"]=json!(outcome);session["time"]["idle"]=json!(3);
                }
                Json(json!({"data":session}))
            }))
            .route("/api/session/active",get(|State(n):State<Arc<Mutex<Native>>>| async move {
                let n=n.lock().unwrap();
                if n.unavailable {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
                let active=n.active || n.execution_race && n.session_reads>=2;
                Json(json!({"data":if active {json!({"ses_same":{}})} else {json!({})}})).into_response()
            }))
            .route("/api/session/ses_same/message/msg_current",get(||async {
                Json(json!({"data":{"id":"msg_current","type":"user","time":{"created":1}}}))
            }))
            .route("/api/session/ses_same/message",get(|State(n):State<Arc<Mutex<Native>>>|async move {
                Json(json!({"data":n.lock().unwrap().reply.iter().collect::<Vec<_>>()}))
            }))
            .route("/api/session/ses_same/inbox",get(|State(n):State<Arc<Mutex<Native>>>|async move {
                Json(json!({"data":n.lock().unwrap().inbox}))
            }))
            .route("/api/session/ses_same/form",get(|State(n):State<Arc<Mutex<Native>>>|async move {
                Json(json!({"data":if n.lock().unwrap().questions {json!([{"id":"form_open"}])} else {json!([])}}))
            }))
            .route("/api/session/ses_same/permission",get(||async {Json(json!({"data":[]}))}))
            .route("/api/session/ses_same/inbox/msg_first",patch(|State(n):State<Arc<Mutex<Native>>>|async move {
                n.lock().unwrap().patches.push("msg_first".into());
                StatusCode::NO_CONTENT
            }))
            .with_state(native.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = OpenCodeClient::from_credentials(
            format!("http://{}", listener.local_addr().unwrap()),
            "test".into(),
        )
        .unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let observed = client
            .observe_interactive_turn("ses_same", "msg_current")
            .await;
        if scenario == "restart" {
            assert!(
                observed.is_err(),
                "A failed read cannot complete or resend a prompt"
            );
            native.lock().unwrap().unavailable = false;
            assert_eq!(
                client
                    .observe_interactive_turn("ses_same", "msg_current")
                    .await
                    .unwrap(),
                InteractiveTurn::Stopped
            );
        } else {
            let expected = match scenario {
                "result" | "reply" => InteractiveTurn::Succeeded,
                "question" => InteractiveTurn::NeedsInput,
                "active" => InteractiveTurn::Working,
                "inbox" => InteractiveTurn::Stopped,
                "queued" | "queued_active" => InteractiveTurn::Delivering,
                "race" => InteractiveTurn::Recovering,
                _ => InteractiveTurn::Stopped,
            };
            assert_eq!(observed.unwrap(), expected, "{scenario}");
        }
        if scenario == "delayed_result" {
            assert!(!InteractiveTurn::Stopped.terminal(false));
            native.lock().unwrap().outcome = Some("succeeded");
            let receipt = client
                .observe_interactive_turn("ses_same", "msg_current")
                .await
                .unwrap();
            assert_eq!(receipt, InteractiveTurn::Succeeded);
            assert!(
                receipt.terminal(false),
                "Adopt the delayed receipt without waiting or replaying input"
            );
        }
        if scenario == "inbox" {
            assert!(
                !client
                    .resume_interactive_inbox("ses_same", 0, |_| false)
                    .await
                    .unwrap(),
                "Unrelated inbox input remains untouched"
            );
            native.lock().unwrap().questions = true;
            assert!(client
                .resume_interactive_inbox("ses_same", 0, |_| true)
                .await
                .unwrap());
            assert!(
                native.lock().unwrap().patches.is_empty(),
                "Native questions protect execution"
            );
            native.lock().unwrap().questions = false;
            for _ in 0..2 {
                assert!(client
                    .resume_interactive_inbox("ses_same", 0, |_| true)
                    .await
                    .unwrap());
            }
            assert_eq!(
                native.lock().unwrap().patches,
                vec!["msg_first", "msg_first"],
                "Restart retries keep the same ID; no POST, interrupt, delete or new session"
            );
        }
        server.abort();
    }
}
