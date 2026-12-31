//! Merger routing, snapshot retries and publication outcomes.
use super::*;

pub const MERGER_CAPABILITY: &str = "merger-v1";
pub const MERGE_PARENT_PREFIX: &str = "factory_merge_parent=";
pub const MERGER_RECOVERY_CAPABILITY: &str = "merger-recovery-v1";
pub const REVIEWED_MERGER_CAPABILITY: &str = "reviewed-merger-v4";
pub const REVIEWED_MERGER_POLICY: &str = "factory_merge_policy=reviewed-delivery-v3";
pub const DIRECT_MERGE_PREFIX: &str = "factory_direct_merge=";
pub const PERSONAL_MERGER_PREFIX: &str = "factory_personal_merge=";
pub const PROJECT_MERGER_PREFIX: &str = "factory_project_merge=";
pub fn project_merger_base(command: &RunnerCommand) -> Option<&str> {
    command
        .agent_spec
        .as_ref()
        .filter(|s| s.role == MERGER_ROLE)?
        .prompt
        .lines()
        .next()?
        .strip_prefix(PROJECT_MERGER_PREFIX)
        .filter(|oid| valid_git_oid(oid))
}
pub const INTEGRATION_BASE_PREFIX: &str = "factory_integration_base=";
pub fn reviewed_integration_base(command: &RunnerCommand) -> Option<&str> {
    if !reviewed_merger(command) {
        return None;
    }
    command
        .agent_spec
        .as_ref()?
        .prompt
        .lines()
        .nth(1)?
        .strip_prefix(INTEGRATION_BASE_PREFIX)
        .filter(|oid| valid_git_oid(oid))
}
pub fn personal_merger(command: &RunnerCommand) -> Option<(u64, &str, &str)> {
    let agent = command
        .agent_spec
        .as_ref()
        .filter(|a| a.role == MERGER_ROLE)?;
    let mut fields = agent
        .prompt
        .lines()
        .next()?
        .strip_prefix(PERSONAL_MERGER_PREFIX)?
        .split(' ');
    let sequence = fields.next()?.parse().ok()?;
    let base = fields.next().filter(|oid| valid_git_oid(oid))?;
    let source = fields.next().filter(|oid| valid_git_oid(oid))?;
    (fields.next().is_none()).then_some((sequence, base, source))
}
pub fn direct_merge_source(command: &RunnerCommand) -> Option<CommandId> {
    command
        .agent_spec
        .as_ref()
        .filter(|spec| spec.role == MERGER_ROLE)?
        .prompt
        .strip_prefix(DIRECT_MERGE_PREFIX)?
        .parse()
        .ok()
}
pub const SNAPSHOT_RETRY_NOTE: &str = "Review-Snapshot wird automatisch erneut gesichert.";
// One bounded technical attempt, with room for reporting before its claim expires.
pub const SNAPSHOT_GIT_BUDGET_SECS: u64 = 180;
pub const SNAPSHOT_RECOVERY_BUDGET_SECS: u64 = 210;
pub const SNAPSHOT_RECOVERY_CLAIM_MS: u64 = 240_000;
pub const SNAPSHOT_RETRY_INTERVAL_MS: u64 = 30_000;
pub const INTEGRATION_RETRY_NOTE: &str = "Geprüftes Ergebnis wird automatisch erneut integriert.";
pub const INTEGRATION_WAITING_NOTE: &str = "Wartet auf Integration";
pub const MERGER_HANDOFF_SUMMARY: &str =
    "Merger-Auftrag abgeschlossen – Ergebnis an Factory übergeben.";
pub const INTEGRATION_CONFIRMED_NOTE: &str = "Ergebnis im Factory-Stand bestätigt.";
/// Compatibility owner for Factory-local commands, never a registered Runner.
pub const FACTORY_EXECUTOR_ID: &str = "00000000-0000-4000-8000-000000000001";
pub const MERGER_ATTEMPTS_EXHAUSTED_NOTE: &str =
    "Der automatische Merger-Reparaturversuch ist beendet. Der Arbeitsstand bleibt erhalten; weitere Reparatur bewusst starten.";
pub fn delivery_retry_pending(ticket: &Ticket) -> bool {
    matches!(
        ticket.status,
        TicketState::SnapshotRetry
            | TicketState::IntegrationRetry
            | TicketState::IntegrationAgentMerge
            | TicketState::IntegrationQueued
            | TicketState::TargetMainPending
    )
}

pub fn reviewed_merger(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|spec| {
        spec.role == MERGER_ROLE && spec.prompt.lines().nth(2) == Some(REVIEWED_MERGER_POLICY)
    })
}

pub fn is_implementer(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent
        && command
            .agent_spec
            .as_ref()
            .is_some_and(|spec| matches!(spec.role.as_str(), "" | "implementer"))
}

pub fn implementer_needs_review_snapshot(command: &RunnerCommand) -> bool {
    is_implementer(command)
        && !command.requires_target_git()
        && command.agent_spec.as_ref().is_some_and(|spec| {
            !spec.read_only
                && (spec.defer_publication
                    || command
                        .workspace_spec
                        .as_ref()
                        .and_then(|w| w.setup.as_ref())
                        .is_some_and(|setup| {
                            setup.repository_path.is_empty()
                                && (managed_repository(&setup.repository_source)
                                    || setup.repository_source.starts_with('/')
                                    || setup.repository_source.starts_with("\\\\")
                                    || (setup
                                        .repository_source
                                        .as_bytes()
                                        .first()
                                        .is_some_and(u8::is_ascii_alphabetic)
                                        && matches!(
                                            setup.repository_source.as_bytes().get(1..3),
                                            Some(b":\\" | b":/")
                                        )))
                        }))
        })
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
    matches!(
        summary,
        WORKSPACE_IDENTITY_FAILURE | WORKSPACE_SCRATCH_WRITE_FAILURE
    )
}
pub const DISCUSSION_ARCHIVE_PENDING: &str =
    "Der Runner speichert noch die letzte Antwort. Danach kannst du weiterprompten.";
pub const LOCAL_PUBLICATION_OVERLAP: &str = "Lokale Änderungen überschneiden sich mit dem Ergebnis";
pub const LOCAL_PUBLICATION_CLEAN_PREVIEW: &str = "[yoloforge:local-layers-clean]";
pub const MERGER_GIT_RECHECK: &str = "Git rechecking merger resolution";
pub const INTEGRATION_CHECKOUT_BLOCKED_NOTE: &str =
    "Merge blockiert: Zielbranch ist mit überlappenden lokalen Änderungen ausgecheckt.";
pub const INTEGRATION_CHECKOUT_RESUME_NOTE: &str = "Merge erneut angefordert.";

pub fn retired_worktree_after_publication(command: &RunnerCommand) -> bool {
    command.state == CommandState::Succeeded
        && command
            .agent_spec
            .as_ref()
            .is_some_and(|spec| spec.role == MERGER_ROLE)
        && matches!(&command.result, Some(CommandOutput::Agent { agent }) if publication_was_confirmed(&agent.summary))
}

pub fn is_merger_recovery(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|spec| {
        spec.role == MERGER_ROLE
            && spec.prompt.lines().nth(1) == Some(MERGER_RECOVERY_PROMPT_MARKER)
    })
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
        || summary.rsplit_once("\n\n").is_some_and(|(_, tail)| {
            tail.starts_with("Ergebnis automatisch im Projektordner bereitgestellt: ")
        })
}

pub fn command_publication_blocked(command: &RunnerCommand) -> bool {
    matches!(&command.result, Some(CommandOutput::Agent { agent }) if publication_was_blocked(&agent.summary))
}

pub fn command_publication_unconfirmed(command: &RunnerCommand) -> bool {
    command.state == CommandState::Succeeded
        && command
            .workspace_spec
            .as_ref()
            .is_some_and(|spec| spec.setup.is_some())
        && !command.requires_target_git()
        && command
            .agent_spec
            .as_ref()
            .is_some_and(|spec| !spec.read_only && spec.role != "direct")
        && matches!(&command.result, Some(CommandOutput::Agent { agent }) if !publication_was_confirmed(&agent.summary))
}
