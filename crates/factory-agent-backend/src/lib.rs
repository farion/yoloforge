//! Exchangeable agent backends for the Runner. See `docs/agent-backends.md`.
//!
//! Wire payloads (sessions, messages, forms, permissions) use the Factory's
//! existing native schemas (`factory_core::native_archive`, `native_questions`),
//! which Factory storage, GUI and Android already consume. Optional features are
//! listed in `capabilities()`; unsupported calls fail with [`Unsupported`].
#![allow(async_fn_in_trait)]

use anyhow::Result;
use factory_core::{CompactionState, ExcerptMessage, OpenCodeStatus, PromptFile, PromptImage, QuestionKind, QuestionState};
pub use factory_opencode::{discussion_permissions, session_permissions, ObservationReadFailed, OpenCodeClient};
use serde_json::Value;
use std::{collections::BTreeMap, fmt, path::Path};

mod opencode;
pub mod sidecar;

pub mod launch;
pub use sidecar::SidecarClient;

/// Allowed `session_items` kinds besides `inbox`, `form` and `permission`.
pub const LATEST_ASSISTANT: &str = "message?type=assistant&order=desc&limit=1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendKind {
    OpenCode,
    ClaudeCode,
}

impl fmt::Display for BackendKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OpenCode => "opencode",
            Self::ClaudeCode => "claude-code",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capability {
    PromptQueue,
    Compaction,
    SessionArchive,
    SessionLifecycle,
    PermissionUpdate,
    RepoSkills,
    Mcp,
    TerminalAttach,
    ProviderReadiness,
}

impl Capability {
    pub const ALL: [Capability; 9] = [
        Self::PromptQueue, Self::Compaction, Self::SessionArchive, Self::SessionLifecycle,
        Self::PermissionUpdate, Self::RepoSkills, Self::Mcp, Self::TerminalAttach, Self::ProviderReadiness,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PromptQueue => "prompt-queue",
            Self::Compaction => "compaction",
            Self::SessionArchive => "session-archive",
            Self::SessionLifecycle => "session-lifecycle",
            Self::PermissionUpdate => "permission-update",
            Self::RepoSkills => "repo-skills",
            Self::Mcp => "mcp",
            Self::TerminalAttach => "terminal-attach",
            Self::ProviderReadiness => "provider-readiness",
        }
    }
}

/// A capability the backend does not offer. Never replaced by a simulation.
#[derive(Debug)]
pub struct Unsupported {
    pub backend: BackendKind,
    pub capability: Capability,
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Agenten-Backend {} unterstützt {} nicht", self.backend, self.capability.as_str())
    }
}
impl std::error::Error for Unsupported {}

/// The backend can never run this request (e.g. a model it cannot serve); retrying will not help.
#[derive(Debug)]
pub struct Rejected(pub String);

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Rejected {}

/// Contract shared by all agent backends. Method names and semantics follow the
/// established OpenCode adapter so that Runner reconciliation stays unchanged.
pub trait AgentBackend {
    fn kind(&self) -> BackendKind;
    fn capabilities(&self) -> &'static [Capability];
    fn endpoint(&self) -> &str;
    fn supports(&self, capability: Capability) -> bool {
        self.capabilities().contains(&capability)
    }
    fn unsupported<T>(&self, capability: Capability) -> Result<T> {
        Err(Unsupported { backend: self.kind(), capability }.into())
    }

    async fn status(&self) -> OpenCodeStatus;
    #[allow(clippy::too_many_arguments)]
    async fn create_session(&self, id: &str, directory: &str, command: &str, provider: &str, model: &str,
        permissions: Option<Value>, direct: bool) -> Result<()>;
    async fn session(&self, id: &str) -> Result<Option<Value>>;
    async fn active(&self, session: &str) -> Result<bool>;
    async fn interrupt(&self, session: &str) -> Result<()>;
    async fn prompt_with_materialized_files(&self, session: &str, id: &str, text: &str,
        images: &[PromptImage], files: &[PromptFile], queue: bool) -> Result<()>;
    async fn message(&self, session: &str, id: &str) -> Result<Option<Value>>;
    /// `kind`: `inbox`, `form`, `permission` or [`LATEST_ASSISTANT`].
    async fn session_items(&self, session: &str, kind: &str) -> Result<Value>;
    async fn excerpt(&self, session: &str, prompt_id: &str) -> Result<(Vec<ExcerptMessage>, bool, Option<String>)>;
    async fn archive_page(&self, session: &str, cursor: Option<&str>) -> Result<(Vec<Value>, Option<String>)>;
    async fn question_detail(&self, session: &str, kind: QuestionKind, id: &str) -> Result<Option<Value>>;
    async fn reply_question(&self, session: &str, kind: QuestionKind, id: &str, answer: &Value) -> Result<QuestionState>;

    async fn queue_prompt_with_files(&self, _session: &str, _id: &str, _text: &str,
        _images: &[PromptImage], _files: &[PromptFile]) -> Result<()> {
        self.unsupported(Capability::PromptQueue)
    }
    async fn steer_inbox_prompt(&self, _session: &str, _id: &str) -> Result<bool> {
        self.unsupported(Capability::PromptQueue)
    }
    async fn compact(&self, _session: &str, _id: &str) -> Result<CompactionState> {
        self.unsupported(Capability::Compaction)
    }
    async fn compaction_state(&self, _session: &str, _id: &str) -> Result<CompactionState> {
        self.unsupported(Capability::Compaction)
    }
    async fn set_session_archived(&self, _session: &str, _archived: bool) -> Result<()> {
        self.unsupported(Capability::SessionArchive)
    }
    async fn archive_session(&self, session: &str) -> Result<()> {
        self.set_session_archived(session, true).await
    }
    async fn delete_session(&self, _id: &str) -> Result<()> {
        self.unsupported(Capability::SessionLifecycle)
    }
    async fn ensure_no_session_children(&self, _id: &str) -> Result<()> {
        self.unsupported(Capability::SessionLifecycle)
    }
    async fn session_children(&self, _id: &str, _cursor: Option<&str>) -> Result<(Vec<Value>, Option<String>)> {
        self.unsupported(Capability::SessionLifecycle)
    }
    async fn set_session_permissions(&self, _id: &str, _permissions: &Value) -> Result<()> {
        self.unsupported(Capability::PermissionUpdate)
    }
    async fn repo_skill_paths(&self, _directory: &str) -> Result<Value> {
        self.unsupported(Capability::RepoSkills)
    }
    async fn local_mcp_statuses(&self, _directory: &str) -> Result<BTreeMap<String, String>> {
        self.unsupported(Capability::Mcp)
    }
    async fn connect_local_mcp(&self, _directory: &str, _name: &str, _command: &[String]) -> Result<()> {
        self.unsupported(Capability::Mcp)
    }
    async fn connect_remote_mcp(&self, _directory: &str, _name: &str, _url: &str, _token: &str) -> Result<()> {
        self.unsupported(Capability::Mcp)
    }
    async fn remove_local_mcp_probe(&self, _directory: &str) {}
    async fn terminal_command(&self, _id: &str, _directory: &Path) -> Result<std::process::Command> {
        self.unsupported(Capability::TerminalAttach)
    }
    async fn project_terminal_command(&self, _directory: &Path) -> Result<std::process::Command> {
        self.unsupported(Capability::TerminalAttach)
    }
    async fn readiness(&self, _directory: &str, _provider: &str, _model: &str) -> Result<String> {
        self.unsupported(Capability::ProviderReadiness)
    }
}

/// Static dispatch over the available backends.
pub enum Backend {
    OpenCode(OpenCodeClient),
    Sidecar(SidecarClient),
}

macro_rules! each {
    ($self:ident, $b:ident => $e:expr) => {
        match $self {
            Backend::OpenCode($b) => $e,
            Backend::Sidecar($b) => $e,
        }
    };
}

impl Backend {
    /// Reads a private service registration file; `protocol` selects the sidecar client.
    pub fn from_registration(path: &Path) -> Result<Self> {
        let registration: Value = serde_json::from_slice(&std::fs::read(path)?)?;
        match registration["protocol"].as_str() {
            None => OpenCodeClient::from_registration(path).map(Self::OpenCode),
            Some(sidecar::PROTOCOL) => SidecarClient::new(
                registration["url"].as_str().unwrap_or_default().into(),
                registration["token"].as_str().unwrap_or_default().into(),
            ).map(Self::Sidecar),
            Some(other) => anyhow::bail!("Unbekanntes Agenten-Backend-Protokoll {other}"),
        }
    }
    pub fn from_credentials(url: String, password: String) -> Result<Self> {
        OpenCodeClient::from_credentials(url, password).map(Self::OpenCode)
    }

    /// The sidecar writes every pulled prompt to its transcript before running it and admits a prompt
    /// ID only once, so the caller's empty-messages-and-inbox check already proves nothing ran.
    pub async fn session_log_is_empty(&self, session: &str) -> Result<bool> {
        match self {
            Self::OpenCode(client) => client.session_log_is_empty(session).await,
            Self::Sidecar(_) => Ok(true),
        }
    }
}

impl From<OpenCodeClient> for Backend {
    fn from(client: OpenCodeClient) -> Self {
        Self::OpenCode(client)
    }
}

impl AgentBackend for Backend {
    fn kind(&self) -> BackendKind { each!(self, b => b.kind()) }
    fn capabilities(&self) -> &'static [Capability] { each!(self, b => AgentBackend::capabilities(b)) }
    fn endpoint(&self) -> &str { each!(self, b => b.endpoint()) }
    async fn status(&self) -> OpenCodeStatus { each!(self, b => b.status().await) }
    async fn create_session(&self, id: &str, directory: &str, command: &str, provider: &str, model: &str,
        permissions: Option<Value>, direct: bool) -> Result<()> {
        if matches!(self, Self::OpenCode(_)) && provider == factory_protocol::models::CLAUDE_CODE_ACCESS {
            return Err(Rejected(format!(
                "Modell {provider}/{model} braucht einen Runner mit Claude-Code-Backend; den Intent einem solchen Runner zuweisen")).into());
        }
        each!(self, b => b.create_session(id, directory, command, provider, model, permissions, direct).await)
    }
    async fn session(&self, id: &str) -> Result<Option<Value>> { each!(self, b => b.session(id).await) }
    async fn active(&self, session: &str) -> Result<bool> { each!(self, b => b.active(session).await) }
    async fn interrupt(&self, session: &str) -> Result<()> { each!(self, b => b.interrupt(session).await) }
    async fn prompt_with_materialized_files(&self, session: &str, id: &str, text: &str,
        images: &[PromptImage], files: &[PromptFile], queue: bool) -> Result<()> {
        each!(self, b => b.prompt_with_materialized_files(session, id, text, images, files, queue).await)
    }
    async fn message(&self, session: &str, id: &str) -> Result<Option<Value>> { each!(self, b => b.message(session, id).await) }
    async fn session_items(&self, session: &str, kind: &str) -> Result<Value> { each!(self, b => b.session_items(session, kind).await) }
    async fn excerpt(&self, session: &str, prompt_id: &str) -> Result<(Vec<ExcerptMessage>, bool, Option<String>)> {
        each!(self, b => b.excerpt(session, prompt_id).await)
    }
    async fn archive_page(&self, session: &str, cursor: Option<&str>) -> Result<(Vec<Value>, Option<String>)> {
        each!(self, b => b.archive_page(session, cursor).await)
    }
    async fn question_detail(&self, session: &str, kind: QuestionKind, id: &str) -> Result<Option<Value>> {
        each!(self, b => b.question_detail(session, kind, id).await)
    }
    async fn reply_question(&self, session: &str, kind: QuestionKind, id: &str, answer: &Value) -> Result<QuestionState> {
        each!(self, b => b.reply_question(session, kind, id, answer).await)
    }
    async fn queue_prompt_with_files(&self, session: &str, id: &str, text: &str,
        images: &[PromptImage], files: &[PromptFile]) -> Result<()> {
        each!(self, b => b.queue_prompt_with_files(session, id, text, images, files).await)
    }
    async fn steer_inbox_prompt(&self, session: &str, id: &str) -> Result<bool> { each!(self, b => b.steer_inbox_prompt(session, id).await) }
    async fn compact(&self, session: &str, id: &str) -> Result<CompactionState> { each!(self, b => b.compact(session, id).await) }
    async fn compaction_state(&self, session: &str, id: &str) -> Result<CompactionState> {
        each!(self, b => b.compaction_state(session, id).await)
    }
    async fn set_session_archived(&self, session: &str, archived: bool) -> Result<()> {
        each!(self, b => b.set_session_archived(session, archived).await)
    }
    async fn archive_session(&self, session: &str) -> Result<()> { each!(self, b => b.archive_session(session).await) }
    async fn delete_session(&self, id: &str) -> Result<()> { each!(self, b => b.delete_session(id).await) }
    async fn ensure_no_session_children(&self, id: &str) -> Result<()> { each!(self, b => b.ensure_no_session_children(id).await) }
    async fn session_children(&self, id: &str, cursor: Option<&str>) -> Result<(Vec<Value>, Option<String>)> {
        each!(self, b => b.session_children(id, cursor).await)
    }
    async fn set_session_permissions(&self, id: &str, permissions: &Value) -> Result<()> {
        each!(self, b => b.set_session_permissions(id, permissions).await)
    }
    async fn repo_skill_paths(&self, directory: &str) -> Result<Value> { each!(self, b => b.repo_skill_paths(directory).await) }
    async fn local_mcp_statuses(&self, directory: &str) -> Result<BTreeMap<String, String>> {
        each!(self, b => b.local_mcp_statuses(directory).await)
    }
    async fn connect_local_mcp(&self, directory: &str, name: &str, command: &[String]) -> Result<()> {
        each!(self, b => b.connect_local_mcp(directory, name, command).await)
    }
    async fn connect_remote_mcp(&self, directory: &str, name: &str, url: &str, token: &str) -> Result<()> {
        each!(self, b => b.connect_remote_mcp(directory, name, url, token).await)
    }
    async fn remove_local_mcp_probe(&self, directory: &str) { each!(self, b => b.remove_local_mcp_probe(directory).await) }
    async fn terminal_command(&self, id: &str, directory: &Path) -> Result<std::process::Command> {
        each!(self, b => b.terminal_command(id, directory).await)
    }
    async fn project_terminal_command(&self, directory: &Path) -> Result<std::process::Command> {
        each!(self, b => b.project_terminal_command(directory).await)
    }
    async fn readiness(&self, directory: &str, provider: &str, model: &str) -> Result<String> {
        each!(self, b => b.readiness(directory, provider, model).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn opencode_runners_reject_the_claude_code_subscription_before_any_request() {
        let backend = Backend::OpenCode(OpenCodeClient::from_credentials("http://127.0.0.1:1".into(), "x".repeat(32)).unwrap());
        let error = backend.create_session("ses_x", "/tmp", "cmd", factory_protocol::models::CLAUDE_CODE_ACCESS, "haiku", None, false)
            .await.unwrap_err();
        assert!(error.downcast_ref::<Rejected>().is_some(), "{error:#}");
    }
}
