//! Client for the `agent-backend-v1` sidecar protocol (backends/claude-code).
use crate::{AgentBackend, BackendKind, Capability, Rejected, Unsupported, LATEST_ASSISTANT};
use anyhow::{bail, ensure, Context, Result};
use factory_core::{native_archive::NativeArchiveMessage, ExcerptMessage, OpenCodeStatus, PromptFile, PromptImage, QuestionKind, QuestionState};
use factory_opencode::{excerpt, ObservationReadFailed};
use factory_protocol::models::KeyModelProvider;
use reqwest::{Client, Method, StatusCode, Url};
use serde_json::{json, Value};
use std::time::Duration;

pub const PROTOCOL: &str = "agent-backend-v1";
const CAPABILITIES: &[Capability] = &[Capability::SessionArchive, Capability::SessionLifecycle];

/// Runner-side default for Claude Code sessions: autonomous work inside the
/// worktree, everything else goes to the Factory. Session rules are appended
/// after it and win (last matching rule), e.g. read-only `* deny`.
pub fn baseline_rules() -> Value {
    // toolsearch only loads deferred tool schemas (e.g. factory_handoff); asking would stall every handoff.
    let allow = ["read", "glob", "grep", "list", "edit", "bash", "todowrite", "task", "toolsearch"];
    Value::Array(allow.iter().map(|action| json!({"action":action,"resource":"*","effect":"allow"})).collect())
}

pub struct SidecarClient {
    client: Client,
    url: String,
    token: String,
}

impl SidecarClient {
    pub fn new(url: String, token: String) -> Result<Self> {
        let parsed = Url::parse(&url)?;
        ensure!(parsed.scheme() == "http" && parsed.host_str() == Some("127.0.0.1") && parsed.path() == "/"
            && parsed.username().is_empty() && parsed.password().is_none() && parsed.query().is_none(),
            "Agent-Backend-Sidecar muss auf http://127.0.0.1:<port>/ laufen");
        ensure!(token.len() >= 32, "Sidecar-Token fehlt oder ist zu kurz");
        let client = Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30)).build()?;
        Ok(Self { client, url: url.trim_end_matches('/').into(), token })
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Result<(StatusCode, Value)> {
        let observing = method == Method::GET;
        let mut request = self.client.request(method, format!("{}{path}", self.url))
            .bearer_auth(&self.token).header("x-agent-backend-protocol", "1");
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.map_err(|_| transport(observing))?;
        let status = response.status();
        let value = response.json::<Value>().await.unwrap_or(Value::Null);
        Ok((status, value))
    }

    /// Same contract as the OpenCode adapter: 404 → None, failed reads are observation failures.
    async fn request(&self, method: Method, path: &str, body: Option<Value>) -> Result<Option<Value>> {
        let observing = method == Method::GET;
        let (status, value) = self.call(method, path, body).await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            let message = value["message"].as_str().unwrap_or("").chars().take(300).collect::<String>();
            if observing {
                return Err(ObservationReadFailed(format!("Sidecar read HTTP {}: {message}", status.as_u16())).into());
            }
            bail!("Claude-Code-Sidecar HTTP {}: {message}", status.as_u16());
        }
        Ok(Some(value["data"].clone()))
    }

    async fn get_list(&self, path: &str) -> Result<Value> {
        let value = self.request(Method::GET, path, None).await?.context("Sidecar-Session fehlt")?;
        ensure!(value.is_array(), "Ungültige Sidecar-Liste");
        Ok(value)
    }

    async fn page(&self, path: &str) -> Result<Value> {
        let (status, value) = self.call(Method::GET, path, None).await?;
        if !status.is_success() || !value["data"].is_array() {
            return Err(ObservationReadFailed(format!("Sidecar-Nachrichtenseite HTTP {}", status.as_u16())).into());
        }
        Ok(value)
    }

    async fn steer(&self, session: &str, id: &str, text: &str, images: &[PromptImage], files: &[PromptFile]) -> Result<()> {
        safe_id(session)?;
        safe_id(id)?;
        factory_core::validate_images(images).map_err(anyhow::Error::msg)?;
        factory_core::validate_files(files).map_err(anyhow::Error::msg)?;
        let body = json!({"id":id,"text":text,"delivery":"steer",
            "images": images.iter().map(|i| json!({"mime":i.mime,"data":i.data})).collect::<Vec<_>>(),
            "metadata": prompt_metadata(images, files)});
        let data = self.request(Method::POST, &format!("/v1/sessions/{session}/prompts"), Some(body)).await?;
        ensure!(data.as_ref().is_some_and(|d| d["id"] == id), "Prompt admission not confirmed");
        ensure!(data.as_ref().is_some_and(|d| d["text"] == text), "Prompt payload differs");
        Ok(())
    }
}

fn transport(observing: bool) -> anyhow::Error {
    if observing {
        ObservationReadFailed("Claude-Code-Sidecar nicht erreichbar".into()).into()
    } else {
        anyhow::anyhow!("Claude-Code-Sidecar nicht erreichbar")
    }
}

fn safe_id(id: &str) -> Result<()> {
    ensure!(!id.is_empty() && id.len() < 200 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'), "Ungültige Session-/Nachrichten-ID");
    Ok(())
}

/// Messages that the archive schema rejects stay visible as plaintext instead of breaking the upload.
pub fn archive_safe(message: Value) -> Value {
    if NativeArchiveMessage::from_wire(&message).is_ok() {
        return message;
    }
    let mut fallback = json!({
        "id": message["id"].as_str().unwrap_or("msg_cc_unknown"),
        "type": "synthetic",
        "text": format!("[claude-code:nicht abbildbar]\n{}", serde_json::to_string_pretty(&message).unwrap_or_default()),
    });
    if let Some(session) = message["sessionID"].as_str() {
        fallback["sessionID"] = json!(session);
    }
    if let Some(created) = message.pointer("/time/created").filter(|v| v.is_number()) {
        fallback["time"] = json!({"created": created});
    }
    fallback
}

fn anthropic(provider: &str) -> bool {
    provider == "anthropic" || provider == factory_protocol::models::CLAUDE_CODE_ACCESS || KeyModelProvider::from_access_id(provider) == Some(KeyModelProvider::Anthropic)
}

impl AgentBackend for SidecarClient {
    fn kind(&self) -> BackendKind { BackendKind::ClaudeCode }
    fn capabilities(&self) -> &'static [Capability] { CAPABILITIES }
    fn endpoint(&self) -> &str { &self.url }

    async fn status(&self) -> OpenCodeStatus {
        match self.call(Method::GET, "/v1/info", None).await {
            Ok((status, info)) if status.is_success() && info["protocol"] == PROTOCOL => OpenCodeStatus::Ready {
                version: format!("claude-code/{}", info["claude_version"].as_str().or(info["sdk_version"].as_str()).unwrap_or("?")) },
            Ok((status, info)) if status.is_success() => OpenCodeStatus::Unsupported {
                version: info["protocol"].as_str().unwrap_or("?").chars().take(80).collect() },
            _ => OpenCodeStatus::Unavailable,
        }
    }

    async fn create_session(&self, id: &str, directory: &str, command: &str, provider: &str, model: &str,
        permissions: Option<Value>, direct: bool) -> Result<()> {
        safe_id(id)?;
        if !anthropic(provider) {
            return Err(Rejected(format!(
                "Modell {provider}/{model} ist im Claude-Code-Backend nicht verfügbar; für diesen Runner ein Anthropic-Modell wählen")).into());
        }
        let body = json!({"id":id,"directory":directory,"command":command,"provider":provider,"model":model,
            "permissions":permissions,"baseline":baseline_rules(),"direct":direct});
        let data = self.request(Method::POST, "/v1/sessions", Some(body)).await?;
        ensure!(data.as_ref().and_then(|d| d["id"].as_str()) == Some(id), "Session creation not confirmed");
        Ok(())
    }

    async fn session(&self, id: &str) -> Result<Option<Value>> {
        safe_id(id)?;
        self.request(Method::GET, &format!("/v1/sessions/{id}"), None).await
    }

    async fn active(&self, session: &str) -> Result<bool> {
        let data = self.request(Method::GET, "/v1/active", None).await?.context("Active sessions unavailable")?;
        Ok(data.as_object().context("Invalid active sessions response")?.contains_key(session))
    }

    async fn interrupt(&self, session: &str) -> Result<()> {
        safe_id(session)?;
        self.request(Method::POST, &format!("/v1/sessions/{session}/interrupt"), Some(json!({}))).await?;
        Ok(())
    }

    async fn prompt_with_materialized_files(&self, session: &str, id: &str, text: &str,
        images: &[PromptImage], files: &[PromptFile], queue: bool) -> Result<()> {
        if queue {
            return Err(Unsupported { backend: self.kind(), capability: Capability::PromptQueue }.into());
        }
        self.steer(session, id, text, images, files).await
    }

    /// The sidecar has one inbox: an idle session starts the turn, a running one runs it as the next turn.
    /// The Runner only queues continuations after answered forms, where the session is idle.
    async fn queue_prompt_with_files(&self, session: &str, id: &str, text: &str,
        images: &[PromptImage], files: &[PromptFile]) -> Result<()> {
        self.steer(session, id, text, images, files).await
    }

    async fn message(&self, session: &str, id: &str) -> Result<Option<Value>> {
        safe_id(session)?;
        safe_id(id)?;
        self.request(Method::GET, &format!("/v1/sessions/{session}/messages/{id}"), None).await
    }

    async fn session_items(&self, session: &str, kind: &str) -> Result<Value> {
        safe_id(session)?;
        match kind {
            "inbox" => self.get_list(&format!("/v1/sessions/{session}/inbox")).await,
            "form" | "permission" => self.get_list(&format!("/v1/sessions/{session}/requests?kind={kind}")).await,
            LATEST_ASSISTANT => Ok(self.page(&format!("/v1/sessions/{session}/messages?type=assistant&order=desc&limit=1")).await?["data"].clone()),
            _ => bail!("Invalid session resource"),
        }
    }

    async fn excerpt(&self, session: &str, prompt_id: &str) -> Result<(Vec<ExcerptMessage>, bool, Option<String>)> {
        safe_id(session)?;
        let page = self.page(&format!("/v1/sessions/{session}/messages?order=desc&limit=32")).await?;
        let older_prompt_confirmed = excerpt::prompt_may_be_on_older_page(&page)
            && self.message(session, prompt_id).await.ok().flatten()
                .is_some_and(|m| m["id"] == prompt_id && m["type"] == "user");
        let activity = excerpt::activity(&page, prompt_id, older_prompt_confirmed);
        let (messages, older_omitted) = excerpt::project(page)?;
        Ok((messages, older_omitted, activity))
    }

    async fn archive_page(&self, session: &str, cursor: Option<&str>) -> Result<(Vec<Value>, Option<String>)> {
        safe_id(session)?;
        let query = match cursor {
            Some(cursor) => format!("limit=16&cursor={}", cursor.parse::<u64>().context("Invalid archive cursor")?),
            None => "limit=16&order=asc".into(),
        };
        let page = self.page(&format!("/v1/sessions/{session}/messages?{query}")).await?;
        let messages = page["data"].as_array().context("Archive messages missing")?;
        ensure!(messages.len() <= 16, "Archive page limit exceeded");
        let next = page["cursor"]["next"].as_str().map(String::from);
        ensure!(next.as_deref() != cursor || next.is_none(), "Archive cursor did not advance");
        Ok((messages.iter().cloned().map(archive_safe).collect(), next))
    }

    async fn question_detail(&self, session: &str, _kind: QuestionKind, id: &str) -> Result<Option<Value>> {
        safe_id(session)?;
        safe_id(id)?;
        self.request(Method::GET, &format!("/v1/sessions/{session}/requests/{id}"), None).await
    }

    async fn reply_question(&self, session: &str, kind: QuestionKind, id: &str, answer: &Value) -> Result<QuestionState> {
        safe_id(session)?;
        safe_id(id)?;
        let body = if kind == QuestionKind::Form { json!({"answer":answer}) } else { answer.clone() };
        let Ok((status, _)) = self.call(Method::POST, &format!("/v1/sessions/{session}/requests/{id}/reply"), Some(body)).await else {
            return Ok(QuestionState::Unknown);
        };
        Ok(if status.is_success() { QuestionState::Answered }
            else if status == StatusCode::BAD_REQUEST { QuestionState::Rejected }
            else { QuestionState::Unknown })
    }

    async fn set_session_archived(&self, session: &str, archived: bool) -> Result<()> {
        safe_id(session)?;
        self.request(Method::POST, &format!("/v1/sessions/{session}/archive"), Some(json!({"archived":archived})))
            .await?.context("Sidecar-Session fehlt beim Archivieren")?;
        Ok(())
    }

    async fn delete_session(&self, id: &str) -> Result<()> {
        safe_id(id)?;
        self.request(Method::DELETE, &format!("/v1/sessions/{id}"), None).await?;
        ensure!(self.session(id).await?.is_none(), "Sidecar session removal not confirmed");
        Ok(())
    }

    /// Claude Code runs subagents inside the parent session; there are never child sessions.
    async fn ensure_no_session_children(&self, id: &str) -> Result<()> {
        safe_id(id)
    }

    async fn session_children(&self, id: &str, _cursor: Option<&str>) -> Result<(Vec<Value>, Option<String>)> {
        safe_id(id)?;
        Ok((Vec::new(), None))
    }
}

/// Mirrors the OpenCode adapter so Runner digest checks on the projected prompt stay identical.
fn prompt_metadata(images: &[PromptImage], files: &[PromptFile]) -> Value {
    if images.is_empty() && files.is_empty() {
        return Value::Null;
    }
    let mut metadata = json!({"factory_images": factory_core::image_digest(images)});
    if !files.is_empty() {
        metadata["factory_files"] = json!(factory_core::files_digest(files));
    }
    metadata
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unprojectable_messages_become_visible_plaintext() {
        let valid = json!({"id":"msg_a","sessionID":"ses_a","type":"assistant","content":[{"type":"text","text":"ok"}]});
        assert_eq!(archive_safe(valid.clone()), valid);
        let foreign = json!({"id":"msg_b","sessionID":"ses_a","type":"assistant","time":{"created":5},
            "content":[{"type":"mcp__x__y_unknown_part"}]});
        assert!(NativeArchiveMessage::from_wire(&foreign).is_err());
        let safe = archive_safe(foreign);
        assert!(NativeArchiveMessage::from_wire(&safe).is_ok());
        assert_eq!(safe["id"], "msg_b");
        assert_eq!(safe["time"]["created"], 5);
        assert!(safe["text"].as_str().unwrap().contains("mcp__x__y_unknown_part"));
    }

    #[test]
    fn only_anthropic_models_and_loopback_sidecars_are_accepted() {
        assert!(anthropic("anthropic"));
        assert!(anthropic(factory_protocol::models::CLAUDE_CODE_ACCESS));
        assert!(!anthropic("factory-openai-0"));
        assert!(SidecarClient::new("http://localhost:1/".into(), "x".repeat(43)).is_err());
        assert!(SidecarClient::new("http://127.0.0.1:1/".into(), "short".into()).is_err());
        assert!(SidecarClient::new("http://127.0.0.1:1/".into(), "x".repeat(43)).is_ok());
    }
}
