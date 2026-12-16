use crate::models::ModelSelection;
use crate::{SaveTask, SubmitTask};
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

/// Presentation-only observations in the command stream. They never grant a start.
pub const STARTUP_PREFIX: &str = "direct-start:";
pub const SESSION_CREATED_WITHOUT_PROMPT: &str = "Session created; prompt not submitted yet";
pub const PROMPT_DELIVERY_WAIT: &str = "Prompt wartet auf Zustellung durch OpenCode";
pub const PROMPT_QUEUED_WAIT: &str = "Prompt wartet in der OpenCode-Warteschlange";
pub const PROMPT_HISTORY_WAIT: &str = "Wartet auf den Prompt im OpenCode-Verlauf";
pub fn startup_step(progress: Option<&AgentProgress>) -> Option<(&str, &str)> {
    let progress = progress.filter(|p| p.phase == AgentPhase::Starting)?;
    let step = progress.summary.strip_prefix(STARTUP_PREFIX)?;
    Some(step.split_once(':').unwrap_or((step, "")))
}

pub fn startup_progress(command: &RunnerCommand, step: &str, detail: &str) -> AgentProgress {
    AgentProgress {
        session_id: command.session_id(), message_id: agent_message_id(command.id),
        phase: AgentPhase::Starting,
        summary: format!("{STARTUP_PREFIX}{step}:{detail}"),
    }
}

pub fn reports_agent_startup(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent && command.agent_spec.as_ref().is_some_and(|spec|
        is_manual_role(&spec.role) || is_implementer(command) && !spec.discussion && !command.requires_target_git())
}

/// Late cosmetic updates cannot replace a delivered prompt, an error, or a terminal result.
pub fn accepts_startup_step(command: &RunnerCommand, step: &str) -> bool {
    if command.state == CommandState::Pending && step == "runner_wait" {
        return command.kind == CommandKind::PrepareWorkspace && startup_step(command.agent_progress.as_ref()).is_some()
            || reports_agent_startup(command);
    }
    if command.state != CommandState::Accepted { return false; }
    let current = command.agent_progress.as_ref();
    match command.kind {
        CommandKind::PrepareWorkspace => startup_step(current).is_some()
            && matches!(step, "clone" | "fetch" | "init_repository" | "worktree" | "harness"),
        CommandKind::RunAgent => reports_agent_startup(command)
            && current.is_none_or(|p| startup_step(Some(p)).is_some()
                || p.phase == AgentPhase::Starting && matches!(p.summary.as_str(),
                    AGENT_START_GRANT | SESSION_CREATED_WITHOUT_PROMPT))
            && matches!(step, "opencode" | "opencode_retry" | "session" | "mcp" | "mcp_wait" | "send"),
        _ => false,
    }
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn late_startup_updates_do_not_replace_command_outcomes_or_regular_waits() {
        let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
            "ownership_epoch": 1, "kind": "run_agent", "state": "accepted", "created_unix_ms": 1,
            "agent_spec": {"role": ROLE, "prompt": "", "profile": ExecutionProfile::default()}
        })).unwrap();
        command.state = CommandState::Pending;
        assert!(accepts_startup_step(&command, "runner_wait"));
        assert!(!accepts_startup_step(&command, "session"));
        command.state = CommandState::Accepted;
        assert!(!accepts_startup_step(&command, "runner_wait"));
        assert!(accepts_startup_step(&command, "opencode"));
        assert!(!accepts_startup_step(&command, "clone"));
        command.agent_spec.as_mut().unwrap().role = "implementer".into();
        assert!(accepts_startup_step(&command, "mcp_wait"));
        command.agent_spec.as_mut().unwrap().discussion = true;
        assert!(!accepts_startup_step(&command, "opencode"));
        command.agent_spec.as_mut().unwrap().discussion = false;
        let mut progress = startup_progress(&command, "session", "");
        progress.summary = AGENT_START_GRANT.into();
        command.agent_progress = Some(progress.clone());
        assert!(accepts_startup_step(&command, "session"));
        for summary in [PROMPT_DELIVERY_WAIT, PROMPT_QUEUED_WAIT, PROMPT_HISTORY_WAIT, "Wartet auf MCP: GitHub"] {
            progress.summary = summary.into();
            command.agent_progress = Some(progress.clone());
            assert!(!accepts_startup_step(&command, "send"));
        }
        progress.phase = AgentPhase::Running;
        command.agent_progress = Some(progress);
        assert!(!accepts_startup_step(&command, "opencode_retry"));
        command.agent_progress = None;
        command.state = CommandState::Failed;
        assert!(!accepts_startup_step(&command, "send"));
    }
}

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
    pub fn native_request(question: &ExternalQuestion) -> ExternalQuestion {
        let mut native = question.clone();
        if Self::from_permission(question).is_some() {
            if let Some(payload) = native.payload.as_object_mut() {
                payload.remove("ticket_id");
                payload.remove("stage");
            }
        }
        native
    }

    /// Factory projects these existing payload fields from direct_intents and
    /// the current ticket row; they are not part of the native request.
    pub fn saved_result(question: &ExternalQuestion) -> Option<(TicketId, bool)> {
        if question.kind != QuestionKind::Permission { return None; }
        let draft = match question.payload["stage"].as_str()? {
            "draft" => true,
            "queued" => false,
            _ => return None,
        };
        Some((question.payload["ticket_id"].as_str()?.parse().ok()?, draft))
    }

    pub fn submission(&self, project_id: ProjectId, request_id: RequestId) -> SubmitTask {
        SubmitTask {
            task: SaveTask {
                request_id, project_id, id: None, expected_revision: Revision(0),
                requested_session: None, prompt: self.prompt.clone(), images: vec![],
            },
            draft: !self.enqueue, files: vec![], runner_selection: None,
            include_project_knowledge: None, grill_me: None, edit_token: None,
        }
    }

    pub fn from_permission(question: &ExternalQuestion) -> Option<Self> {
        if question.kind != QuestionKind::Permission || question.payload["action"] != INTENT_APPROVAL {
            return None;
        }
        serde_json::from_value(question.payload["metadata"]["direct_intent"].clone()).ok()
    }
}

#[test]
fn chat_creation_submits_a_saved_draft_or_enqueued_intent() {
    let project = ProjectId::new();
    for enqueue in [false, true] {
        let intent = DirectIntent { title: "Suche verbessern".into(),
            prompt: "Suche verbessern\n\nNach Datum sortieren.".into(), enqueue };
        let request = RequestId::new();
        let submission = intent.submission(project, request);
        assert_eq!(submission.draft, !enqueue);
        assert_eq!(submission.task.prompt, intent.prompt);
        assert_eq!(submission.task.project_id, project);
        assert_eq!(submission.task.request_id, request);
        assert_eq!(submission.task.expected_revision, Revision(0));
        assert!(submission.task.id.is_none());
        assert!(submission.task.requested_session.is_none(), "the Direct must remain independent");
    }
}

#[test]
fn chat_saved_links_require_a_factory_result_not_merely_approval() {
    let ticket = TicketId::new();
    let mut question = ExternalQuestion { kind: QuestionKind::Permission, external_id: "chat".into(),
        payload: serde_json::json!({"action":INTENT_APPROVAL,
            "metadata":{"direct_intent":{"title":"Title","prompt":"Brief","enqueue":false}}}) };
    assert!(DirectIntent::saved_result(&question).is_none());
    let original = question.clone();
    for (stage, draft) in [("draft", true), ("queued", false)] {
        question.payload["ticket_id"] = serde_json::json!(ticket);
        question.payload["stage"] = stage.into();
        assert_eq!(DirectIntent::saved_result(&question), Some((ticket, draft)));
        assert_eq!(DirectIntent::native_request(&question), original, "saved links cannot change native request identity");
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
