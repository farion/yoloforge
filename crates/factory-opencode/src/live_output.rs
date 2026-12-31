use super::OpenCodeClient;
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    time::Duration,
};
use tokio::{
    sync::{oneshot, Notify},
    task::JoinHandle,
};

#[derive(Default)]
struct Changes {
    revision: AtomicU64,
    execution: AtomicU64,
    published: AtomicU64,
    wakeup: Mutex<Option<Weak<Notify>>>,
}

impl Changes {
    fn changed(&self) {
        self.execution.fetch_add(1, Ordering::Release);
        self.output_changed();
    }

    fn output_changed(&self) {
        self.revision.fetch_add(1, Ordering::Release);
        self.publish();
    }

    fn publish(&self) {
        self.published
            .store(self.revision.load(Ordering::Acquire), Ordering::Release);
        if let Some(wakeup) = self.wakeup.lock().unwrap().as_ref().and_then(Weak::upgrade) {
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
    /// Observe the existing native feed without fetching any session history.
    /// The empty scope is service-wide activity, not a synthetic session.
    pub fn observe_activity(&self, sessions: &std::collections::BTreeSet<String>) -> LiveOutput {
        self.start_observing("", Some(sessions.clone())).0
    }
    fn start_observing(
        &self,
        session: &str,
        activity: Option<std::collections::BTreeSet<String>>,
    ) -> (LiveOutput, oneshot::Receiver<()>) {
        let state = Arc::new(Mutex::new(Fragments {
            family: activity.clone().unwrap_or_default(),
            activity_dirty: activity.map(|_| Default::default()),
            ..Fragments::default()
        }));
        let (ready, wait) = oneshot::channel();
        let task = tokio::spawn(observe(
            self.clone(),
            session.to_owned(),
            state.clone(),
            ready,
        ));
        (
            LiveOutput {
                endpoint: self.endpoint().to_owned(),
                session: session.to_owned(),
                state,
                task,
            },
            wait,
        )
    }

    pub async fn observe_live_output(&self, session: &str) -> LiveOutput {
        let (output, ready) = self.start_observing(session, None);
        let _ = tokio::time::timeout(Duration::from_millis(500), ready).await;
        output
    }

    /// Direct delivery need not wait for the optional live feed. The durable
    /// native history remains the source of truth for the turn.
    pub fn observe_live_output_in_background(&self, session: &str) -> LiveOutput {
        self.start_observing(session, None).0
    }
}

impl LiveOutput {
    /// Only admission depends on the service catalog. Running and held
    /// sessions receive their own execution events on the same connection.
    pub fn watch_catalog(&self, enabled: bool) {
        self.state.lock().unwrap().watch_catalog = enabled;
    }
    pub fn take_activity_sessions(&self) -> std::collections::BTreeSet<String> {
        self.state
            .lock()
            .unwrap()
            .activity_dirty
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }
    pub fn take_statistics_sessions(&self) -> std::collections::BTreeSet<String> {
        std::mem::take(&mut self.state.lock().unwrap().statistics_dirty)
    }
    pub fn watch_activity_sessions(&self, sessions: &std::collections::BTreeSet<String>) {
        self.state.lock().unwrap().family = sessions.clone();
    }
    pub fn revision(&self) -> u64 {
        self.state
            .lock()
            .unwrap()
            .changes
            .published
            .load(Ordering::Acquire)
    }

    /// Sample both counters under the feed lock so a concurrent stop, form or
    /// reconnect can never be acknowledged by a text-only delivery.
    pub fn revisions(&self) -> (u64, u64) {
        let state = self.state.lock().unwrap();
        (
            state.changes.published.load(Ordering::Acquire),
            state.changes.execution.load(Ordering::Acquire),
        )
    }

    pub fn wake_on_change(&self, wakeup: &Arc<Notify>) {
        *self.state.lock().unwrap().changes.wakeup.lock().unwrap() = Some(Arc::downgrade(wakeup));
    }

    pub async fn page(&self, client: &OpenCodeClient, session: &str) -> Result<Vec<Value>> {
        let revision = self.state.lock().unwrap().projection_revision;
        let cached = (self.endpoint == client.endpoint() && self.session == session)
            .then(|| self.state.lock().unwrap().projection.clone())
            .flatten()
            .filter(|(observed, _)| *observed == revision);
        let mut messages = if let Some((_, messages)) = cached {
            messages
        } else {
            let messages = client.live_archive_page(session).await?;
            let mut state = self.state.lock().unwrap();
            if self.endpoint == client.endpoint()
                && self.session == session
                && state.projection_revision == revision
                && state.projection_ready(&messages)
            {
                state.projection = Some((revision, messages.clone()));
            }
            messages
        };
        // Use the newest deltas, including those received during the HTTP read.
        let fragments = (self.endpoint == client.endpoint() && self.session == session)
            .then(|| self.state.lock().unwrap().overlay_snapshot());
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
            let _ = read_feed(request, &session, &state, &mut ready, Some(&native)).await;
        }
        // Deltas are not replayed after disconnect. Keep the visible prefix,
        // but don't append again until a fresh start identifies a new block.
        {
            let mut state = state.lock().unwrap();
            state.connected = false;
            state.projection = None;
            state.projection_revision = state.projection_revision.wrapping_add(1);
            state.text.ordinal = None;
            state.reasoning.ordinal = None;
            if !session.is_empty() {
                state.changes.changed();
            }
        }
        drop(ready.take());
        tokio::time::sleep(Duration::from_secs(if session.is_empty() { 30 } else { 1 })).await;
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
    loop {
        let chunk = response.chunk().await?;
        let Some(chunk) = chunk else {
            break;
        };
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
                    if let Some(native) = native.filter(|_| !session.is_empty()) {
                        // Subscribe first, then recover the existing family.
                        // Events arriving during recovery remain in this feed.
                        let family = session_family(native, session).await?;
                        state.lock().unwrap().family = family;
                    }
                    {
                        let mut state = state.lock().unwrap();
                        let family = state.family.clone();
                        if let Some(dirty) = state.activity_dirty.as_mut() {
                            dirty.extend(family);
                        }
                        state.changes.changed();
                    }
                    if let Some(ready) = ready.take() {
                        let _ = ready.send(());
                    }
                } else if session.is_empty() {
                    if activity_event(&event) {
                        state.lock().unwrap().apply("", &event);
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

fn activity_event(event: &Value) -> bool {
    event["type"].as_str().is_some_and(|kind| {
        kind != "session.viewed"
            && !text_delta(kind)
            && [
                "session.",
                "message.",
                "form.",
                "permission.",
                "inbox.",
                "statistics.",
            ]
            .iter()
            .any(|prefix| kind.starts_with(prefix))
            || shell_event(kind)
            || statistics_event(kind)
    })
}
fn shell_event(kind: &str) -> bool {
    matches!(kind, "shell.created" | "shell.exited" | "shell.deleted")
}
fn statistics_event(kind: &str) -> bool {
    kind == "rpc.yoloforge.statistics"
        || kind.starts_with("statistics.")
        || kind == "session.usage.recorded"
}
fn text_delta(kind: &str) -> bool {
    matches!(kind, "session.text.delta" | "session.reasoning.delta")
}

async fn session_family(
    client: &OpenCodeClient,
    root: &str,
) -> Result<std::collections::BTreeSet<String>> {
    let mut family = std::collections::BTreeSet::from([root.to_owned()]);
    let mut pending = std::collections::VecDeque::from([root.to_owned()]);
    while let Some(parent) = pending.pop_front() {
        let mut cursor = None;
        loop {
            let (children, next) = client.session_children(&parent, cursor.as_deref()).await?;
            for child in children {
                let id = child["id"]
                    .as_str()
                    .context("Native child session has no identity")?;
                if family.insert(id.to_owned()) {
                    pending.push_back(id.to_owned());
                }
            }
            match next {
                Some(next) => {
                    ensure!(
                        cursor.as_ref() != Some(&next),
                        "Native child session cursor did not advance"
                    );
                    cursor = Some(next);
                }
                None => break,
            }
        }
    }
    Ok(family)
}

#[derive(Clone, Default)]
struct Fragments {
    statistics_dirty: std::collections::BTreeSet<String>,
    running_shells: std::collections::BTreeMap<String, String>,
    watch_catalog: bool,
    message: String,
    connected: bool,
    text: Part,
    reasoning: Part,
    changes: Arc<Changes>,
    family: std::collections::BTreeSet<String>,
    activity_dirty: Option<std::collections::BTreeSet<String>>,
    projection_revision: u64,
    projection: Option<(u64, Vec<Value>)>,
}

#[derive(Clone, Default)]
struct Part {
    // Ordinals reset per step. Count starts across the message as well, so
    // a delta cannot fill a different (later) projected block of the same kind.
    count: usize,
    ordinal: Option<u64>,
    value: String,
}

struct Overlay {
    message: String,
    text: Part,
    reasoning: Part,
}

impl Fragments {
    fn overlay_snapshot(&self) -> Overlay {
        Overlay {
            message: self.message.clone(),
            text: self.text.clone(),
            reasoning: self.reasoning.clone(),
        }
    }

    fn projection_ready(&self, messages: &[Value]) -> bool {
        let Some(content) = messages
            .iter()
            .find(|message| message["id"] == self.message)
            .and_then(|message| message["content"].as_array())
        else {
            return false;
        };
        [("text", &self.text), ("reasoning", &self.reasoning)]
            .into_iter()
            .all(|(kind, part)| {
                content.iter().filter(|item| item["type"] == kind).count() >= part.count
            })
    }

    fn apply(&mut self, session: &str, event: &Value) {
        let data = &event["data"];
        let kind = event["type"].as_str().unwrap_or("");
        // Shell inventory and durable measurements have their own consumers.
        // Neither admits a prompt, delivers a decision or ends an agent turn.
        if !session.is_empty() && (shell_event(kind) || statistics_event(kind)) {
            return;
        }
        // Native exit frames only carry the shell ID. A shell in a different
        // project must not trigger control reads for every running command.
        let owner = if matches!(kind, "shell.exited" | "shell.deleted") {
            data["id"]
                .as_str()
                .and_then(|id| self.running_shells.remove(id))
        } else {
            None
        };
        let target = data["sessionID"]
            .as_str()
            .or_else(|| data["form"]["sessionID"].as_str())
            .or_else(|| data["info"]["metadata"]["sessionID"].as_str())
            .or(owner.as_deref());
        if kind == "shell.created" {
            if let (Some(id), Some(sid)) = (data["info"]["id"].as_str(), target) {
                if sid == session || self.family.contains(sid) {
                    self.running_shells.insert(id.to_owned(), sid.to_owned());
                }
            }
        }
        if kind == "session.created"
            && data["parentID"]
                .as_str()
                .is_some_and(|parent| parent == session || self.family.contains(parent))
        {
            if let Some(id) = target {
                self.family.insert(id.to_owned());
            }
        }
        let global = kind == "location.shutdown"
            || self.watch_catalog
                && matches!(
                    kind,
                    "config.updated"
                        | "model.updated"
                        | "provider.updated"
                        | "credential.updated"
                        | "credential.switched"
                        | "integration.updated"
                        | "skill.updated"
                );
        if global
            || (kind != "session.viewed"
                && target.is_some_and(|id| id == session || self.family.contains(id)))
        {
            if statistics_event(kind) {
                if let Some(id) = target {
                    self.statistics_dirty.insert(id.to_owned());
                    self.changes.output_changed();
                }
                return;
            }
            if !text_delta(kind) {
                self.projection_revision = self.projection_revision.wrapping_add(1);
            }
            if let Some(dirty) = self.activity_dirty.as_mut() {
                if let Some(target) = target {
                    dirty.insert(target.to_owned());
                }
                if global {
                    dirty.extend(self.family.iter().cloned());
                }
                if kind == "session.created" {
                    if let Some(parent) = data["parentID"].as_str() {
                        dirty.insert(parent.to_owned());
                    }
                }
            }
            // Child output is imported by the family observer. A token or a
            // tool progress update cannot change the parent's execution state.
            if !session.is_empty()
                && matches!(
                    kind,
                    "session.tool.input.started"
                        | "session.tool.input.delta"
                        | "session.tool.input.ended"
                        | "session.tool.called"
                        | "session.tool.progress"
                        | "session.tool.success"
                        | "session.tool.failed"
                        | "session.step.started"
                        | "session.step.first-token"
                        | "session.step.streamed"
                        | "session.step.ended"
                        | "session.usage.updated"
                        | "session.instructions.updated"
                        | "session.renamed"
                        | "session.text.started"
                        | "session.text.delta"
                        | "session.text.ended"
                        | "session.reasoning.started"
                        | "session.reasoning.delta"
                        | "session.reasoning.ended"
                )
            {
                if target == Some(session) {
                    self.changes.output_changed();
                }
            } else {
                self.changes.changed();
            }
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
                    running_shells: std::mem::take(&mut self.running_shells),
                    watch_catalog: self.watch_catalog,
                    changes: self.changes.clone(),
                    family: self.family.clone(),
                    projection_revision: self.projection_revision,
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
}

impl Overlay {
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
                if matching.next().is_none()
                    && last["text"].as_str().is_some_and(|text| {
                        text.len() < part.value.len() && part.value.starts_with(text)
                    })
                {
                    last["text"] = Value::String(part.value);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/live_output/tests.rs"]
mod tests;
