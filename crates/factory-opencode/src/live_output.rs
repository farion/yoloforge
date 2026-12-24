use super::OpenCodeClient;
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::{
    sync::{Arc, Mutex, Weak, atomic::{AtomicU64, Ordering}},
    time::{Duration,Instant},
};
use tokio::{sync::{oneshot, Notify}, task::JoinHandle};

#[derive(Default)]
struct Changes {
    revision: AtomicU64,
    published: AtomicU64,
    delta_due: Mutex<Option<Instant>>,
    wakeup: Mutex<Option<Weak<Notify>>>,
}

impl Changes {
    fn changed(&self,urgent:bool) {
        self.revision.fetch_add(1,Ordering::Release);
        if !urgent {
            self.delta_due.lock().unwrap().get_or_insert_with(||Instant::now()+Duration::from_secs(1));
            return;
        }
        self.delta_due.lock().unwrap().take();
        self.publish();
    }

    fn publish(&self) {
        self.published.store(self.revision.load(Ordering::Acquire),Ordering::Release);
        if let Some(wakeup)=self.wakeup.lock().unwrap().as_ref().and_then(Weak::upgrade) {
            wakeup.notify_one();
        }
    }
}

const MAX_BYTES: usize = 2 * 1024 * 1024;

/// Ephemeral fragments from OpenCode's event feed. Tools, completed text, and
/// message ordering come from the native message projection, not the feed.
pub struct LiveOutput {
    endpoint: String,
    session: String,
    state: Arc<Mutex<Fragments>>,
    task: JoinHandle<()>,
}

impl Drop for LiveOutput {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl OpenCodeClient {
    fn start_observing(&self, session: &str) -> (LiveOutput, oneshot::Receiver<()>) {
        let state = Arc::new(Mutex::new(Fragments::default()));
        let (ready, wait) = oneshot::channel();
        let task = tokio::spawn(observe(
            self.clone(),
            session.to_owned(),
            state.clone(),
            ready,
        ));
        (LiveOutput {
            endpoint: self.endpoint().to_owned(),
            session: session.to_owned(),
            state,
            task,
        }, wait)
    }

    pub async fn observe_live_output(&self, session: &str) -> LiveOutput {
        let (output, ready) = self.start_observing(session);
        let _ = tokio::time::timeout(Duration::from_millis(500), ready).await;
        output
    }

    /// Direct delivery need not wait for the optional live feed. The durable
    /// native history remains the source of truth for the turn.
    pub fn observe_live_output_in_background(&self, session: &str) -> LiveOutput {
        self.start_observing(session).0
    }
}

impl LiveOutput {
    pub fn revision(&self)->u64 {
        self.state.lock().unwrap().changes.published.load(Ordering::Acquire)
    }

    pub fn wake_on_change(&self,wakeup:&Arc<Notify>) {
        *self.state.lock().unwrap().changes.wakeup.lock().unwrap()=Some(Arc::downgrade(wakeup));
    }

    pub async fn page(&self, client: &OpenCodeClient, session: &str) -> Result<Vec<Value>> {
        let mut messages = client.live_archive_page(session).await?;
        // Use the newest deltas, including those received during the HTTP read.
        let fragments = (self.endpoint == client.endpoint() && self.session == session)
            .then(|| self.state.lock().unwrap().clone());
        if let Some(fragments) = fragments {
            fragments.overlay(&mut messages);
        }
        Ok(messages)
    }
}

async fn observe(
    native: OpenCodeClient,
    session: String,
    state: Arc<Mutex<Fragments>>,
    ready: oneshot::Sender<()>,
) {
    let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .read_timeout(Duration::from_secs(40))
        .build()
    else {
        return;
    };
    let path = format!("{}/api/event", native.endpoint().trim_end_matches('/'));
    let request = client
        .get(path)
        .basic_auth("opencode", Some(&native.registration.password))
        .header("accept", "text/event-stream");
    let mut ready = Some(ready);
    loop {
        if let Some(request) = request.try_clone() {
            let _ = read_feed(request, &session, &state, &mut ready,Some(&native)).await;
        }
        // Deltas are not replayed after disconnect. Keep the visible prefix,
        // but don't append again until a fresh start identifies a new block.
        {
            let mut state = state.lock().unwrap();
            state.connected = false;
            state.text.ordinal = None;
            state.reasoning.ordinal = None;
            state.changes.changed(true);
        }
        drop(ready.take());
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn read_feed(
    request: reqwest::RequestBuilder,
    session: &str,
    state: &Mutex<Fragments>,
    ready: &mut Option<oneshot::Sender<()>>,
    native: Option<&OpenCodeClient>,
) -> Result<()> {
    let mut response = request.send().await?.error_for_status()?;
    ensure!(
        response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.split(';').next() == Some("text/event-stream")),
        "Expected OpenCode event feed"
    );
    let mut line = Vec::new();
    let mut data = Vec::new();
    let changes=state.lock().unwrap().changes.clone();
    loop {
        // Text fragments are coalesced only while a real update is pending.
        // Execution/form/permission boundaries publish immediately. The feed
        // owns this deadline; no detached timer or idle sampling loop is needed.
        let due=*changes.delta_due.lock().unwrap();
        let chunk=tokio::select! {
            chunk=response.chunk()=>chunk?,
            _=async {
                if let Some(due)=due {tokio::time::sleep_until(due.into()).await;}
                else {std::future::pending::<()>().await;}
            }=>{
                changes.delta_due.lock().unwrap().take();
                changes.publish();
                continue;
            },
        };
        let Some(chunk)=chunk else {break;};
        // Work in bytes so a split UTF-8 character is decoded only once the
        // complete SSE frame (possibly with several data lines) is available.
        for bytes in chunk.split_inclusive(|&byte| byte == b'\n') {
            ensure!(
                line.len() + data.len() + bytes.len() <= MAX_BYTES,
                "OpenCode event too large"
            );
            line.extend_from_slice(bytes);
            if line.last() != Some(&b'\n') {
                continue;
            }
            let content = &line[..line.len() - 1];
            let content = content.strip_suffix(b"\r").unwrap_or(content);
            if content.is_empty() && !data.is_empty() {
                let event: Value =
                    serde_json::from_slice(&data).context("Invalid OpenCode event")?;
                if event["type"] == "server.connected" {
                    if let Some(native)=native {
                        // Subscribe first, then recover the existing family.
                        // Events arriving during recovery remain in this feed.
                        let family=session_family(native,session).await?;
                        state.lock().unwrap().family=family;
                    }
                    state.lock().unwrap().changes.changed(true);
                    if let Some(ready) = ready.take() {
                        let _ = ready.send(());
                    }
                } else {
                    state.lock().unwrap().apply(session, &event);
                }
                data.clear();
            } else if let Some(value) = content.strip_prefix(b"data:") {
                if !data.is_empty() {
                    data.push(b'\n');
                }
                data.extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
            }
            line.clear();
        }
    }
    Ok(())
}

async fn session_family(client:&OpenCodeClient,root:&str)->Result<std::collections::BTreeSet<String>> {
    let mut family=std::collections::BTreeSet::from([root.to_owned()]);
    let mut pending=std::collections::VecDeque::from([root.to_owned()]);
    while let Some(parent)=pending.pop_front() {
        let mut cursor=None;
        loop {
            let (children,next)=client.session_children(&parent,cursor.as_deref()).await?;
            for child in children {
                let id=child["id"].as_str().context("Native child session has no identity")?;
                if family.insert(id.to_owned()) {pending.push_back(id.to_owned());}
            }
            match next {
                Some(next)=>{
                    ensure!(cursor.as_ref()!=Some(&next),"Native child session cursor did not advance");
                    cursor=Some(next);
                },
                None=>break,
            }
        }
    }
    Ok(family)
}

#[derive(Clone, Default)]
struct Fragments {
    message: String,
    connected: bool,
    text: Part,
    reasoning: Part,
    changes: Arc<Changes>,
    family: std::collections::BTreeSet<String>,
}

#[derive(Clone, Default)]
struct Part {
    // Ordinals reset per step. Count starts across the message as well, so
    // a delta cannot fill a different (later) projected block of the same kind.
    count: usize,
    ordinal: Option<u64>,
    value: String,
}

impl Fragments {
    fn apply(&mut self, session: &str, event: &Value) {
        let data = &event["data"];
        let kind=event["type"].as_str().unwrap_or("");
        let target=data["sessionID"].as_str().or_else(||data["form"]["sessionID"].as_str());
        if kind=="session.created" && data["parentID"].as_str()
            .is_some_and(|parent|parent==session || self.family.contains(parent)) {
            if let Some(id)=target {self.family.insert(id.to_owned());}
        }
        let global=matches!(kind,"location.shutdown"|"config.updated"|"model.updated"|"provider.updated"|
            "credential.updated"|"credential.switched"|"integration.updated"|"mcp.status.changed");
        if global || (kind!="session.viewed" && target.is_some_and(|id|id==session || self.family.contains(id))) {
            self.changes.changed(!matches!(kind,"session.text.delta"|"session.reasoning.delta"|
                "session.tool.input.delta"|"session.tool.progress"|"session.compaction.delta"));
        }
        if data["sessionID"] != session {
            return;
        }
        let Some(id) = data["assistantMessageID"].as_str() else {
            return;
        };
        let Some(kind) = event["type"].as_str() else {
            return;
        };
        if kind == "session.step.started" {
            if self.message != id {
                *self = Self {
                    message: id.to_owned(),
                    changes:self.changes.clone(),
                    family:self.family.clone(),
                    ..Self::default()
                };
            }
            self.connected = true;
            return;
        }
        if self.message != id {
            return;
        }
        let (part, action) = if let Some(action) = kind.strip_prefix("session.text.") {
            (&mut self.text, action)
        } else if let Some(action) = kind.strip_prefix("session.reasoning.") {
            (&mut self.reasoning, action)
        } else {
            return;
        };
        let Some(ordinal) = data["ordinal"].as_u64() else {
            return;
        };
        match action {
            "started" if self.connected => {
                part.count += 1;
                part.ordinal = Some(ordinal);
                part.value.clear();
            }
            "delta" if self.connected && part.ordinal == Some(ordinal) => {
                if let Some(delta) = data["delta"].as_str() {
                    if part.value.len() + delta.len() <= MAX_BYTES / 4 {
                        part.value.push_str(delta);
                    } else {
                        part.ordinal = None;
                    }
                }
            }
            // Hold the prefix until the projection contains the authoritative
            // final text. No more deltas belong to this block after its end.
            "ended" if part.ordinal == Some(ordinal) => part.ordinal = None,
            _ => {}
        }
    }

    fn overlay(self, messages: &mut [Value]) {
        // Keep the entire batch within the existing archive transport limit.
        // JSON can expand a single control byte to six bytes when escaped.
        let bytes = self.text.value.len() + self.reasoning.value.len();
        if bytes == 0
            || serde_json::to_vec(&messages)
                .map_or(true, |v| v.len() + 6 * bytes > 8 * 1024 * 1024 - 4096)
        {
            return;
        }
        let Some(message) = messages.iter_mut().find(|message| {
            message["id"] == self.message
                && message["type"] == "assistant"
                && message.pointer("/time/completed").is_none()
        }) else {
            return;
        };
        let Some(content) = message["content"].as_array_mut() else {
            return;
        };
        for (kind, part) in [("text", self.text), ("reasoning", self.reasoning)] {
            if part.value.is_empty() {
                continue;
            }
            let mut matching = content.iter_mut().filter(|item| item["type"] == kind);
            if let Some(last) = matching.by_ref().nth(part.count - 1) {
                // Native projections may retain an early prefix until the
                // block ends. Extend that same prefix, never replace divergent
                // native text or copy a fragment into another block.
                if matching.next().is_none() && last["text"].as_str().is_some_and(|text|
                    text.len() < part.value.len() && part.value.starts_with(text)) {
                    last["text"] = Value::String(part.value);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, response::Response, routing::get, Json, Router};
    use serde_json::json;

    #[test]
    fn text_updates_share_one_deadline_and_execution_boundaries_publish_immediately() {
        let changes=Changes::default();
        changes.changed(false);
        let due=*changes.delta_due.lock().unwrap();
        assert!(due.is_some());
        assert_eq!(changes.published.load(Ordering::Acquire),0);
        for _ in 0..100 {changes.changed(false);}
        assert_eq!(*changes.delta_due.lock().unwrap(),due);
        changes.changed(true);
        assert!(changes.delta_due.lock().unwrap().is_none());
        assert_eq!(changes.published.load(Ordering::Acquire),102);
        changes.changed(false);
        changes.delta_due.lock().unwrap().take();
        changes.publish();
        assert_eq!(changes.published.load(Ordering::Acquire),103);
    }

    #[tokio::test]
    async fn native_changes_are_session_scoped_include_children_and_preserve_processing_revisions() {
        let state=Arc::new(Mutex::new(Fragments::default()));
        let live=LiveOutput {endpoint:String::new(),session:"root".into(),state:state.clone(),
            task:tokio::spawn(std::future::pending())};
        let wakeup=Arc::new(Notify::new());
        live.wake_on_change(&wakeup);
        let before=live.revision();
        state.lock().unwrap().apply("root",&json!({"type":"session.status","data":{"sessionID":"other"}}));
        assert_eq!(live.revision(),before);
        state.lock().unwrap().apply("root",&json!({"type":"session.viewed","data":{"sessionID":"root"}}));
        assert_eq!(live.revision(),before,"A UI view is not new execution work");
        state.lock().unwrap().apply("root",&json!({"type":"session.created","data":{"sessionID":"child","parentID":"root"}}));
        assert!(live.revision()>before);
        tokio::time::timeout(Duration::from_millis(50),wakeup.notified()).await.unwrap();
        let processing=live.revision();
        state.lock().unwrap().apply("root",&json!({"type":"form.created","data":{"form":{"sessionID":"child"}}}));
        assert!(live.revision()>processing,"A child event arriving during a pass must survive its acknowledgement");
        let revision=live.revision();
        state.lock().unwrap().apply("root",&json!({"type":"session.step.started",
            "data":{"sessionID":"root","assistantMessageID":"message-1"}}));
        state.lock().unwrap().apply("root",&json!({"type":"session.step.started",
            "data":{"sessionID":"root","assistantMessageID":"message-2"}}));
        assert!(live.revision()>revision,"Starting a text block must not replace the wakeup/revision owner");
        assert!(state.lock().unwrap().family.contains("child"));
    }

    fn event(kind: &str, session: &str, id: &str, ordinal: u64, delta: &str) -> Value {
        json!({"type":kind,"data":{"sessionID":session,"assistantMessageID":id,"ordinal":ordinal,"delta":delta}})
    }

    #[test]
    fn live_fragments_extend_native_prefix_without_replacing_authoritative_text() {
        let mut state = Fragments::default();
        for (kind, delta) in [
            ("step.started", ""),
            ("text.started", ""),
            ("text.delta", "D"),
            ("text.delta", "atenbankfreie Tests verwenden.\n\n"),
            ("text.delta", "[Folge-Intent erstellen](yoloforge://direct/follow-up)"),
        ] {
            state.apply("ses_live", &event(&format!("session.{kind}"), "ses_live", "msg_a", 0, delta));
        }
        let text = state.text.value.clone();
        for (native, expected) in [
            ("", text.as_str()),
            ("D", text.as_str()),
            ("Datenbankfreie", text.as_str()),
            ("Datenbankfreie Tests verwenden.\n\n[", text.as_str()),
            ("Different native text", "Different native text"),
            ("Datenbankfreie Tests verwenden.\n\n[Longer native text", "Datenbankfreie Tests verwenden.\n\n[Longer native text"),
        ] {
            let mut messages = vec![json!({"id":"msg_a","type":"assistant",
                "content":[{"type":"text","text":native}]})];
            state.clone().overlay(&mut messages);
            assert_eq!(messages[0]["content"][0]["text"], expected);
        }
        let mut completed = vec![json!({"id":"msg_a","type":"assistant","finish":"stop",
            "time":{"completed":12},"content":[{"type":"text","text":"D"}]})];
        state.clone().overlay(&mut completed);
        assert_eq!(completed[0]["content"][0]["text"], "D");
        state.apply("ses_live", &event("session.text.ended", "ses_live", "msg_a", 0, ""));
        let mut ended = vec![json!({"id":"msg_a","type":"assistant","content":[{"type":"text","text":"D"}]})];
        state.overlay(&mut ended);
        assert_eq!(ended[0]["content"][0]["text"], text);
        assert!(ended[0]["finish"].is_null(), "streaming text must not invent completion");
    }

    #[test]
    fn live_fragments_do_not_replace_later_parts_or_completed_messages() {
        let mut state = Fragments::default();
        for (kind, ordinal, delta) in [
            ("step.started", 0, ""),
            ("text.started", 0, ""),
            ("text.delta", 0, "Erster"),
        ] {
            state.apply(
                "ses_live",
                &event(
                    &format!("session.{kind}"),
                    "ses_live",
                    "msg_a",
                    ordinal,
                    delta,
                ),
            );
        }
        let projected =
            json!({"id":"msg_a","type":"assistant","content":[{"type":"text","text":""}]});
        let mut messages = vec![projected.clone()];
        state.clone().overlay(&mut messages);
        assert_eq!(messages[0]["content"][0]["text"], "Erster");

        messages[0]["content"] =
            json!([{"type":"text","text":"Erster Satz"},{"type":"text","text":""}]);
        state.clone().overlay(&mut messages);
        assert_eq!(messages[0]["content"][1]["text"], "");
        state.apply(
            "ses_live",
            &event("session.text.started", "ses_live", "msg_a", 1, ""),
        );
        state.apply(
            "ses_live",
            &event("session.text.delta", "ses_other", "msg_a", 1, "fremd"),
        );
        state.apply(
            "ses_live",
            &event("session.text.delta", "ses_live", "msg_a", 0, "alter Block"),
        );
        state.apply(
            "ses_live",
            &event("session.text.delta", "ses_live", "msg_a", 1, "Zweiter"),
        );
        state.clone().overlay(&mut messages);
        assert_eq!(messages[0]["content"][1]["text"], "Zweiter");

        messages[0] = projected;
        messages[0]["time"] = json!({"completed":12});
        state.overlay(&mut messages);
        assert_eq!(messages[0]["content"][0]["text"], "");
    }

    #[tokio::test]
    async fn live_output_uses_deltas_received_during_native_history_read() {
        let state = Arc::new(Mutex::new(Fragments::default()));
        for kind in ["step.started", "text.started"] {
            state.lock().unwrap().apply("ses_live",
                &event(&format!("session.{kind}"), "ses_live", "msg_live", 0, ""));
        }
        state.lock().unwrap().apply("ses_live", &event("session.text.delta", "ses_live", "msg_live", 0, "D"));
        let during_read = state.clone();
        let router = Router::new().route("/api/session/ses_live/message", get(move || {
            during_read.lock().unwrap().apply("ses_live", &event("session.text.delta",
                "ses_live", "msg_live", 0, "atenbankfreie Tests verwenden."));
            async { Json(json!({"data":[{"id":"msg_live","type":"assistant",
                "content":[{"type":"text","text":"D"}]}],"positions":{"msg_live":7},"cursor":{"next":null}})) }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = OpenCodeClient::from_credentials(endpoint.clone(), "test-password".into()).unwrap();
        let live = LiveOutput { endpoint, session:"ses_live".into(), state, task:tokio::spawn(async {}) };
        let messages = live.page(&client, "ses_live").await.unwrap();
        assert_eq!(messages[0]["content"][0]["text"], "Datenbankfreie Tests verwenden.");
        server.abort();
    }

    #[tokio::test]
    async fn live_output_samples_partial_text_and_running_tools_before_final_scan() {
        let frames = format!(
            ": heartbeat\r\n\r\n{}",
            [
                json!({"type":"server.connected"}),
                event("session.step.started", "ses_live", "msg_live", 0, ""),
                event("session.text.started", "ses_live", "msg_live", 0, ""),
                event("session.text.delta", "ses_live", "msg_live", 0, "Zwischen"),
                event("session.text.delta", "ses_live", "msg_live", 0, "stand ✓"),
            ]
            .into_iter()
            .map(|event| format!("data: {event}\r\n\r\n"))
            .collect::<String>()
        );
        let native_message = json!({"id":"msg_live","type":"assistant","time":{"created":1},"content":[
            {"type":"text","text":""},
            {"type":"tool","id":"call_1","name":"read","time":{"created":1},"state":{"status":"running","input":{"path":"README.md"}}}
        ]});
        let mock = Router::new()
            .route(
                "/api/event",
                get(move || {
                    let frames = frames.clone();
                    async move {
                        Response::builder()
                            .header("content-type", "text/event-stream; charset=utf-8")
                            .body(Body::from(frames))
                            .unwrap()
                    }
                }),
            )
            .route(
                "/api/session/ses_live/message",
                get(move || {
                    let message = native_message.clone();
                    async move { Json(json!({"data":[message],"positions":{"msg_live":7},"cursor":{"next":null}})) }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
        let client =
            OpenCodeClient::from_credentials(endpoint.clone(), "test-password".into()).unwrap();
        let state = Arc::new(Mutex::new(Fragments::default()));
        read_feed(
            reqwest::Client::new().get(format!("{endpoint}/api/event")),
            "ses_live",
            &state,
            &mut None,
            None,
        )
        .await
        .unwrap();
        let live = LiveOutput {
            endpoint,
            session: "ses_live".into(),
            state,
            task: tokio::spawn(async {}),
        };
        let sampled = live.page(&client, "ses_live").await.unwrap();
        assert_eq!(sampled[0]["content"][0]["text"], "Zwischenstand ✓");
        assert_eq!(sampled[0]["content"][1]["state"]["status"], "running");
        assert!(factory_core::native_archive::NativeArchiveMessage::from_wire(&sampled[0]).is_ok());
        let (native, _) = client.archive_page("ses_live", None).await.unwrap();
        assert_eq!(native[0]["content"][0]["text"], "");
        assert_eq!(native[0]["content"][1], sampled[0]["content"][1]);
        server.abort();
    }
}
