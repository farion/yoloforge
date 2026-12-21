//! Native admission and ID-stable recovery. Failed reads never authorize a send.
use super::*;

impl OpenCodeClient {
    /// Recover a manual prompt after a lost/failed POST without changing its
    /// identity. Native admission deduplicates by ID. Every read must succeed;
    /// an active turn is never interrupted to recover a missing input.
    pub async fn reconcile_materialized_prompt(&self, session: &str, message: &str,
        prompt: &str, images: &[factory_core::PromptImage], files: &[factory_core::PromptFile]) -> Result<bool> {
        self.reconcile_interactive_prompt(session, message, prompt, images, files, false, true).await
    }

    /// Both executors use the same read-before-send and immutable input check.
    /// Materialization is a workspace policy, not a second admission protocol.
    pub async fn reconcile_interactive_prompt(&self, session: &str, message: &str,
        prompt: &str, images: &[factory_core::PromptImage], files: &[factory_core::PromptFile],
        queue: bool, materialized: bool) -> Result<bool> {
        self.reconcile_prompt(session,message,prompt,images,files,queue,materialized,true).await
    }

    pub async fn reconcile_staged_prompt(&self, session: &str, message: &str,
        prompt: &str, images: &[factory_core::PromptImage], files: &[factory_core::PromptFile],
        materialized: bool) -> Result<bool> {
        self.reconcile_prompt(session,message,prompt,images,files,true,materialized,false).await
    }

    async fn reconcile_prompt(&self, session: &str, message: &str,
        prompt: &str, images: &[factory_core::PromptImage], files: &[factory_core::PromptFile],
        queue: bool, materialized: bool, resume: bool) -> Result<bool> {
        let projected = self.message(session, message).await?;
        let inbox = self.session_items(session, "inbox").await?;
        let pending = inbox.as_array().context("Invalid OpenCode inbox")?.iter()
            .find(|item| item["id"] == message);
        if let Some(value) = projected.as_ref().or_else(|| pending.map(|item| &item["payload"])) {
            validate_prompt_input(value, prompt, images, files)?;
            return Ok(true);
        }
        if self.active(session).await? { return Ok(false); }
        for kind in ["form", "permission"] {
            if !self.session_items(session, kind).await?.as_array()
                .context("Invalid OpenCode questions")?.is_empty() { return Ok(false); }
        }
        if self.active(session).await? { return Ok(false); }
        self.submit_prompt(session, message, prompt, images, files, queue, materialized, resume).await?;
        Ok(true)
    }

    /// Read the finite durable log, not just its asynchronously projected messages.
    /// Only session creation at sequence zero may precede the sync marker.
    /// Any later event, missing sync marker or read failure prevents replay.
    pub async fn session_log_is_empty(&self, session: &str) -> Result<bool> {
        safe_id(session)?;
        let mut response = self.client.get(format!(
            "{}/api/experimental/session/{session}/log?follow=false",
            self.registration.url.trim_end_matches('/'),
        )).basic_auth("opencode", Some(&self.registration.password))
            .send().await.map_err(|_| ObservationReadFailed("OpenCode session log unavailable".into()))?;
        if !response.status().is_success() {
            return Err(ObservationReadFailed(format!("OpenCode session log HTTP {}", response.status().as_u16())).into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await
            .map_err(|_| ObservationReadFailed("OpenCode session log read failed".into()))? {
            // An empty log is one small sync frame. Never download an entire transcript.
            if bytes.len() + chunk.len() > 16_384 { return Ok(false); }
            bytes.extend_from_slice(&chunk);
        }
        empty_log(session, &bytes)
            .map_err(|_| ObservationReadFailed("Invalid OpenCode session log".into()).into())
    }
}

pub fn validate_prompt_input(value: &serde_json::Value, prompt: &str,
    images: &[factory_core::PromptImage], files: &[factory_core::PromptFile]) -> Result<()> {
    ensure!(value["text"].as_str() == Some(prompt), "Recovered prompt text differs");
    if !images.is_empty() || !files.is_empty() || value["metadata"].get("factory_images").is_some() {
        ensure!(value["metadata"]["factory_images"] == factory_core::image_digest(images),
            "Recovered prompt images differ");
    }
    if !files.is_empty() || value["metadata"].get("factory_files").is_some() {
        ensure!(value["metadata"]["factory_files"] == factory_core::files_digest(files),
            "Recovered prompt files differ");
    }
    Ok(())
}

fn empty_log(session: &str, bytes: &[u8]) -> Result<bool> {
    let text = std::str::from_utf8(bytes)?;
    let mut synced = false;
    let mut created = false;
    for line in text.lines() {
        let Some(data) = line.strip_prefix("data:") else {
            ensure!(line.is_empty() || line.starts_with(':'), "Unexpected log frame");
            continue;
        };
        let event: serde_json::Value = serde_json::from_str(data.trim())?;
        if event["type"] == "session.created" {
            // OpenCode 2.4 records creation itself at seq=0. It is not a
            // prompt admission or execution. Validate its identity and version
            // rather than treating every freshly created session as used.
            ensure!(!created && !synced, "Unexpected session creation frame");
            ensure!(event["durable"]["aggregateID"] == session
                && event["data"]["sessionID"] == session
                && event["durable"]["version"].as_u64() == Some(1),
                "Unexpected session creation identity or version");
            if event["durable"]["seq"].as_u64() != Some(0) { return Ok(false); }
            created = true;
            continue;
        }
        if event["type"] != "log.synced" { return Ok(false); }
        ensure!(event["aggregateID"] == session && !synced, "Unexpected log aggregate");
        let seq = event["seq"].as_u64().context("Missing log sequence")?;
        if seq != 0 { return Ok(false); }
        synced = true;
    }
    ensure!(synced, "Log did not finish syncing");
    Ok(true)
}

#[test]
fn newly_created_native_session_is_not_a_previous_prompt_execution() {
    let created = serde_json::json!({
        "id":"evt_created","created":1797887455569_u64,"type":"session.created",
        "durable":{"aggregateID":"ses_test","seq":0,"version":1},
        "data":{"sessionID":"ses_test","projectID":"project","agent":"build",
            "location":{"directory":"/prepared"},"version":"2.4.1"}
    });
    let sync = "data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\",\"seq\":0}\n\n";
    let log = format!("data: {created}\n\n{sync}");
    assert!(empty_log("ses_test",log.as_bytes()).unwrap());
    assert!(empty_log("ses_other",log.as_bytes()).is_err());
    assert!(empty_log("ses_test",format!("data: {created}\n\n").as_bytes()).is_err());
    assert!(empty_log("ses_test",format!("data: {created}\n\ndata: {created}\n\n{sync}").as_bytes()).is_err());
    assert!(empty_log("ses_test",format!("{sync}data: {created}\n\n").as_bytes()).is_err());
    for (field,value) in [
        ("/durable/seq",serde_json::json!(1)),
        ("/durable/version",serde_json::json!(2)),
        ("/data/sessionID",serde_json::json!("ses_other")),
    ] {
        let mut changed=created.clone();
        *changed.pointer_mut(field).unwrap()=value;
        assert!(!empty_log("ses_test",format!("data: {changed}\n\n{sync}").as_bytes()).unwrap_or(false),"{field}");
    }
    for kind in ["session.prompt","message.created","session.updated","unknown.event"] {
        let log=format!("data: {created}\n\ndata: {{\"type\":\"{kind}\"}}\n\n{sync}");
        assert!(!empty_log("ses_test",log.as_bytes()).unwrap(),"{kind}");
    }
}

#[test]
fn only_a_complete_zero_sequence_native_log_allows_initial_delivery() {
    assert!(empty_log("ses_test", b"data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\",\"seq\":0}\n\n").unwrap());
    assert!(!empty_log("ses_test", b"data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\",\"seq\":1}\n\n").unwrap());
    assert!(!empty_log("ses_test", b"data: {\"type\":\"session.prompt\",\"seq\":1}\n\n").unwrap());
    for input in [
        "", "data: broken\n\n",
        "data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_other\",\"seq\":0}\n\n",
        "data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\"}\n\n",
    ] {
        assert!(empty_log("ses_test", input.as_bytes()).is_err());
    }
}

#[tokio::test]
async fn manual_prompt_recovery_keeps_identity_inputs_and_single_native_admission() {
    use axum::{extract::State, http::StatusCode, response::IntoResponse, routing::{get, post}, Json, Router};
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
    for staged in [false,true] {
    for scenario in ["missing", "lost_reply", "projected", "inbox", "active", "read_failure", "mismatch"] {
        let files=vec![factory_core::PromptFile {name:"note.txt".into(),mime:"text/plain".into(),data:"dGVzdA==".into()}];
        let images=vec![factory_core::PromptImage::from_bytes("pixel.png".into(),b"\x89PNG\r\n\x1a\n").unwrap()];
        let payload=json!({"text":"continue", "metadata":{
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
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
        let server=tokio::spawn(async move {axum::serve(listener,server).await.unwrap()});
        let first=if staged {
            client.reconcile_staged_prompt("ses_retry","msg_retry","continue",&images,&files,true).await
        } else {
            client.reconcile_materialized_prompt("ses_retry","msg_retry","continue",&images,&files).await
        };
        if matches!(scenario,"lost_reply"|"read_failure"|"mismatch") {assert!(first.is_err(),"{scenario}");}
        else {assert_eq!(first.unwrap(),scenario!="active","{scenario}");}
        if !matches!(scenario,"read_failure"|"mismatch") {
            for _ in 0..2 {
                let recovered=if staged {
                    client.reconcile_staged_prompt("ses_retry","msg_retry","continue",&images,&files,true).await
                } else {
                    client.reconcile_materialized_prompt("ses_retry","msg_retry","continue",&images,&files).await
                };
                assert_eq!(recovered.unwrap(),scenario!="active");
            }
        }
        assert_eq!(native.lock().unwrap().posts,usize::from(matches!(scenario,"missing"|"lost_reply")),"{scenario}");
        server.abort();
    }
    }
}
