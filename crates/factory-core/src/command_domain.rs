// Command, execution and publication domain vocabulary; included in crate context.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Workstream {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<CheckpointImport>,
    pub id: StreamId,
    pub project_id: ProjectId,
    pub revision: Revision,
    pub goal: String,
    pub runner_id: RunnerId,
    /// Incremented atomically by checkpoint-based handoff; fences former owners.
    pub ownership_epoch: u64,
    /// Stream branch; created by PrepareWorkspace on the owning runner.
    pub branch: String,
    pub ticket_ids: Vec<TicketId>,
    pub status: StreamState,
    pub created_unix_ms: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandKind {
    CheckOpenCode,
    PrepareWorkspace,
    RunAgent,
    Checkpoint,
    ReviewCheckpoint,
    IntegrateReview,
    TargetGit,
}
pub const TARGET_GIT_CAPABILITY: &str = "target-git-v2";

/// A bounded plan, never a shell command or a model-selected checkout path.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TargetGitPlan {
    /// Set only by the Factory retry endpoint, never by model routing.
    #[serde(default)]
    pub resume: bool,
    pub commit: bool,
    pub commit_message: Option<String>,
    pub tag: Option<TargetTag>,
    pub push: bool,
    pub remote: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TargetTag {
    Named { name: String },
    Patch,
    Minor,
    Major,
}

impl TargetGitPlan {
    pub fn valid(&self) -> bool {
        let name = |s: &str| {
            !s.is_empty() && s.len() <= 128 && !s.starts_with('-') && !s.starts_with('.')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
        };
        (self.commit || self.tag.is_some() || self.push)
            && self.commit_message.as_ref().is_none_or(|s| {
                self.commit && !s.trim().is_empty() && s.len() <= 1024
                    && !s.chars().any(|c| c.is_control() && c != '\n')
            })
            && self.remote.as_ref().is_none_or(|s| self.push && name(s))
            && match &self.tag {
                Some(TargetTag::Named { name: tag }) => name(tag),
                _ => true,
            }
    }
}
pub const REVIEW_CAPABILITY: &str = "git-review-v1";
/// Runner-generated status prefix; preserves a blocked publication in the
/// supervisor's bounded evidence rather than burying it after the model summary.
pub const PUBLICATION_CONFLICT_PREFIX: &str = "[yoloforge:publication-conflict]";
pub const PUBLICATION_BLOCKED_PREFIX: &str = "[yoloforge:publication-blocked]";
pub const MERGER_UNCOMMITTED_RESULT: &str = "Merger changes must be committed before publication";
pub const INTENT_RECOVERY_PROMPT: &str = embedded_prompt!("implementer/recover-intent.md");
pub const INTENT_RECOVERY_CAPABILITY: &str = "intent-recovery-v1";
pub const PUBLICATION_CONFIRMED_PREFIX: &str = "[yoloforge:publication-confirmed]";
pub const PUBLICATION_PREPARED_PREFIX: &str = "[yoloforge:publication-prepared]";
pub const APPROVED_PUBLICATION_ROLE: &str = "approved-publication";
pub const REVIEWED_PUBLICATION_CAPABILITY: &str = "reviewed-publication-v1";

pub fn requires_reviewed_publication(command: &RunnerCommand) -> bool {
    direct_merge_source(command).is_some()
        || command.agent_spec.as_ref().is_some_and(|s| s.defer_publication || s.role == APPROVED_PUBLICATION_ROLE)
}
pub const NO_GIT_CHANGES_MARKER: &str = "[yoloforge:no-git-changes]";
pub const SESSION_STOPPED_PREFIX: &str = "[yoloforge:session-stopped]";
pub const PROVIDER_INTERRUPTED_SUMMARY: &str = "[yoloforge:session-stopped]\nProvider temporarily unavailable; continue the existing session and retain its worktree.";
/// Runner receipt after a successful lookup confirmed that an admitted worker's
/// native context is gone. This is not permission to replay its prompt.
pub const WORKER_SESSION_LOST: &str = "[yoloforge:worker-session-lost]\nOpenCode-Session fehlt nach einem Zustellversuch; Arbeitsstand und vorhandener Verlauf bleiben erhalten. Factory übernimmt die kontrollierte Fortsetzung, ohne den Prompt erneut zuzustellen.";

pub fn worker_session_lost(result: &Option<CommandOutput>) -> bool {
    matches!(result, Some(CommandOutput::Agent { agent })
        if agent.phase == AgentPhase::Failed && agent.summary == WORKER_SESSION_LOST)
}

pub fn worker_session_recovery_scope(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent && is_implementer(command)
        && !command.requires_target_git() && command.workspace_spec.is_some()
        && command.agent_spec.as_ref().is_some_and(|spec|
            !spec.read_only && !spec.manual_turn && !spec.discussion)
}

pub fn is_intent_recovery(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_some() && spec.prompt == INTENT_RECOVERY_PROMPT)
}

pub fn session_stopped_without_result(result: &Option<CommandOutput>) -> bool {
    matches!(result, Some(CommandOutput::Agent { agent })
        if agent.summary.starts_with(SESSION_STOPPED_PREFIX) && agent.phase == AgentPhase::Failed
            || interrupted_review_snapshot(&agent.summary))
}

/// Compatibility for older Runners which mislabeled an interrupted snapshot as
/// success. Snapshot availability says nothing about implementation completion.
pub fn interrupted_review_snapshot(summary: &str) -> bool {
    let mut lines = summary.lines();
    lines.next() == Some(PUBLICATION_PREPARED_PREFIX)
        && lines.find(|line| *line != NO_GIT_CHANGES_MARKER) == Some(SESSION_STOPPED_PREFIX)
}

pub fn implementation_complete(command: &RunnerCommand) -> bool {
    command.state == CommandState::Succeeded
        && matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent_execution_succeeded(agent))
}

/// Handoff requires both a completed turn and the Runner's saved snapshot.
/// A stopped turn can have a snapshot but must be resumed, not reviewed.
pub fn review_handoff_ready(command: &RunnerCommand) -> bool {
    implementation_complete(command)
        && matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.summary.lines().next() == Some(PUBLICATION_PREPARED_PREFIX))
}

pub fn agent_execution_succeeded(agent: &AgentProgress) -> bool {
    agent.phase == AgentPhase::Succeeded
        && !agent.summary.starts_with(SESSION_STOPPED_PREFIX)
        && !interrupted_review_snapshot(&agent.summary)
}

pub fn resumable_interrupted_implementation(command: &RunnerCommand) -> bool {
    command.state == CommandState::Failed && is_implementer(command)
        && !command.requires_target_git()
        && command.agent_spec.as_ref().is_some_and(|spec| !spec.read_only)
        && session_stopped_without_result(&command.result)
}

#[cfg(test)]
#[path = "../tests/unit/implementation_completion_tests.rs"]
mod implementation_completion_tests;

/// Repair only the obsolete snapshot-as-success representation, preserving the
/// full original report and every native history entry.
pub fn normalize_implementation_result(result: &mut CommandOutput) {
    if let CommandOutput::Agent { agent } = result {
        if matches!(agent.phase, AgentPhase::Succeeded | AgentPhase::Failed | AgentPhase::Interrupted)
            && (interrupted_review_snapshot(&agent.summary)
                || agent.phase == AgentPhase::Succeeded && agent.summary.starts_with(SESSION_STOPPED_PREFIX)) {
            agent.phase = AgentPhase::Failed;
        }
    }
}

/// Execution settlement is independent of archive markers and publication.
/// A terminal observation ends native tool activity even while its snapshot or
/// result delivery is still being finalized.
pub fn agent_execution_finished(command: &RunnerCommand) -> bool {
    matches!(command.state, CommandState::Succeeded | CommandState::Failed)
        || command.agent_progress.as_ref().is_some_and(|agent|
            matches!(agent.phase, AgentPhase::Succeeded | AgentPhase::Failed | AgentPhase::Interrupted))
}
pub const MERGER_ROLE: &str = "merger";
/// A Factory-owned role is not a user prompt target. Wire role names are stable.
pub fn factory_agent_name(role: &str) -> Option<&'static str> {
    match role {
        MERGER_ROLE | "approved-publication" => Some("Integrator"),
        "orchestrator" | "orchestrator-question" | "orchestrator-memory" => Some("Orchestrator"),
        "memorizer" => Some("Memorizer"),
        "supervisor" => Some("Supervisor"),
        "reviewer" => Some("Reviewer"),
        _ => None,
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/factory_roles_are_not_user_prompt_targets.rs"));
pub const MERGER_CAPABILITY: &str = "merger-v1";
pub const MERGE_PARENT_PREFIX: &str = "factory_merge_parent=";
pub const MERGER_RECOVERY_CAPABILITY: &str = "merger-recovery-v1";
pub const REVIEWED_MERGER_CAPABILITY: &str = "reviewed-merger-v4";
pub const REVIEWED_MERGER_POLICY: &str = "factory_merge_policy=reviewed-delivery-v3";
pub const DIRECT_MERGE_PREFIX: &str = "factory_direct_merge=";
pub const PERSONAL_MERGER_PREFIX: &str = "factory_personal_merge=";
pub const PROJECT_MERGER_PREFIX: &str = "factory_project_merge=";
pub fn project_merger_base(command: &RunnerCommand) -> Option<&str> {
    command.agent_spec.as_ref().filter(|s|s.role==MERGER_ROLE)?.prompt.lines().next()?
        .strip_prefix(PROJECT_MERGER_PREFIX).filter(|oid|valid_git_oid(oid))
}
pub const INTEGRATION_BASE_PREFIX: &str = "factory_integration_base=";
pub fn reviewed_integration_base(command: &RunnerCommand) -> Option<&str> {
    if !reviewed_merger(command) { return None; }
    command.agent_spec.as_ref()?.prompt.lines().nth(1)?.strip_prefix(INTEGRATION_BASE_PREFIX)
        .filter(|oid| valid_git_oid(oid))
}
pub fn personal_merger(command: &RunnerCommand) -> Option<(u64, &str, &str)> {
    let agent = command.agent_spec.as_ref().filter(|a| a.role == MERGER_ROLE)?;
    let mut fields = agent.prompt.lines().next()?.strip_prefix(PERSONAL_MERGER_PREFIX)?.split(' ');
    let sequence = fields.next()?.parse().ok()?;
    let base = fields.next().filter(|oid| valid_git_oid(oid))?;
    let source = fields.next().filter(|oid| valid_git_oid(oid))?;
    (fields.next().is_none()).then_some((sequence, base, source))
}
pub fn direct_merge_source(command: &RunnerCommand) -> Option<CommandId> {
    command.agent_spec.as_ref().filter(|spec| spec.role == MERGER_ROLE)?
        .prompt.strip_prefix(DIRECT_MERGE_PREFIX)?.parse().ok()
}
pub const SNAPSHOT_RETRY_NOTE: &str = "Review-Snapshot wird automatisch erneut gesichert.";
// One bounded technical attempt, with room for reporting before its claim expires.
pub const SNAPSHOT_GIT_BUDGET_SECS: u64 = 180;
pub const SNAPSHOT_RECOVERY_BUDGET_SECS: u64 = 210;
pub const SNAPSHOT_RECOVERY_CLAIM_MS: u64 = 240_000;
pub const SNAPSHOT_RETRY_INTERVAL_MS: u64 = 30_000;
pub const INTEGRATION_RETRY_NOTE: &str = "Geprüftes Ergebnis wird automatisch erneut integriert.";
pub const INTEGRATION_WAITING_NOTE: &str = "Wartet auf Integration";
pub const MERGER_HANDOFF_SUMMARY: &str = "Merger-Auftrag abgeschlossen – Ergebnis an Factory übergeben.";
pub const INTEGRATION_CONFIRMED_NOTE: &str = "Ergebnis im Factory-Stand bestätigt.";
/// Compatibility owner for Factory-local commands, never a registered Runner.
pub const FACTORY_EXECUTOR_ID: &str = "00000000-0000-4000-8000-000000000001";
pub const MERGER_ATTEMPTS_EXHAUSTED_NOTE: &str =
    "Der automatische Merger-Reparaturversuch ist beendet. Der Arbeitsstand bleibt erhalten; weitere Reparatur bewusst starten.";
pub fn delivery_retry_pending(ticket: &Ticket) -> bool {
    matches!(ticket.status, TicketState::SnapshotRetry | TicketState::IntegrationRetry | TicketState::IntegrationAgentMerge
        | TicketState::IntegrationQueued | TicketState::TargetMainPending)
}

pub fn reviewed_merger(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|spec| spec.role == MERGER_ROLE
        && spec.prompt.lines().nth(2) == Some(REVIEWED_MERGER_POLICY))
}

pub fn is_implementer(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent
        && command.agent_spec.as_ref().is_some_and(|spec| matches!(spec.role.as_str(), "" | "implementer"))
}

pub fn implementer_needs_review_snapshot(command: &RunnerCommand) -> bool {
    is_implementer(command) && !command.requires_target_git()
        && command.agent_spec.as_ref().is_some_and(|spec| !spec.read_only && (spec.defer_publication
            || command.workspace_spec.as_ref().and_then(|w| w.setup.as_ref()).is_some_and(|setup|
                setup.repository_path.is_empty() && (managed_repository(&setup.repository_source)
                    || setup.repository_source.starts_with('/') || setup.repository_source.starts_with("\\\\")
                    || (setup.repository_source.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                        && matches!(setup.repository_source.as_bytes().get(1..3), Some(b":\\" | b":/")))))))
}
/// A successful implementation with a failed snapshot belongs to technical
/// recovery, never to orchestration or another native implementation turn.
pub fn review_snapshot_retry_pending(command: &RunnerCommand) -> bool {
    command.state == CommandState::Succeeded
        && implementer_needs_review_snapshot(command)
        && matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.phase == AgentPhase::Succeeded && publication_was_blocked(&agent.summary))
}
pub const MERGER_RECOVERY_PROMPT_MARKER: &str = "factory_merge_recovery=workspace-preflight";
pub const WORKSPACE_IDENTITY_FAILURE: &str = "Prepared workspace identity could not be verified";
pub const EXECUTION_JOURNAL_MISSING: &str = "Execution journal missing;";
pub const WORKSPACE_SCRATCH_WRITE_FAILURE: &str =
    "Prepared workspace identity could not be verified\nrunner-scratch-write-failed";
pub fn workspace_identity_failure(summary: &str) -> bool {
    matches!(summary, WORKSPACE_IDENTITY_FAILURE | WORKSPACE_SCRATCH_WRITE_FAILURE)
}
pub const DISCUSSION_ARCHIVE_PENDING: &str = "Der Runner speichert noch die letzte Antwort. Danach kannst du weiterprompten.";
pub const LOCAL_PUBLICATION_OVERLAP: &str = "Lokale Änderungen überschneiden sich mit dem Ergebnis";
pub const LOCAL_PUBLICATION_CLEAN_PREVIEW: &str = "[yoloforge:local-layers-clean]";
pub const MERGER_GIT_RECHECK: &str = "Git rechecking merger resolution";
pub const INTEGRATION_CHECKOUT_BLOCKED_NOTE: &str = "Merge blockiert: Zielbranch ist mit überlappenden lokalen Änderungen ausgecheckt.";
pub const INTEGRATION_CHECKOUT_RESUME_NOTE: &str = "Merge erneut angefordert.";

pub fn retired_worktree_after_publication(command: &RunnerCommand) -> bool {
    command.state == CommandState::Succeeded
        && command.agent_spec.as_ref().is_some_and(|spec| spec.role == MERGER_ROLE)
        && matches!(&command.result, Some(CommandOutput::Agent { agent }) if publication_was_confirmed(&agent.summary))
}

pub fn is_merger_recovery(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|spec| spec.role == MERGER_ROLE
        && spec.prompt.lines().nth(1) == Some(MERGER_RECOVERY_PROMPT_MARKER))
}

/// Legacy runners appended the publication error to an otherwise successful
/// agent result. It still means the Intent did not land on its target branch.
pub fn publication_was_blocked(summary: &str) -> bool {
    summary.starts_with(PUBLICATION_CONFLICT_PREFIX)
        || summary.starts_with(PUBLICATION_BLOCKED_PREFIX)
        || summary.lines().any(|line| line.starts_with(
            "Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:",
        ))
}

pub fn publication_was_confirmed(summary: &str) -> bool {
    summary.starts_with(PUBLICATION_CONFIRMED_PREFIX)
        || summary.rsplit_once("\n\n").is_some_and(|(_, tail)|
            tail.starts_with("Ergebnis automatisch im Projektordner bereitgestellt: "))
}

pub fn command_publication_blocked(command: &RunnerCommand) -> bool {
    matches!(&command.result, Some(CommandOutput::Agent { agent }) if publication_was_blocked(&agent.summary))
}

pub fn command_publication_unconfirmed(command: &RunnerCommand) -> bool {
    command.state == CommandState::Succeeded
        && command.workspace_spec.as_ref().is_some_and(|spec| spec.setup.is_some())
        && !command.requires_target_git()
        && command.agent_spec.as_ref().is_some_and(|spec| !spec.read_only && spec.role != "direct")
        && matches!(&command.result, Some(CommandOutput::Agent { agent }) if !publication_was_confirmed(&agent.summary))
}

/// Structured reply from the text Reviewer, before any scheduler policy is applied.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReviewerDecision {
    RequestSnapshot {},
    ApproveStop {
        no_change_reason: String,
    },
    Approve {
        #[serde(default)]
        no_change_reason: Option<String>,
    },
    ApproveDecision {
        no_change_reason: String,
    },
    Rework {
        followup: String,
        #[serde(default)]
        problem: Option<String>,
        #[serde(default)]
        evidence: Option<String>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReviewJob {
    Review {
        checkpoint: CheckpointImport,
        target_branch: String,
        target_commit: String,
        test_command: String,
    },
    Integrate {
        review_command: CommandId,
        target_branch: String,
        target_commit: String,
        candidate_commit: String,
    },
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReviewResult {
    pub checkpoint: CommandId,
    pub target_commit: String,
    pub candidate_commit: String,
    pub tree: String,
    pub image: String,
    pub test_exit_code: i32,
    pub removal: RemovalProof,
    pub log_path: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct IntegrationResult {
    pub review_command: CommandId,
    pub target_branch: String,
    pub previous_commit: String,
    pub commit: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostedReview {
    pub review_command: CommandId,
    pub candidate_commit: String,
    pub target_branch: String,
    pub publication_branch: String,
    pub repository: String,
    pub url: String,
}
pub const CHECKPOINT_CAPABILITY: &str = "git-checkpoint-v1";
pub const AUTOMATIC_CHECKPOINT_CAPABILITY: &str = "automatic-checkpoint-v1";
pub const CHECKPOINT_REPOSITORY: &str = "factory:checkpoint";
pub const CHECKPOINT_RETURN: &str = "factory:checkpoint-return";
pub const AGENT_START_GRANT: &str = "Start authorized before writing to OpenCode";
pub const NATIVE_RUNNER_BOOT_HEADER: &str = "x-factory-native-boot";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NativeRunnerBoot {
    pub machine: String,
    pub boot: String,
}

impl NativeRunnerBoot {
    pub fn from_header(value: &str) -> Option<Self> {
        let (machine, boot) = value.split_once(':')?;
        let digest = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
        (digest(machine) && digest(boot)).then(|| Self { machine: machine.into(), boot: boot.into() })
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointContext {
    pub project_id: ProjectId,
    pub stream_id: StreamId,
    pub goal: String,
    pub ticket_ids: Vec<TicketId>,
    pub branch: String,
    pub predecessor_checkpoint: Option<CheckpointImport>,
    pub profile: ExecutionProfile,
    pub knowledge: String,
    pub archives_may_be_incomplete: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointSpec {
    pub command_id: CommandId,
    pub source_commands: Vec<CommandId>,
    pub stopped_runtimes: Vec<RemovalProof>,
    pub context: String,
    #[serde(default)]
    pub committed_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_result: Option<ProjectCheckpointOrigin>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectCheckpointOrigin {
    pub runner_id: RunnerId,
    pub repository: String,
    pub repository_path: String,
    pub base_branch: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitCheckpoint {
    pub commit: String,
    pub parent: String,
    pub tree: String,
    pub bundle_path: String,
    pub bundle_sha256: String,
    pub bundle_bytes: u64,
    /// Historical export location. Empty for checkpoints whose context is kept
    /// solely in the relational journal; never an alternate recovery authority.
    pub manifest_path: String,
}
pub const CHECKPOINT_BUNDLE_LIMIT: usize = 64 * 1024 * 1024;
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointImport {
    pub command_id: CommandId,
    pub commit: String,
    pub bundle_sha256: String,
    pub bundle_bytes: u64,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BundleReceipt {
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionProfile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_planning: Option<ContextPlanning>,
    pub toolchain: String,
    pub start_command: String,
    pub test_command: String,
    pub provider_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_variant: Option<String>,
}

/// Explicit tokenizer binding for this exact project model, not model selection.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextPlanning {
    pub tokenizer: ContextTokenizer,
    pub knowledge_tokens: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextTokenizer {
    Cl100kBase,
    O200kBase,
    P50kBase,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ContextTokenCount {
    pub tokenizer: ContextTokenizer,
    pub tokens: usize,
    pub budget_tokens: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AgentSpec {
    /// Pinned by a Factory that supports durable agent-requested review handoff.
    #[serde(default, skip_serializing_if = "is_false")]
    pub factory_handoff: bool,
    /// Original user input when Factory adds instructions to `prompt`.
    /// An empty string means that no user text was supplied for this turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub discussion: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub manual_turn: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub defer_publication: bool,
    /// An explicit allowlist for native repository skills. None is a legacy run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_skills: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub factory_skills: Vec<FactorySkillRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_mcps: Vec<LocalMcp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remote_mcps: Vec<RemoteMcpRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PromptFile>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    /// Intent evaluated by a standalone text Reviewer session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_of: Option<TicketId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_source: Option<CommandId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<PromptImage>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<SessionContinuation>,
    pub prompt: String,
    pub profile: ExecutionProfile,
}

/// Classify the origin of a prompt, not the role of the agent executing it.
/// `None` means no explicit origin was stored. For an Implementer that's
/// also the legacy shape of an unmodified user prompt, so only an explicit
/// absence of user input (`Some(false)`) identifies a Factory prompt.
pub fn is_factory_generated_prompt(role: &str, manual_turn: bool, user_input: Option<bool>) -> bool {
    if manual_turn || user_input == Some(true) {
        return false;
    }
    match role {
        "" | "implementer" | MERGER_ROLE => user_input == Some(false),
        "orchestrator" | "orchestrator-question" | "orchestrator-memory"
        | "reviewer" | "supervisor" | "memorizer" => true,
        _ => false,
    }
}

pub const FACTORY_HANDOFF_ACTION: &str = "factory_handoff";

pub fn agent_can_handoff(command: &RunnerCommand) -> bool {
    implementer_needs_review_snapshot(command)
        && command.agent_spec.as_ref().is_some_and(|s| s.factory_handoff && !s.discussion)
}

pub const DISCUSSION_INSTRUCTIONS: &str = embedded_prompt!("discussion/opening.md");
pub const DISCUSSION_REPOSITORY_INSTRUCTIONS: &str =
    embedded_prompt!("discussion/repository-inspection.md");

pub const FACTORY_SKILL_PREFIX: &str = "yf-catalog-";

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactorySkillRef {
    pub id: String,
    pub version: u32,
}

impl FactorySkillRef {
    pub fn runtime_id(&self) -> String {
        format!("{FACTORY_SKILL_PREFIX}{}-v{}", self.id, self.version)
    }

    pub fn is_valid(&self) -> bool {
        self.id.len() <= 40 && valid_repo_skill_id(&self.id) && self.version > 0
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalMcp {
    pub id: String,
    pub name: String,
    pub command: Vec<String>,
    pub runners: Vec<RunnerId>,
    /// Automatic membership also covers runners registered in the future.
    /// Defaults to false for immutable execution profiles created by older versions.
    #[serde(default)]
    pub all_runners: bool,
    #[serde(default)]
    pub excluded_runners: Vec<RunnerId>,
}

impl LocalMcp {
    pub fn enabled_on(&self, runner: RunnerId) -> bool {
        if self.all_runners { !self.excluded_runners.contains(&runner) }
        else { self.runners.contains(&runner) }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RemoteMcpRef {
    pub id: String,
    pub name: String,
    pub revision: Revision,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct McpProfile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local: Vec<LocalMcp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remote: Vec<RemoteMcpRef>,
}

impl McpProfile {
    pub fn is_empty(&self) -> bool {
        self.local.is_empty() && self.remote.is_empty()
    }

    pub fn matches(&self, agent: &AgentSpec) -> bool {
        self.local == agent.local_mcps && self.remote == agent.remote_mcps
    }

    pub fn from_agent(agent: &AgentSpec) -> Self {
        Self { local: agent.local_mcps.clone(), remote: agent.remote_mcps.clone() }
    }
}

pub fn valid_repo_skill_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.split('-').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}
fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SessionContinuation {
    pub root_command_id: CommandId,
    pub previous_command_id: CommandId,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SessionClosure {
    pub request_id: RequestId,
    pub root_command_id: CommandId,
    pub last_command_id: CommandId,
    pub session_id: String,
    pub reason: String,
    pub closed_unix_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SupervisorPolicy {
    pub project_id: ProjectId,
    pub stream_id: StreamId,
    pub revision: Revision,
    pub enabled: bool,
    pub remaining_evaluations: u32,
    pub interval_seconds: u32,
    pub next_unix_ms: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupervisorAction {
    Wait,
    Compact,
    Close,
    Terminate,
    Continue,
    Reallocate,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupervisorDecision {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub followup: String,
    pub action: SupervisorAction,
    pub reason: String,
    pub memory: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SupervisorEvaluation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub followup_command_id: Option<CommandId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<RuntimeRef>,
    pub command_id: CommandId,
    pub project_id: ProjectId,
    pub target_command_id: CommandId,
    pub target_stream_revision: Revision,
    pub policy_revision: Revision,
    pub created_unix_ms: u64,
    pub resolved: bool,
    pub outcome: String,
    pub decision: Option<SupervisorDecision>,
    pub action_request_id: Option<RequestId>,
    pub knowledge_id: Option<KnowledgeId>,
}
impl RunnerCommand {
    pub fn requires_target_git(&self) -> bool {
        self.kind == CommandKind::TargetGit
            || self.workspace_spec.as_ref().is_some_and(|s| s.target_git.is_some())
    }
    pub fn requires_checkpoint(&self) -> bool {
        self.kind == CommandKind::Checkpoint
            || self
                .workspace_spec
                .as_ref()
                .is_some_and(|s| s.checkpoint.is_some())
    }
    pub fn requires_session_lifecycle(&self) -> bool {
        self.agent_spec
            .as_ref()
            .is_some_and(|s| s.read_only || s.continuation.is_some())
    }
    pub fn session_root(&self) -> CommandId {
        self.agent_spec
            .as_ref()
            .and_then(|s| s.continuation.as_ref())
            .map_or(self.id, |c| c.root_command_id)
    }
    pub fn session_id(&self) -> String {
        agent_session_id(self.session_root())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentPhase {
    Starting,
    Running,
    WaitingInput,
    Finalizing,
    Unknown,
    Succeeded,
    Failed,
    Interrupted,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AgentProgress {
    pub session_id: String,
    pub message_id: String,
    pub phase: AgentPhase,
    pub summary: String,
}

pub const PUBLICATION_ARCHIVE_TYPE: &str = "factory_publication";
pub const MCP_EXECUTABLE_BLOCKER: &str = "MCP executable missing before prompt: ";
pub const MCP_REMOTE_ACCESS_BLOCKER: &str = "Factory denied MCP access before prompt: ";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublicationOutcome {
    Local,
    Managed,
    Blocked,
    NotPublished,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublicationNotice {
    pub unix_ms: u64,
    pub outcome: PublicationOutcome,
}

pub fn agent_session_id(id: CommandId) -> String {
    format!("ses_factory_{}", id.0.simple())
}
pub fn agent_message_id(id: CommandId) -> String {
    format!("msg_factory_{}", id.0.simple())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_git: Option<TargetGitPlan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<ProjectSetup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<CheckpointImport>,
    pub project_id: ProjectId,
    pub branch: String,
    pub base_branch: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub path: String,
    pub branch: String,
    pub base_commit: String,
}

/// Untagged for compatibility with previously persisted OpenCode status results.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CommandOutput {
    TargetGit { git_summary: String, git_succeeded: bool },
    Review { review: ReviewResult },
    Integration { integration: IntegrationResult },
    ReviewError { review_error: String },
    Checkpoint { checkpoint: GitCheckpoint },
    CheckpointError { checkpoint_error: String },
    OpenCode(OpenCodeStatus),
    Workspace { workspace: Workspace },
    WorkspaceError { workspace_error: String },
    Agent { agent: AgentProgress },
}
impl From<OpenCodeStatus> for CommandOutput {
    fn from(value: OpenCodeStatus) -> Self {
        Self::OpenCode(value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandState {
    Pending,
    Accepted,
    Succeeded,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RunnerCommand {
    pub id: CommandId,
    /// Intent reference captured when this command was queued, independent of the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_key: Option<String>,
    pub stream_id: StreamId,
    pub runner_id: RunnerId,
    pub ownership_epoch: u64,
    pub kind: CommandKind,
    pub state: CommandState,
    pub result: Option<CommandOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_spec: Option<WorkspaceSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_spec: Option<AgentSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_progress: Option<AgentProgress>,
    pub created_unix_ms: u64,
}

