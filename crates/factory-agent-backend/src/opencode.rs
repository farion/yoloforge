//! OpenCode V2 backend: pure delegation to the unchanged `OpenCodeClient`.
use crate::{AgentBackend, BackendKind, Capability};
use anyhow::Result;
use factory_core::{CompactionState, ExcerptMessage, OpenCodeStatus, PromptFile, PromptImage, QuestionKind, QuestionState};
use factory_opencode::OpenCodeClient as C;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

impl AgentBackend for C {
    fn kind(&self) -> BackendKind { BackendKind::OpenCode }
    fn capabilities(&self) -> &'static [Capability] { &Capability::ALL }
    fn endpoint(&self) -> &str { C::endpoint(self) }
    async fn status(&self) -> OpenCodeStatus { C::status(self).await }
    async fn create_session(&self, id: &str, directory: &str, command: &str, provider: &str, model: &str,
        permissions: Option<Value>, direct: bool) -> Result<()> {
        C::create_session(self, id, directory, command, provider, model, permissions, direct).await
    }
    async fn session(&self, id: &str) -> Result<Option<Value>> { C::session(self, id).await }
    async fn active(&self, session: &str) -> Result<bool> { C::active(self, session).await }
    async fn interrupt(&self, session: &str) -> Result<()> { C::interrupt(self, session).await }
    async fn prompt_with_materialized_files(&self, session: &str, id: &str, text: &str,
        images: &[PromptImage], files: &[PromptFile], queue: bool) -> Result<()> {
        C::prompt_with_materialized_files(self, session, id, text, images, files, queue).await
    }
    async fn message(&self, session: &str, id: &str) -> Result<Option<Value>> { C::message(self, session, id).await }
    async fn session_items(&self, session: &str, kind: &str) -> Result<Value> { C::session_items(self, session, kind).await }
    async fn excerpt(&self, session: &str, prompt_id: &str) -> Result<(Vec<ExcerptMessage>, bool, Option<String>)> {
        C::excerpt(self, session, prompt_id).await
    }
    async fn archive_page(&self, session: &str, cursor: Option<&str>) -> Result<(Vec<Value>, Option<String>)> {
        C::archive_page(self, session, cursor).await
    }
    async fn question_detail(&self, session: &str, kind: QuestionKind, id: &str) -> Result<Option<Value>> {
        C::question_detail(self, session, kind, id).await
    }
    async fn reply_question(&self, session: &str, kind: QuestionKind, id: &str, answer: &Value) -> Result<QuestionState> {
        C::reply_question(self, session, kind, id, answer).await
    }
    async fn queue_prompt_with_files(&self, session: &str, id: &str, text: &str,
        images: &[PromptImage], files: &[PromptFile]) -> Result<()> {
        C::queue_prompt_with_files(self, session, id, text, images, files).await
    }
    async fn steer_inbox_prompt(&self, session: &str, id: &str) -> Result<bool> { C::steer_inbox_prompt(self, session, id).await }
    async fn compact(&self, session: &str, id: &str) -> Result<CompactionState> { C::compact(self, session, id).await }
    async fn compaction_state(&self, session: &str, id: &str) -> Result<CompactionState> {
        C::compaction_state(self, session, id).await
    }
    async fn set_session_archived(&self, session: &str, archived: bool) -> Result<()> {
        C::set_session_archived(self, session, archived).await
    }
    async fn archive_session(&self, session: &str) -> Result<()> { C::archive_session(self, session).await }
    async fn delete_session(&self, id: &str) -> Result<()> { C::delete_session(self, id).await }
    async fn ensure_no_session_children(&self, id: &str) -> Result<()> { C::ensure_no_session_children(self, id).await }
    async fn session_children(&self, id: &str, cursor: Option<&str>) -> Result<(Vec<Value>, Option<String>)> {
        C::session_children(self, id, cursor).await
    }
    async fn set_session_permissions(&self, id: &str, permissions: &Value) -> Result<()> {
        C::set_session_permissions(self, id, permissions).await
    }
    async fn repo_skill_paths(&self, directory: &str) -> Result<Value> { C::repo_skill_paths(self, directory).await }
    async fn local_mcp_statuses(&self, directory: &str) -> Result<BTreeMap<String, String>> {
        C::local_mcp_statuses(self, directory).await
    }
    async fn connect_local_mcp(&self, directory: &str, name: &str, command: &[String]) -> Result<()> {
        C::connect_local_mcp(self, directory, name, command).await
    }
    async fn connect_remote_mcp(&self, directory: &str, name: &str, url: &str, token: &str) -> Result<()> {
        C::connect_remote_mcp(self, directory, name, url, token).await
    }
    async fn remove_local_mcp_probe(&self, directory: &str) { C::remove_local_mcp_probe(self, directory).await }
    async fn terminal_command(&self, id: &str, directory: &Path) -> Result<std::process::Command> {
        C::terminal_command(self, id, directory).await
    }
    async fn project_terminal_command(&self, directory: &Path) -> Result<std::process::Command> {
        C::project_terminal_command(self, directory).await
    }
    async fn readiness(&self, directory: &str, provider: &str, model: &str) -> Result<String> {
        C::readiness(self, directory, provider, model).await
    }
}
