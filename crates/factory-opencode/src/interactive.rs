//! Shared, read-only turn reconciliation for Factory and Runner sessions.
//! Native inactivity is never a successful result and never authorizes replay.
use super::*;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractiveTurn {
    Delivering,
    Working,
    NeedsInput,
    Recovering,
    Succeeded,
    Failed,
    Interrupted,
    Stopped,
}

impl InteractiveTurn {
    /// A stopped execution without a native result needs an observation-based
    /// grace fence. A real result receipt does not wait for that fence.
    pub fn terminal(self, idle_grace_elapsed: bool) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Interrupted)
            || self == Self::Stopped && idle_grace_elapsed
    }
}

fn time(value: &Value, field: &str) -> Option<f64> {
    value.pointer(field).and_then(Value::as_f64).filter(|v| v.is_finite())
}

/// All timestamps belong to the exact projected prompt. A previous idle marker,
/// result, or assistant response cannot complete a continuation.
pub fn interactive_turn(prompt: &Value, session: &Value, reply: Option<&Value>,
    active: bool, inbox: bool, questions: bool, now: f64) -> InteractiveTurn {
    use InteractiveTurn::*;
    if questions { return NeedsInput; }
    if inbox { return Delivering; }
    if active { return Working; }
    let Some(created) = time(prompt, "/time/created") else { return Recovering };
    let idle = time(session, "/time/idle");
    let busy = time(session, "/time/busy");
    let ended = idle.is_some_and(|idle| idle >= created && busy.is_none_or(|busy| busy <= idle));
    if ended {
        match session["outcome"].as_str() {
            Some("succeeded") => return Succeeded,
            Some("failed") => return Failed,
            Some("interrupted") => return Interrupted,
            _ => {}
        }
    }
    // The projected assistant is another native result receipt. This repairs a
    // missing session idle projection, not a result inferred from elapsed time.
    if let Some(reply) = reply.filter(|reply| reply["type"] == "assistant") {
        if time(reply, "/time/created").is_some_and(|t| t >= created)
            && time(reply, "/time/completed").is_some_and(|t| t >= created
                && busy.is_none_or(|busy| busy <= t))
        {
            if reply["finish"] == "stop" { return Succeeded; }
            if reply.get("error").is_some_and(|v| !v.is_null()) { return Failed; }
        }
    }
    // /session/active is the execution authority in this server process.
    // After allowing projections to settle, an absent execution with no input
    // or questions is stopped, NOT successful. The caller confirms all reads
    // again before committing this classification.
    let last = reply.and_then(|r| time(r, "/time/created")).unwrap_or(created)
        .max(created).max(busy.unwrap_or(created));
    if now >= last && now - last >= 30_000.0 { Stopped } else { Recovering }
}

impl OpenCodeClient {
    /// Wake only the oldest eligible user input, with its existing ID. PATCH is
    /// reconciled by identity and can be repeated after a service restart. It neither
    /// interrupts execution nor re-submits a delivered message.
    pub async fn resume_interactive_inbox(&self, session: &str, waiting: usize,
        allowed: impl Fn(&str) -> bool) -> Result<bool> {
        let inbox = self.session_items(session, "inbox").await?;
        let oldest = inbox.as_array().context("Invalid OpenCode inbox")?.iter()
            .find(|item| item["type"] == "user" && item["id"].as_str().is_some_and(&allowed));
        let Some(item) = oldest else { return Ok(false) };
        let id = item["id"].as_str().context("Missing inbox message identity")?;
        if waiting == 0 && !self.active(session).await? {
            // Questions may have appeared since the scheduler's first read.
            for kind in ["form", "permission"] {
                if !self.session_items(session, kind).await?.as_array()
                    .context("Invalid OpenCode questions")?.is_empty() { return Ok(true); }
            }
            if !self.active(session).await? && !self.steer_inbox_prompt(session, id).await? {
                ensure!(self.message(session, id).await?.is_some_and(|m| m["type"] == "user"),
                    "Queued OpenCode prompt disappeared before automatic continuation");
            }
        }
        Ok(true)
    }

    /// Read projections for one immutable prompt identity. Errors propagate to
    /// the executor's retry loop; a failed GET is never treated as absence.
    pub async fn observe_interactive_turn(&self, session: &str, message: &str) -> Result<InteractiveTurn> {
        let first = self.observe_interactive_turn_once(session, message).await?;
        if matches!(first, InteractiveTurn::Succeeded | InteractiveTurn::Failed | InteractiveTurn::Interrupted | InteractiveTurn::Stopped) {
            // Exclude inbox delivery / answer / execution races before the
            // caller publishes a terminal receipt for this command.
            let second = self.observe_interactive_turn_once(session, message).await?;
            if first != second { return Ok(InteractiveTurn::Recovering); }
        }
        Ok(first)
    }

    async fn observe_interactive_turn_once(&self, session: &str, message: &str) -> Result<InteractiveTurn> {
        let inbox = self.session_items(session, "inbox").await?;
        let pending = inbox.as_array().context("Invalid OpenCode inbox")?.iter()
            .any(|item| item["type"] == "user" && item["id"] == message);
        let prompt = self.message(session, message).await?;
        let mut questions = false;
        for kind in ["form", "permission"] {
            questions |= !self.session_items(session, kind).await?.as_array()
                .context("Invalid OpenCode questions")?.is_empty();
        }
        let replies = self.session_items(session, "message?type=assistant&order=desc&limit=1").await?;
        let reply = replies.as_array().context("Invalid OpenCode messages")?.first();
        let native = self.session(session).await?.context("OpenCode session missing during reconciliation")?;
        ensure!(native["id"] == session, "OpenCode session identity differs");
        let active = self.active(session).await?;
        let Some(prompt) = prompt else {
            return Ok(if questions { InteractiveTurn::NeedsInput } else if pending {
                InteractiveTurn::Delivering
            } else if active {
                InteractiveTurn::Working
            } else { InteractiveTurn::Recovering });
        };
        ensure!(prompt["id"] == message && prompt["type"] == "user", "OpenCode prompt identity differs");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as f64;
        Ok(interactive_turn(&prompt, &native, reply, active, pending, questions, now))
    }
}

#[test]
fn interactive_roles_share_receipt_recovery_without_replay_or_old_turn_completion() {
    use serde_json::json;
    use InteractiveTurn::*;
    for role in ["engineer", "chat", "implementer"] {
        let prompt = json!({"id":"msg_current","type":"user","time":{"created":100}});
        let mut session = json!({"outcome":"succeeded","time":{"busy":10,"idle":20}});
        let reply = json!({"type":"assistant","finish":"stop","time":{"created":110,"completed":120}});
        assert_eq!(interactive_turn(&prompt,&session,None,false,false,false,200.0),Recovering,"{role}");
        assert_eq!(interactive_turn(&prompt,&session,None,false,false,false,30100.0),Stopped);
        assert!(!Stopped.terminal(false),"A long-running turn must still get an idle-observation grace");
        assert!(Stopped.terminal(true),"A stopped accepted turn cannot keep the FIFO blocked");
        assert_eq!(interactive_turn(&prompt,&session,Some(&reply),false,false,false,30100.0),Succeeded);
        assert!(Succeeded.terminal(false),"A delayed native receipt is adopted during the grace period");
        let old_reply = json!({"type":"assistant","finish":"stop","time":{"created":11,"completed":12}});
        assert_eq!(interactive_turn(&prompt,&session,Some(&old_reply),false,false,false,30100.0),Stopped);
        for outcome in ["succeeded","failed","interrupted"] {
            session = json!({"outcome":outcome,"time":{"busy":101,"idle":120}});
            let expected = match outcome { "succeeded"=>Succeeded,"failed"=>Failed,_=>Interrupted };
            assert_eq!(interactive_turn(&prompt,&session,None,false,false,false,200.0),expected);
            assert_eq!(interactive_turn(&prompt,&session,Some(&reply),true,false,false,30100.0),Working);
            assert_eq!(interactive_turn(&prompt,&session,Some(&reply),false,true,false,30100.0),Delivering);
            assert_eq!(interactive_turn(&prompt,&session,Some(&reply),false,false,true,30100.0),NeedsInput);
        }
        session["time"]["busy"] = json!(50000);
        assert_eq!(interactive_turn(&prompt,&session,Some(&reply),false,false,false,50001.0),Recovering);
    }
}

#[tokio::test]
async fn interactive_reconciliation_retries_reads_and_wakes_only_the_oldest_input() {
    use axum::{extract::State, http::StatusCode, response::IntoResponse,
        routing::{get, patch}, Json, Router};
    use serde_json::json;
    use std::sync::{Arc,Mutex};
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
    for scenario in ["stopped","result","reply","old_reply","question","active","restart","inbox","queued","queued_active","race","delayed_result"] {
        let native=Arc::new(Mutex::new(Native {
            active:matches!(scenario,"active"|"queued_active"),questions:scenario=="question",
            unavailable:scenario=="restart",execution_race:scenario=="race",
            reply:matches!(scenario,"reply"|"old_reply").then(||json!({
                "id":"msg_reply","type":"assistant","finish":"stop",
                "time":{"created":if scenario=="old_reply" {0} else {2},"completed":3}
            })),
            outcome:(scenario=="result").then_some("succeeded"),
            inbox:if scenario=="inbox" {vec![
                json!({"id":"msg_first","type":"user"}),
                json!({"id":"msg_second","type":"user"}),
            ]} else if matches!(scenario,"queued"|"queued_active") {
                vec![json!({"id":"msg_current","type":"user"})]
            } else {vec![]},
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
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
        let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
        let observed=client.observe_interactive_turn("ses_same","msg_current").await;
        if scenario=="restart" {
            assert!(observed.is_err(),"A failed read cannot complete or resend a prompt");
            native.lock().unwrap().unavailable=false;
            assert_eq!(client.observe_interactive_turn("ses_same","msg_current").await.unwrap(),InteractiveTurn::Stopped);
        } else {
            let expected=match scenario {
                "result"|"reply"=>InteractiveTurn::Succeeded,
                "question"=>InteractiveTurn::NeedsInput,
                "active"=>InteractiveTurn::Working,
                "inbox"=>InteractiveTurn::Stopped,
                "queued"|"queued_active"=>InteractiveTurn::Delivering,
                "race"=>InteractiveTurn::Recovering,
                _=>InteractiveTurn::Stopped,
            };
            assert_eq!(observed.unwrap(),expected,"{scenario}");
        }
        if scenario=="delayed_result" {
            assert!(!InteractiveTurn::Stopped.terminal(false));
            native.lock().unwrap().outcome=Some("succeeded");
            let receipt=client.observe_interactive_turn("ses_same","msg_current").await.unwrap();
            assert_eq!(receipt,InteractiveTurn::Succeeded);
            assert!(receipt.terminal(false),"Adopt the delayed receipt without waiting or replaying input");
        }
        if scenario=="inbox" {
            assert!(!client.resume_interactive_inbox("ses_same",0,|_|false).await.unwrap(),
                "Unrelated inbox input remains untouched");
            native.lock().unwrap().questions=true;
            assert!(client.resume_interactive_inbox("ses_same",0,|_|true).await.unwrap());
            assert!(native.lock().unwrap().patches.is_empty(),"Native questions protect execution");
            native.lock().unwrap().questions=false;
            for _ in 0..2 {
                assert!(client.resume_interactive_inbox("ses_same",0,|_|true).await.unwrap());
            }
            assert_eq!(native.lock().unwrap().patches,vec!["msg_first","msg_first"],
                "Restart retries keep the same ID; no POST, interrupt, delete or new session");
        }
        server.abort();
    }
}
