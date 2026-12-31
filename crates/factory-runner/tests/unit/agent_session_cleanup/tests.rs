use super::*;
use clap::Parser;
use factory_core::{CommandId, RunnerId, StreamId};
use serde_json::json;

fn command() -> RunnerCommand {
    serde_json::from_value(json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"failed", "created_unix_ms":1,
        "agent_spec":{"role":"orchestrator","prompt":"test","profile":factory_core::ExecutionProfile::default()}
    })).unwrap()
}

#[test]
fn cleanup_recovery_requires_the_original_terminal_runner_command() {
    let original = command();
    let validate =
        |c: &RunnerCommand| validate_recovery_command(c, original.runner_id, original.id);
    assert!(validate(&original).is_ok());
    let mut foreign = original.clone();
    foreign.runner_id = RunnerId::new();
    assert!(validate(&foreign).is_err());
    foreign = original.clone();
    foreign.id = CommandId::new();
    assert!(validate(&foreign).is_err());
    for state in [
        factory_core::CommandState::Pending,
        factory_core::CommandState::Accepted,
    ] {
        foreign = original.clone();
        foreign.state = state;
        assert!(validate(&foreign).is_err());
    }
    foreign = original.clone();
    foreign.agent_spec.as_mut().unwrap().profile.provider_id =
        factory_protocol::models::CLAUDE_AGENT_ACCESS.into();
    assert!(validate(&foreign).is_err());
}

/// HTTP fixture only: no journal database or Factory process is started.
#[tokio::test]
async fn cleanup_without_journal_recovers_scope_and_completes_missing_sessions_safely() {
    use axum::{
        extract::{Path, State},
        http::StatusCode,
        response::IntoResponse,
        routing::get,
        Json, Router,
    };
    use std::sync::{Arc, Mutex};
    #[derive(Default)]
    struct Native {
        session: Option<serde_json::Value>,
        active: bool,
        input: bool,
        children: bool,
        unavailable: bool,
        deletes: usize,
    }
    let native = Arc::new(Mutex::new(Native::default()));
    let router = Router::new()
        .route("/api/session/active", get(|State(s): State<Arc<Mutex<Native>>>| async move {
            let s = s.lock().unwrap();
            let active = s.active.then(|| (s.session.as_ref().unwrap()["id"].as_str().unwrap().to_owned(), json!({})));
            Json(json!({"data":active.into_iter().collect::<std::collections::BTreeMap<_,_>>()}))
        }))
        .route("/api/session/{id}", get(|State(s): State<Arc<Mutex<Native>>>| async move {
            let s = s.lock().unwrap();
            if s.unavailable { return StatusCode::SERVICE_UNAVAILABLE.into_response(); }
            match &s.session {
                Some(session) => Json(json!({"data":session})).into_response(),
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }).delete(|State(s): State<Arc<Mutex<Native>>>| async move {
            let mut s = s.lock().unwrap();
            s.deletes += 1;
            s.session = None;
            StatusCode::NO_CONTENT
        }))
        .route("/api/session/{id}/{kind}", get(|State(s): State<Arc<Mutex<Native>>>,
            Path((_id, _kind)): Path<(String,String)>| async move {
            Json(json!({"data":if s.lock().unwrap().input {vec![json!({"id":"input"})]} else {vec![]}}))
        }))
        .route("/api/session", get(|State(s): State<Arc<Mutex<Native>>>| async move {
            Json(json!({"data":if s.lock().unwrap().children {vec![json!({"id":"child"})]} else {vec![]},
                "cursor":{"next":null}}))
        })).with_state(native.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let registration = dir.path().join("registration.json");
    std::fs::write(
        &registration,
        json!({"url":endpoint,"password":"test"}).to_string(),
    )
    .unwrap();
    let command = command();
    let args = Args::parse_from([
        "factory-runner",
        "--id",
        &command.runner_id.to_string(),
        "--name",
        "test",
        "--opencode-registration",
        registration.to_str().unwrap(),
        "--workspace-root",
        dir.path().to_str().unwrap(),
    ]);
    let job = SessionDeletion {
        root: command.id,
        execution: command.id,
        ownership_epoch: 1,
        may_have_native_session: true,
        session_command: Some(command.clone()),
    };
    let session = json!({"id":agent_session_id(command.id),"metadata":{"factory_command":command.id.to_string()},
        "location":{"directory":crate::workspace::expected_paths(&command, dir.path()).unwrap()[0]}});
    for _ in 0..2 {
        delete_record(&args, &job, None).await.unwrap(); // already gone, no journal or checkout needed
    }
    for scenario in [
        "foreign",
        "location",
        "active",
        "input",
        "children",
        "unavailable",
    ] {
        {
            let mut s = native.lock().unwrap();
            *s = Native {
                session: Some(session.clone()),
                ..Default::default()
            };
            match scenario {
                "foreign" => {
                    s.session.as_mut().unwrap()["metadata"]["factory_command"] = json!("foreign")
                }
                "location" => {
                    s.session.as_mut().unwrap()["location"]["directory"] = json!("/foreign")
                }
                "active" => s.active = true,
                "input" => s.input = true,
                "children" => s.children = true,
                "unavailable" => s.unavailable = true,
                _ => unreachable!(),
            }
        }
        assert!(
            delete_record(&args, &job, None).await.is_err(),
            "{scenario}"
        );
        assert_eq!(native.lock().unwrap().deletes, 0, "{scenario}");
    }
    *native.lock().unwrap() = Native {
        session: Some(session.clone()),
        ..Default::default()
    };
    for _ in 0..2 {
        delete_record(&args, &job, None).await.unwrap();
    }
    assert_eq!(native.lock().unwrap().deletes, 1);
    let mut stale = job.clone();
    stale.session_command = None;
    assert!(delete_record(&args, &stale, None).await.is_err());
    assert!(!recovery_location_matches(
        &command,
        &args,
        &json!({"location":{"directory":"relative"}})
    ));
    server.abort();
}
