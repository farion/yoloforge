use crate::models::ModelSelection;
use crate::{SaveTask, SubmitTask};
use factory_core::*;
use serde::{Deserialize, Serialize};

pub const ROLE: &str = "direct";
/// A Chat uses the Runner's durable project main, never an Intent worktree.
pub const CHECKOUT_WORKSPACE: &str = "chat-existing-checkout";

pub fn is_chat(command: &RunnerCommand) -> bool {
    command
        .agent_spec
        .as_ref()
        .is_some_and(|spec| spec.role == ROLE)
}

pub fn uses_checkout(command: &RunnerCommand) -> bool {
    command
        .workspace_spec
        .as_ref()
        .is_some_and(|spec| spec.branch == CHECKOUT_WORKSPACE)
}
/// Emitted only before creating an execution/session or submitting a prompt.
pub const DIRECTORY_START_FAILED: &str =
    "Chat konnte nicht starten; Projektordner nicht geöffnet: ";

pub fn unsent_chat_turn(command: &RunnerCommand) -> bool {
    is_chat(command)
        && command.state == CommandState::Failed
        && matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.phase == AgentPhase::Failed && agent.summary.starts_with(DIRECTORY_START_FAILED))
}

pub const CAPABILITY: &str = "direct-sessions-v1";
pub const INTENT_APPROVAL: &str = "factory_direct_intent";
pub const FOLLOW_UP_CAPABILITY: &str = "direct-follow-up-intent-v1";
pub const PROPOSE_FINISH: &str = "factory_direct_propose_finish";
pub const SESSION_OPTIONS_CAPABILITY: &str = "session-options-v1";
pub const DELETE_CAPABILITY: &str = "direct-delete-v1";
pub const EMPTY_DELETE_CAPABILITY: &str = "direct-delete-empty-v1";
pub const ARCHIVE_CAPABILITY: &str = "direct-archive-v1";
/// POST /v1/directs/{id}/prompt accepts work even when a manual Direct is busy.
/// Its Direct response still describes the current turn, not the queued one.
pub const PROMPT_QUEUE_CAPABILITY: &str = "direct-prompt-queue-v1";

/// Presentation-only observations in the command stream. They never grant a start.
pub const STARTUP_PREFIX: &str = "direct-start:";
pub const SESSION_CREATED_WITHOUT_PROMPT: &str = "Session created; prompt not submitted yet";
pub const PROMPT_DELIVERY_WAIT: &str = "Wartet auf Zustellung";
pub const PROMPT_QUEUED_WAIT: &str = "In Warteschlange";
pub const PROMPT_HISTORY_WAIT: &str = "Wartet auf den Prompt im OpenCode-Verlauf";
pub fn startup_step(progress: Option<&AgentProgress>) -> Option<(&str, &str)> {
    let progress = progress.filter(|p| p.phase == AgentPhase::Starting)?;
    let step = progress.summary.strip_prefix(STARTUP_PREFIX)?;
    Some(step.split_once(':').unwrap_or((step, "")))
}

pub fn startup_progress(command: &RunnerCommand, step: &str, detail: &str) -> AgentProgress {
    AgentProgress {
        session_id: command.session_id(),
        message_id: agent_message_id(command.id),
        phase: AgentPhase::Starting,
        summary: format!("{STARTUP_PREFIX}{step}:{detail}"),
    }
}

pub fn reports_agent_startup(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent
        && command.agent_spec.as_ref().is_some_and(|spec| {
            is_manual_role(&spec.role)
                || is_implementer(command) && !spec.discussion && !command.requires_target_git()
        })
}

/// Late cosmetic updates cannot replace a delivered prompt, an error, or a terminal result.
pub fn accepts_startup_step(command: &RunnerCommand, step: &str) -> bool {
    if command.state == CommandState::Pending && step == "runner_wait" {
        return command.kind == CommandKind::PrepareWorkspace
            && startup_step(command.agent_progress.as_ref()).is_some()
            || reports_agent_startup(command);
    }
    if command.state != CommandState::Accepted {
        return false;
    }
    let current = command.agent_progress.as_ref();
    match command.kind {
        CommandKind::PrepareWorkspace => {
            startup_step(current).is_some()
                && matches!(
                    step,
                    "clone" | "fetch" | "init_repository" | "worktree" | "harness"
                )
        }
        CommandKind::RunAgent => {
            reports_agent_startup(command)
                && current.is_none_or(|p| {
                    startup_step(Some(p)).is_some()
                        || p.phase == AgentPhase::Starting
                            && matches!(
                                p.summary.as_str(),
                                AGENT_START_GRANT | SESSION_CREATED_WITHOUT_PROMPT
                            )
                })
                && matches!(
                    step,
                    "opencode" | "opencode_retry" | "session" | "mcp" | "mcp_wait" | "send"
                )
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "../tests/unit/directs/startup_tests.rs"]
mod startup_tests;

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
    #[serde(default)]
    pub reasoning: Reasoning,
}

/// Runner delivery of a saved selection; acknowledgement follows native receipt.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionSelectionPoll {
    pub ownership_epoch: u64,
    pub settled: Option<RequestId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionSelectionUpdate {
    pub request_id: RequestId,
    pub model: ModelSelection,
    pub reasoning_variant: Option<String>,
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
    Selection {
        model: ModelSelection,
        reasoning: Reasoning,
    },
    OptionalMcps(Vec<String>),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteDirect {
    pub request_id: RequestId,
    /// Leave a chat that has since received work untouched.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_if_empty: bool,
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

/// A failed conversational turn does not close its native session. All stream,
/// workspace, ownership and archive fences still apply at continuation start.
pub fn allows_failed_predecessor(
    spec: &AgentSpec,
    previous: &RunnerCommand,
    result: &Option<CommandOutput>,
) -> bool {
    matches!(result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed)
        && !previous.requires_target_git()
        && previous.agent_spec.as_ref().is_some_and(|prior| {
            !prior.read_only
                && !spec.read_only
                && (is_manual_role(&spec.role) && prior.role == spec.role
                    || (spec.manual_turn || spec.prompt == INTENT_RECOVERY_PROMPT)
                        && prior.role.is_empty())
        })
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/directs/support/direct_and_engineer_continue_after_failure_without_crossing_roles.rs"));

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
        if question.kind != QuestionKind::Permission {
            return None;
        }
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
                request_id,
                project_id,
                id: None,
                expected_revision: Revision(0),
                requested_session: None,
                prompt: self.prompt.clone(),
                images: vec![],
            },
            draft: !self.enqueue,
            files: vec![],
            runner_selection: None,
            include_project_knowledge: None,
            grill_me: None,
            edit_token: None,
        }
    }

    pub fn from_permission(question: &ExternalQuestion) -> Option<Self> {
        if question.kind != QuestionKind::Permission
            || question.payload["action"] != INTENT_APPROVAL
        {
            return None;
        }
        serde_json::from_value(question.payload["metadata"]["direct_intent"].clone()).ok()
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/directs/support/chat_creation_submits_a_saved_draft_or_enqueued_intent.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/directs/support/chat_saved_links_require_a_factory_result_not_merely_approval.rs"
));

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectState {
    Open,
    Archiving,
    Archived,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FollowUpIntent {
    pub ticket_id: TicketId,
    pub title: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Direct {
    /// Snapshot projection keyed by follow_up_key or factory-result:<native message id>.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub follow_ups: std::collections::BTreeMap<String, FollowUpIntent>,
    /// Explicit user decision, scoped to one completed turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deferred_release_command_id: Option<CommandId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout_sync: Option<ChatCheckoutStatus>,
    /// Read-time queue/publication projection; never persisted on the Direct.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_wait: Option<DirectQueueWait>,
    /// Read-time projection of the current turn; never stored on the Direct.
    #[serde(default)]
    pub decision_pending: bool,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatCheckoutStatus {
    pub state: ChatCheckoutPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatCheckoutPhase {
    Running,
    Available,
    Failed,
}

impl ChatCheckoutStatus {
    /// Cache/integration success alone never means that a local checkout received it.
    pub fn from_receipts(
        integrated: bool,
        targets: u64,
        delivered: u64,
        error: Option<String>,
    ) -> Self {
        let state = if integrated && targets > 0 && targets == delivered {
            ChatCheckoutPhase::Available
        } else if error.is_some() {
            ChatCheckoutPhase::Failed
        } else {
            ChatCheckoutPhase::Running
        };
        Self {
            state,
            error: if state == ChatCheckoutPhase::Available {
                None
            } else {
                error
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatCheckoutReport {
    pub commands: Vec<CommandId>,
    pub oid: Option<String>,
    pub error: Option<String>,
}

#[cfg(test)]
#[path = "../tests/unit/directs/chat_checkout_status_tests.rs"]
mod chat_checkout_status_tests;

impl Direct {
    pub fn release_deferred(&self) -> bool {
        self.current_command_id.is_some()
            && self.deferred_release_command_id == self.current_command_id
    }

    pub fn is_unused(&self) -> bool {
        !self.release_agent
            && self.state == DirectState::Open
            && self.selection.is_none()
            && self.stream_id.is_none()
            && self.root_command_id.is_none()
            && self.current_command_id.is_none()
            && self.queue_wait.is_none()
            && !self.decision_pending
            && !self.preparation_failed
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/directs/support/unused_chat_deletion_never_matches_work_or_engineers.rs"
));

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum DirectQueueWait {
    Publication,
    Paused,
    Admission,
    CurrentTurn,
    Retry(String),
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/directs/support/direct_queue_wait_is_optional_and_has_the_same_wire_shape_for_both_clients.rs"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestedAction {
    FollowUp,
    Release,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeferDirectRelease {
    pub request_id: RequestId,
    pub command_id: CommandId,
}

pub const DEFER_RELEASE_CAPABILITY: &str = "direct-defer-release-v1";

/// The same actionable Markdown contract as the conversation renderer.
pub fn suggestion(text: &str) -> Option<(SuggestedAction, &str)> {
    suggestions(text).0.pop().or_else(|| {
        crate::releases::pending_rollout(text).then_some((SuggestedAction::Release, text))
    })
}

/// Each standalone action terminates its own brief. Keep unrelated trailing text.
pub fn suggestions(text: &str) -> (Vec<(SuggestedAction, &str)>, &str) {
    use pulldown_cmark::{Event, Parser, Tag};
    let mut offers = Vec::new();
    if !text.contains("](yoloforge://direct/") {
        return (offers, text);
    }
    let mut start = 0;
    for (event, range) in Parser::new(text).into_offset_iter() {
        let Event::Start(Tag::Link { dest_url, .. }) = event else {
            continue;
        };
        let Some(body) = text[start..range.start].strip_suffix('\n') else {
            continue;
        };
        let Some((brief, blank)) = body.rsplit_once('\n') else {
            continue;
        };
        if !blank.trim().is_empty() || brief.trim().is_empty() {
            continue;
        }
        let line = text[range.start..].split('\n').next().unwrap().trim_end();
        let Some((label, destination)) = line
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(')'))
            .and_then(|s| s.split_once("]("))
        else {
            continue;
        };
        if destination != dest_url.as_ref() {
            continue;
        }
        let action = match (label.trim(), destination) {
            ("Folge-Intent erstellen", "yoloforge://direct/follow-up") => SuggestedAction::FollowUp,
            ("Release anlegen" | "Release vorbereiten", "yoloforge://direct/release")
                if text[range.end..].trim().is_empty() =>
            {
                SuggestedAction::Release
            }
            _ => continue,
        };
        offers.push((action, brief.trim_end()));
        start = text.len() - text[range.end..].trim_start_matches(['\r', '\n']).len();
    }
    (offers, &text[start..])
}

/// Existing clients could only submit the terminal link under the bare message ID.
pub fn follow_up_key(answer: &str, index: usize, count: usize) -> String {
    if index + 1 == count {
        answer.to_owned()
    } else {
        format!("{answer}#follow-up:{index}")
    }
}

/// Execution completion and chat completion are independent. Only an explicit
/// completed signal can finish a chat; offers/decisions survive until a user turn.
pub fn pending_turn_decision(messages: &[serde_json::Value], completed_answer: &str) -> bool {
    let mut decision = TurnDecision::default();
    let mut answered = false;
    for message in messages {
        if message["type"] == "user"
            && !message["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("msg_factory_signal_"))
        {
            decision = TurnDecision::default();
            answered = false;
        } else if message["type"] == "assistant" {
            let Some(parts) = message["content"].as_array() else {
                continue;
            };
            let text = parts
                .iter()
                .filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let signals = parts
                .iter()
                .filter(|p| {
                    p["type"] == "tool"
                        && p["name"] == "factory_turn_signal"
                        && p["state"]["status"] == "completed"
                })
                .filter_map(|p| p["state"]["input"]["status"].as_str())
                .collect::<Vec<_>>();
            let stopped = message["finish"] == "stop";
            answered |= stopped || !signals.is_empty();
            decision.observe(
                stopped,
                &text,
                signals.contains(&"needs_input"),
                signals.contains(&"completed"),
            );
        }
    }
    decision.pending
        || suggestion(completed_answer).is_some()
        || (answered || !completed_answer.is_empty()) && decision.needs_input()
}

/// Small, shared aggregation for native messages and background relational facts.
/// A later completion must not erase an outstanding offer or explicit decision.
#[derive(Default)]
pub struct TurnDecision {
    completed: bool,
    pending: bool,
}

impl TurnDecision {
    pub fn observe(&mut self, stopped: bool, text: &str, needs_input: bool, completed: bool) {
        self.pending |= assistant_decision(stopped, text, needs_input);
        self.completed |= completed;
    }

    pub fn needs_input(&self) -> bool {
        self.pending || !self.completed
    }
}

/// Minimal facts shared by native rendering and relational navigation reads.
/// Completion/idle never clears a previous decision; only a genuine user turn does.
pub fn assistant_decision(stopped: bool, text: &str, needs_input: bool) -> bool {
    needs_input || stopped && suggestion(text).is_some()
}

#[cfg(test)]
#[path = "../tests/unit/directs/decision_tests.rs"]
mod decision_tests;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectSelection {
    pub runner_id: RunnerId,
    pub model: Option<ModelSelection>,
    /// None uses the project's optional MCP defaults.
    pub optional_mcps: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Reasoning::is_inherited")]
    pub reasoning: Reasoning,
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

// Retained for replaying historical follow-up drafting receipts.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectFollowUpRun {
    pub command_id: CommandId,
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
pub enum DirectFinishAction {
    Adopt,
    Discard,
}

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
