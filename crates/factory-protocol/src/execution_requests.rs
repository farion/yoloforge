// Execution, session and mutation wire vocabulary in crate context.
/// Explicitly retry the current failed execution without creating another intent.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryTask {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub previous_command: CommandId,
}

pub const INTENT_ACTION_CAPABILITY: &str = "intent-actions-v1";
pub const MANUAL_INTENT_ACCEPTANCE_CAPABILITY: &str = "manual-intent-acceptance-v1";
pub const UNARCHIVE_CAPABILITY: &str = "chat-intent-unarchive-v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentAction {
    Requeue,
    Implement,
    Validate,
    Merge,
    Accept,
    Unarchive,
    Archive,
}
impl IntentAction {
    /// State permission is shared by server and clients. Connection, revision,
    /// ownership and outstanding native work remain additional safety fences.
    pub fn permitted_by(self, state: TicketState) -> bool {
        match self {
            Self::Requeue => {
                state.permits("enqueue") || state.permits("reopen") || state.permits("retry")
            }
            Self::Implement => {
                state.permits("implement") || state.permits("retry") || state.permits("reopen")
            }
            Self::Validate => state.permits("validate"),
            Self::Merge => state.permits("approve"),
            Self::Accept => state.permits("accept") || state == TicketState::MergerExhausted,
            Self::Archive | Self::Unarchive => state.permits("reopen"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunIntentAction {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub action: IntentAction,
}

pub const DELETE_FAILED_TASK_CAPABILITY: &str = "delete-failed-intent-v1";
pub const CANCEL_INTENT_CAPABILITY: &str = "cancel-intent-v1";
pub const DELETE_INACTIVE_TASK_CAPABILITY: &str = "delete-inactive-intent-v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteInactiveTask {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub execution_command: Option<CommandId>,
}

/// Operator attestation after reconciling an old result in Git.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReconcilePublication {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub command_id: CommandId,
    pub base_branch: String,
    pub integrated_snapshot: String,
    pub target_commit: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteFailedTask {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub failed_command: CommandId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommandExecutionContext {
    pub command: RunnerCommand,
    pub stream: Workstream,
    pub tickets: Vec<Ticket>,
    pub project_has_active_commands: bool,
    pub is_latest_stream_agent: bool,
    #[serde(default)]
    pub factory_managed: bool,
}

impl Snapshot {
    /// Use only the intent's own execution, not the latest run in a shared session.
    pub fn task_result_summary(&self, ticket: &Ticket) -> Option<&str> {
        let id = ticket.execution_command.filter(|_| !ticket.draft)?;
        let command = self.commands.iter().find(|command| command.id == id)?;
        if command.kind != CommandKind::RunAgent
            || command.state != CommandState::Succeeded
            || command
                .agent_spec
                .as_ref()
                .is_some_and(|spec| spec.read_only)
        {
            return None;
        }
        let Some(CommandOutput::Agent { agent }) = &command.result else {
            return None;
        };
        let summary = agent.summary.trim();
        (agent.phase == AgentPhase::Succeeded && !summary.is_empty()).then_some(summary)
    }
}

/// A user-directed follow-up. All execution settings come from the target session.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptSession {
    pub request_id: RequestId,
    pub prompt: String,
    #[serde(default)]
    pub images: Vec<PromptImage>,
    #[serde(default)]
    pub files: Vec<PromptFile>,
}

pub const SESSION_PROMPT_QUEUE_CAPABILITY: &str = "session-prompt-queue-v1";
pub const SESSION_PROMPT_CONTINUATION_CAPABILITY: &str = "session-prompt-continuation-v1";
pub const SESSION_PROMPT_STEERING_CAPABILITY: &str = "session-prompt-steering-v3";
pub const SESSION_INTERRUPT_CAPABILITY: &str = "session-interrupt-v1";

/// Pin cancellation to an execution, never to whichever turn runs later.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterruptSession {
    pub request_id: RequestId,
    pub command_id: CommandId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionInterruptPoll {
    pub ownership_epoch: u64,
    pub settled: Option<RequestId>,
    /// Settlement only: false means this execution never acquired a native
    /// session. Later queued prompts must not depend on its missing journal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_session_present: Option<bool>,
}

pub fn session_interruptible(command: &RunnerCommand) -> bool {
    matches!(
        command.state,
        CommandState::Pending | CommandState::Accepted
    ) && command.kind == CommandKind::RunAgent
        && command
            .agent_spec
            .as_ref()
            .is_some_and(|s| factory_agent_name(&s.role).is_none())
}
pub const SESSION_PROMPT_DELIVERY_CAPABILITY: &str = "session-prompt-delivery-v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptDelivery {
    #[default]
    Queue,
    Steer,
    Interrupt,
    Cancel,
}

impl PromptDelivery {
    pub fn native(self) -> &'static str {
        if matches!(self, Self::Queue) {
            "queue"
        } else {
            "steer"
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PromptDeliveryState {
    pub sequence: u64,
    pub prompt: String,
    pub attachments: Vec<String>,
    pub command_id: CommandId,
    pub prompt_request_id: RequestId,
    pub operation_id: RequestId,
    pub requested: PromptDelivery,
    /// Native observation or transient dispatch: preparing, queue, steer,
    /// interrupting, delivered or cancelled. Interruption is never a queue mode.
    pub actual: String,
    pub pending: bool,
    pub interrupt_dispatched: bool,
    pub error: Option<String>,
}

impl PromptDeliveryState {
    /// Terminal delivery belongs to native history, not the provisional inbox.
    /// `pending` describes an action receipt and cannot undo native consumption.
    pub fn is_terminal(&self) -> bool {
        matches!(self.actual.as_str(), "delivered" | "cancelled")
    }

    pub fn can_change(&self) -> bool {
        (!self.pending && matches!(self.actual.as_str(), "queue" | "steer"))
            || (self.actual == "preparing" && self.operation_id == self.prompt_request_id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangePromptDelivery {
    pub request_id: RequestId,
    pub command_id: CommandId,
    pub prompt_request_id: RequestId,
    pub delivery: PromptDelivery,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PromptDeliveryPoll {
    pub ownership_epoch: u64,
    pub after: u64,
    #[serde(default)]
    pub observations: Vec<PromptDeliveryState>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueSessionPrompt {
    pub request_id: RequestId,
    pub prompt: String,
    #[serde(default)]
    pub images: Vec<PromptImage>,
    #[serde(default)]
    pub files: Vec<PromptFile>,
    #[serde(default)]
    pub allow_continuation: bool,
    #[serde(default)]
    pub delivery: PromptDelivery,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteerSessionPrompt {
    pub request_id: RequestId,
    pub command_id: CommandId,
    pub prompt_request_id: RequestId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionPromptSteeringPoll {
    pub ownership_epoch: u64,
    /// Only promote items already admitted to the native inbox.
    pub after: u64,
    pub settled: Option<RequestId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueuedPromptReceipt {
    pub request_id: RequestId,
    pub command_id: CommandId,
    pub root: CommandId,
    /// The prompt starts a continuation rather than entering the current turn's native inbox.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub continuation: bool,
}

pub fn queued_prompt_message_id(id: RequestId) -> String {
    format!("msg_factory_queue_{}", id.0.simple())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueuedSessionPrompt {
    pub sequence: u64,
    pub input: PromptSession,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionPromptQueuePoll {
    pub ownership_epoch: u64,
    pub after: u64,
    pub seal: bool,
}

pub const MANUAL_SESSION_CAPABILITY: &str = "manual-session-v1";
pub const SESSION_CHAT_CAPABILITY: &str = "session-chat-v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ManualPromptReceipt {
    #[serde(flatten)]
    pub command: RunnerCommand,
    /// Compatibility name: the turn is durably deferred until its predecessor
    /// settles and project capacity is available, not yet in the Runner outbox.
    #[serde(default)]
    pub waiting_for_previous: bool,
}
pub const DISCUSSION_CAPABILITY: &str = "intent-discussion-v1";
pub const DISCUSSION_PROMPT_CAPABILITY: &str = "intent-discussion-prompt-v1";
pub const IMPLEMENTATION_PROMPT_CAPABILITY: &str = "intent-implementation-prompt-v1";
pub const DISCUSSION_OPEN_NOTE: &str = "Diskussion offen";
pub const IMPLEMENT_DISCUSSION: &str = "Umsetzung aus Diskussion angefordert";
pub const DISCUSSION_CLOSED_NOTE: &str = "Diskussion abgeschlossen";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscussionAction {
    Close,
    Resume,
    Implement,
}
impl DiscussionAction {
    pub fn permitted_by(self, state: TicketState) -> bool {
        match self {
            Self::Close => state.permits("close"),
            Self::Implement => state.permits("implement") && state.permits("close"),
            Self::Resume => state == TicketState::DiscussionClosed && state.permits("reopen"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SetDiscussion {
    pub request_id: RequestId,
    pub action: DiscussionAction,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetSessionManual {
    pub request_id: RequestId,
    pub manual: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ObservedTokenTotals {
    #[serde(default)]
    pub by_intent: std::collections::BTreeMap<TicketId, u64>,
    pub by_session: std::collections::BTreeMap<CommandId, u64>,
    pub by_execution: std::collections::BTreeMap<CommandId, u64>,
}

impl ObservedTokenTotals {
    fn is_empty(&self) -> bool {
        self.by_intent.is_empty() && self.by_session.is_empty() && self.by_execution.is_empty()
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/token_totals_preserve_intent_only_payloads_and_accept_older_servers.rs"));

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetControl {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub action: ControlAction,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryControl {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub previous_request: RequestId,
    pub expected_proof: ContainmentProof,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestTermination {
    pub request_id: RequestId,
    pub expected_stream_revision: Revision,
    pub runtime: RuntimeRef,
    pub previous_request: Option<RequestId>,
    pub reason: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffStream {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub checkpoint_command: CommandId,
    pub target_runner: RunnerId,
    pub reason: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestReview {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub checkpoint_command: CommandId,
    pub expected_target_commit: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestIntegration {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub review_command: CommandId,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetScheduler {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub enabled: bool,
    pub runner_ids: Vec<RunnerId>,
    pub max_parallel: u8,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetDependencies {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub depends_on: Vec<TicketId>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportTermination {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
    pub state: TerminationState,
    pub proof: Option<RemovalProof>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportControl {
    /// Runner observation after a successful session read and activity check.
    /// Only a closed owner's confirmed missing session can release a native stop;
    /// absence of this field never authorizes releasing a normal pause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_session_present: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<ContainmentProof>,
    pub control_request: RequestId,
    pub ownership_epoch: u64,
    pub state: PauseState,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionSnapshot {
    #[serde(default)]
    pub family: bool,
    pub ownership_epoch: u64,
    pub questions: Vec<ExternalQuestion>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerQuestion {
    pub request_id: RequestId,
    /// Kept only to replay requests persisted by older clients.
    #[serde(
        default,
        rename = "expected_revision",
        skip_serializing_if = "Option::is_none"
    )]
    pub legacy_revision: Option<Revision>,
    pub answer: serde_json::Value,
}

/// Retry an existing native form answer without supplying a new answer or grant.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryFormAnswer {
    pub request_id: RequestId,
    pub expected_revision: Revision,
}
pub const QUESTION_ANSWER_IMAGES_CAPABILITY: &str = "question-answer-images-v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerQuestionWithImages {
    pub request_id: RequestId,
    #[serde(
        default,
        rename = "expected_revision",
        skip_serializing_if = "Option::is_none"
    )]
    pub legacy_revision: Option<Revision>,
    pub answer: serde_json::Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<PromptImage>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunnerQuestion {
    #[serde(flatten)]
    pub question: Question,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answer_images: Vec<PromptImage>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerDelivery {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
    pub answer_request: RequestId,
    pub state: QuestionState,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateStream {
    pub request_id: RequestId,
    pub project_id: ProjectId,
    pub goal: String,
    pub runner_id: RunnerId,
    pub ticket_ids: Vec<TicketId>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnqueueCommand {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub kind: CommandKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateProfile {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub profile: ExecutionProfile,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObserveAgent {
    pub ownership_epoch: u64,
    pub progress: AgentProgress,
}
/// Concrete operation attempted by the Runner, independent of the last native
/// execution phase. Never inferred from diagnostic prose by clients.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRecoveryAction {
    ReconnectOpenCode,
    RestoreSession,
    DeliverPrompt,
    DeliverFollowup,
    ModelMissing,
    ModelMismatch,
    WaitForSession,
    WaitForPromptReceipt,
    WaitForRuntime,
    StorageFull,
    PermissionDenied,
    InternalError,
    McpProblem,
    GitFailure,
    ExternalFileMissing,
    ModelUnavailable,
    ServiceUnavailable,
    WaitForWorktree,
    WaitForTurn,
    ControlFailure,
}

impl AgentRecoveryAction {
    pub fn wait_state(self, review: bool) -> Option<TicketState> {
        Some(match (self, review) {
            (Self::WaitForWorktree, false) => TicketState::WaitingWorktree,
            (Self::WaitForWorktree, true) => TicketState::ValidationWaitingWorktree,
            (Self::WaitForTurn, false) => TicketState::ExecutionWaitingTurn,
            (Self::WaitForTurn, true) => TicketState::ValidationWaitingTurn,
            _ => return None,
        })
    }
    /// An actual blocker, not a transient operation. Clients never parse prose.
    pub fn failure_state(self, review: bool) -> Option<TicketState> {
        use AgentRecoveryAction::*;
        Some(match (self, review) {
            (StorageFull, false) => TicketState::StorageFull,
            (StorageFull, true) => TicketState::ValidationStorageFull,
            (PermissionDenied, false) => TicketState::PermissionDenied,
            (PermissionDenied, true) => TicketState::ValidationPermissionDenied,
            (ModelMissing | ModelUnavailable, false) => TicketState::ExecutionModelMissing,
            (ModelMissing | ModelUnavailable, true) => TicketState::ValidationModelProblem,
            (McpProblem, false) => TicketState::ExecutionMcpProblem,
            (McpProblem, true) => TicketState::ValidationMcpProblem,
            (GitFailure, false) => TicketState::GitFailure,
            (GitFailure, true) => TicketState::ValidationGitFailure,
            (ExternalFileMissing, false) => TicketState::FileMissing,
            (ExternalFileMissing, true) => TicketState::ValidationFileMissing,
            (ServiceUnavailable, false) => TicketState::ServiceUnavailable,
            (ServiceUnavailable, true) => TicketState::ValidationServiceUnavailable,
            (InternalError | ModelMismatch | WaitForSession, false) => TicketState::InternalFailure,
            (InternalError | ModelMismatch | WaitForSession, true) => {
                TicketState::ValidationBlocked
            }
            (ControlFailure, false) => TicketState::ExecutionControlFailure,
            (ControlFailure, true) => TicketState::ValidationControlFailure,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObserveAgentReport {
    pub ownership_epoch: u64,
    pub progress: AgentProgress,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<AgentRecoveryAction>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckCommand {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandResult {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
    pub result: CommandOutput,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateProject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<ProjectLogo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub request_id: RequestId,
    pub name: String,
    pub repository: String,
    pub base_branch: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupProject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub request_id: RequestId,
    pub project_id: Option<ProjectId>,
    pub expected_revision: Revision,
    pub name: String,
    pub repository: String,
    pub base_branch: String,
    pub profile: ExecutionProfile,
    pub setup: ProjectSetup,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectSetupResult {
    pub project: Project,
    pub stream: Workstream,
    pub command: RunnerCommand,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateProject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_project_logs: Option<bool>,
    /// Omitted: keep existing logo. Present with image=null: remove it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<ProjectLogoUpdate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub name: Option<String>,
    pub repository: Option<String>,
    pub base_branch: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetProjectMirror {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub runner_id: RunnerId,
    /// Empty removes this runner's mirror.
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectLogoUpdate {
    pub image: Option<ProjectLogo>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportExcerpt {
    pub ownership_epoch: u64,
    pub excerpt: SessionExcerpt,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateTicket {
    pub request_id: RequestId,
    pub project_id: ProjectId,
    pub title: String,
    pub description: String,
    pub acceptance_criteria: String,
    pub priority: u8,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveTask {
    #[serde(default)]
    pub requested_session: Option<CommandId>,
    pub request_id: RequestId,
    pub id: Option<TicketId>,
    pub expected_revision: Revision,
    pub project_id: ProjectId,
    pub prompt: String,
    pub images: Vec<PromptImage>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmitTask {
    /// Omit to keep the current assignment; an explicit null runner selects Auto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner_selection: Option<IntentRunnerSelection>,
    /// Omit to keep the saved setting, or enable access for a new Intent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_project_knowledge: Option<bool>,
    /// Omit to keep the current interview preference (off for new Intents).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grill_me: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_token: Option<RequestId>,
    pub task: SaveTask,
    pub draft: bool,
    #[serde(default)]
    pub files: Vec<PromptFile>,
}

pub const INTENT_RUNNER_CAPABILITY: &str = "intent-runner-selection-v1";
pub const INTENT_GRILL_ME_CAPABILITY: &str = "intent-grill-me-v1";

pub mod project_knowledge;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentRunnerSelection {
    pub runner_id: Option<RunnerId>,
}
pub mod input_purges;
pub mod mcp;
pub mod models;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeginTaskEdit {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_queued: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_token: Option<RequestId>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskEdit {
    pub ticket: Ticket,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_project_knowledge: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grill_me: bool,
    pub edit_token: RequestId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_mcps: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntentDependency {
    pub id: TicketId,
    pub revision: Revision,
    pub project_id: ProjectId,
    pub key: String,
    pub title: String,
    pub status: TicketState,
    pub integrated: bool,
    pub cycle: bool,
}
/// Saved Intent options, read without entering edit mode or taking an edit lock.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntentSettings {
    #[serde(default)]
    pub dependencies: Vec<IntentDependency>,
    pub revision: Revision,
    pub include_project_knowledge: bool,
    pub grill_me: bool,
    pub local_mcps: Vec<String>,
    pub models: Option<models::TaskModels>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PauseProject {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub paused: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteProject {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub confirm_name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportHostedReview {
    pub request_id: RequestId,
    pub ownership_epoch: u64,
    pub result: HostedReview,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetTokenBudget {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub limits: TokenLimits,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetSessionLimit {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub max_sessions: u8,
}

/// Partial update; omitted fields retain their value. Empty strings clear text fields.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateTicket {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub title: Option<String>,
    pub description: Option<String>,
    pub acceptance_criteria: Option<String>,
    pub priority: Option<u8>,
    /// Explicit public lifecycle request, not authority to assign an internal
    /// workflow state. Server-side transition/receipt checks remain mandatory.
    pub status: Option<TicketState>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FactoryEvent {
    pub sequence: u64,
    pub kind: String,
    pub aggregate_id: String,
    pub created_unix_ms: u64,
    pub payload: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventPage {
    pub events: Vec<FactoryEvent>,
    /// Last delivered sequence, or the supplied cursor if no events were available.
    pub next_cursor: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Unauthorized,
    ProtocolMismatch,
    InvalidRequest,
    RunnerConflict,
    RegistrationExpired,
    NotFound,
    RevisionConflict,
    RequestConflict,
    Internal,
    WorkConflict,
    WorkBusy,
    WorkOwnershipChanged,
    WorkTransitionRejected,
    SessionPurging,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    pub request_id: RequestId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_revision: Option<Revision>,
}

#[cfg(feature = "client")]
pub mod client;
pub mod file_preview;
pub mod project_sync;
pub mod worktree_cleanup;
