use super::*;
use serde_json::json;

fn interrupted_handoff() -> serde_json::Value {
    json!([
        {"type":"idle","error":{"type":"unknown","message":"An error occurred in Effect.tryPromise"}},
        {"type":"system","text":"MCP server instructions are no longer available."},
        {"type":"synthetic","time":{"created":20},"text":"The server restarted while you were working. Continue from where you left off without repeating completed work."},
        {"type":"assistant","content":[{"type":"tool","tool":"factory_handoff","state":{"status":"error","error":{"type":"aborted"}}}]}
    ])
}

#[tokio::test]
async fn restart_after_interrupted_handoff_selects_automatic_session_recovery() {
    use axum::{extract::Request, Json, Router};
    let mut command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"failed", "created_unix_ms":1,
        "agent_spec":{"prompt":"Original request", "profile":ExecutionProfile::default()}
    }))
    .unwrap();
    let session = command.session_id();
    let app = Router::new().fallback(move |request: Request| {
        assert_eq!(
            request.uri().path(),
            format!("/api/session/{session}/message")
        );
        assert_eq!(request.uri().query(), Some("order=desc&limit=8"));
        async { Json(json!({"data":interrupted_handoff()})) }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_credentials(endpoint, "test".into()).unwrap();
    let tail = interrupted_handoff();
    let summary = failure_summary(&client, &command, Some(&tail[3]), Some(10.0))
        .await
        .unwrap();
    server.abort();
    command.result = Some(CommandOutput::Agent {
        agent: progress(&command, AgentPhase::Failed, summary),
    });
    assert!(resumable_interrupted_implementation(&command));
    assert!(!review_handoff_ready(&command));
}

#[test]
fn restart_after_interrupted_handoff_belongs_only_to_the_failed_turn() {
    let tail = interrupted_handoff();
    assert!(restart_ended_turn(&tail, 10.0));
    assert!(!restart_ended_turn(&tail, 21.0));
    assert!(restart_ended_turn(&json!([tail[0], tail[2]]), 10.0));
    for kind in ["assistant", "user", "idle", "synthetic"] {
        let newer = json!([tail[0], {"type":kind}, tail[2]]);
        assert!(!restart_ended_turn(&newer, 10.0));
    }
    let mut other = tail.clone();
    other[0]["error"]["type"] = json!("provider.auth");
    assert!(!restart_ended_turn(&other, 10.0));
    other = tail.clone();
    other[2]["type"] = json!("user");
    assert!(!restart_ended_turn(&other, 10.0));
    assert!(!restart_ended_turn(&json!([tail[0], tail[3]]), 10.0));
}
