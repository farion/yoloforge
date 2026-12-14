use crate::models::ModelSelection;
use factory_core::*;
use serde::{Deserialize, Serialize};

pub const ROLE: &str = "direct";
pub const CAPABILITY: &str = "direct-sessions-v1";
pub const INTENT_APPROVAL: &str = "factory_direct_intent";
pub const FOLLOW_UP_CAPABILITY: &str = "direct-follow-up-intent-v1";
pub const GENERATE_FOLLOW_UP_CAPABILITY: &str = "direct-generate-follow-up-v1";
pub const PROPOSE_FINISH: &str = "factory_direct_propose_finish";
pub const SESSION_OPTIONS_CAPABILITY: &str = "session-options-v1";
pub const DELETE_CAPABILITY: &str = "direct-delete-v1";
pub const ARCHIVE_CAPABILITY: &str = "direct-archive-v1";
/// POST /v1/directs/{id}/prompt accepts work even when a manual Direct is busy.
/// Its Direct response still describes the current turn, not the queued one.
pub const PROMPT_QUEUE_CAPABILITY: &str = "direct-prompt-queue-v1";

/// A Direct prompt keeps the same execution identity while preparing, queued,
/// and running. The mutation request ID is unique across submissions.
pub fn prompt_command_id(request: RequestId) -> CommandId {
    CommandId(request.0)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionOptions {
    pub model: ModelSelection,
    pub optional_mcps: Vec<String>,
    pub mcp_editable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetSessionOptions {
    pub request_id: RequestId,
    pub change: SessionOptionChange,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionOptionChange {
    Model(ModelSelection),
    OptionalMcps(Vec<String>),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteDirect {
    pub request_id: RequestId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectWorktreeDiscard {
    pub request_id: RequestId,
    pub direct_id: CommandId,
    pub prepare_id: CommandId,
    pub last_command_id: CommandId,
    pub remove_worktree: bool,
}

pub fn is_manual_role(role: &str) -> bool {
    matches!(role, ROLE | crate::releases::AGENT_ROLE)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectIntent {
    pub title: String,
    pub prompt: String,
    pub enqueue: bool,
}

impl DirectIntent {
    pub fn from_permission(question: &ExternalQuestion) -> Option<Self> {
        if question.kind != QuestionKind::Permission || question.payload["action"] != INTENT_APPROVAL {
            return None;
        }
        serde_json::from_value(question.payload["metadata"]["direct_intent"].clone()).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectState {
    Open,
    Archiving,
    Archived,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Direct {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default)]
    pub release_agent: bool,
    pub id: CommandId,
    pub project_id: ProjectId,
    pub state: DirectState,
    pub created_unix_ms: u64,
    pub stream_id: Option<StreamId>,
    pub selection: Option<DirectSelection>,
    pub root_command_id: Option<CommandId>,
    pub current_command_id: Option<CommandId>,
    pub preparation_failed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectSelection {
    pub runner_id: RunnerId,
    pub model: Option<ModelSelection>,
    /// None uses the project's optional MCP defaults.
    pub optional_mcps: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateDirect {
    pub request_id: RequestId,
    pub project_id: ProjectId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptDirect {
    pub request_id: RequestId,
    pub prompt: String,
    pub selection: Option<DirectSelection>,
    #[serde(default)]
    pub images: Vec<PromptImage>,
    #[serde(default)]
    pub files: Vec<PromptFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenerateDirectFollowUp {
    pub request_id: RequestId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectFollowUpRun {
    pub command_id: CommandId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DirectFollowUpStatus {
    Waiting,
    Ready { title: String, prompt: String },
    NoProposal,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetDirectArchived {
    pub request_id: RequestId,
    /// Archive an idle Direct without changing its history or worktree.
    /// False only clears a legacy close preparation; archived Directs are read-only.
    pub archived: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectFinishAction { Adopt, Discard }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectFinishPreview {
    pub ready: bool,
    pub source: Option<CommandId>,
    pub changes: Option<String>,
    pub can_adopt: bool,
    #[serde(default)]
    pub can_convert_with_changes: bool,
    #[serde(default)]
    pub proposal: Option<DirectFinishProposal>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectFinishProposal {
    pub action: String,
    pub title: String,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinishDirect {
    pub request_id: RequestId,
    pub action: DirectFinishAction,
    pub source: Option<CommandId>,
}
