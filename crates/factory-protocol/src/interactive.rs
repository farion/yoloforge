//! A projection of existing command, question and queue records, never stored
//! as a second independently mutable session state.
use crate::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum InteractiveState {
    Preparing,
    Delivering,
    WaitingTurn,
    Working,
    NeedsInput,
    Finalizing,
    Recovering,
    Paused,
    Retry(String),
    Failed,
    Idle,
}

/// Prompt receipt observations are waits, not active session preparation.
pub fn prompt_wait(progress: Option<&AgentProgress>) -> Option<InteractiveState> {
    let progress = progress.filter(|p| p.phase == AgentPhase::Starting)?;
    match progress.summary.as_str() {
        directs::PROMPT_QUEUED_WAIT => Some(InteractiveState::WaitingTurn),
        directs::PROMPT_DELIVERY_WAIT | directs::PROMPT_HISTORY_WAIT => {
            Some(InteractiveState::Delivering)
        }
        _ if directs::startup_step(Some(progress)).is_some_and(|(step, _)| step == "send") => {
            Some(InteractiveState::Delivering)
        }
        _ => None,
    }
}

/// Conversational results release the native session after a durable local
/// capture. Delivery of that capture is background work, not prompt admission.
/// A handoff also has a separately secured review snapshot. Its history can
/// follow in the background without delaying the reviewer.
pub fn background_archive(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent
        && !command.requires_target_git()
        && command.agent_spec.as_ref().is_some_and(|spec| {
            spec.role == directs::ROLE
                || agent_can_handoff(command)
                || is_implementer(command) && (spec.manual_turn || spec.discussion)
        })
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/interactive/support/conversational_archive_delivery_is_not_a_native_turn_gate.rs"
));

/// Shared server decision for Engineer, Chat and interactive Implementer turns.
/// A terminal native projection cannot make an accepted command idle: its
/// result still has to pass the executor's role-specific finalization.
pub fn state(command: &RunnerCommand, queued: bool, questions: bool) -> InteractiveState {
    use InteractiveState::*;
    if matches!(
        command.state,
        CommandState::Succeeded | CommandState::Failed
    ) {
        return if queued {
            Delivering
        } else if command.state == CommandState::Failed {
            Failed
        } else {
            Idle
        };
    }
    if questions {
        return NeedsInput;
    }
    if command.state == CommandState::Pending {
        return Preparing;
    }
    if let Some(wait) = prompt_wait(command.agent_progress.as_ref()) {
        return wait;
    }
    if let Some((step, _)) = directs::startup_step(command.agent_progress.as_ref()) {
        return if step == "send" {
            Delivering
        } else {
            Preparing
        };
    }
    match command.agent_progress.as_ref().map(|p| p.phase) {
        Some(AgentPhase::WaitingInput) => NeedsInput,
        Some(AgentPhase::Unknown) => command
            .agent_progress
            .as_ref()
            .filter(|p| !p.summary.is_empty())
            .map_or(Recovering, |p| Retry(p.summary.clone())),
        Some(
            AgentPhase::Finalizing
            | AgentPhase::Succeeded
            | AgentPhase::Failed
            | AgentPhase::Interrupted,
        ) => Finalizing,
        _ if queued => WaitingTurn,
        Some(AgentPhase::Running) => Working,
        _ => Delivering,
    }
}

pub fn project(snapshot: &Snapshot) -> std::collections::BTreeMap<CommandId, InteractiveState> {
    snapshot
        .commands
        .iter()
        .filter(|command| {
            snapshot
                .directs
                .iter()
                .any(|d| d.current_command_id == Some(command.id))
                || snapshot.manual_sessions.contains(&command.id)
                || command.agent_spec.as_ref().is_some_and(|spec| {
                    directs::is_manual_role(&spec.role)
                        || spec.manual_turn
                        || matches!(spec.role.as_str(), "" | "implementer")
                            && !spec.read_only
                            && !spec.discussion
                })
        })
        .map(|command| {
            let questions = snapshot.questions.iter().any(|q| {
                q.command_id == command.id
                    && matches!(q.state, QuestionState::Pending | QuestionState::Rejected)
                    && !q.is_factory_handoff()
            });
            let queued = snapshot.prompt_deliveries.iter().any(|p| {
                p.command_id == command.id
                    && !matches!(p.actual.as_str(), "delivered" | "cancelled")
            });
            let current = if let Some(direct) = snapshot
                .directs
                .iter()
                .find(|d| d.current_command_id == Some(command.id))
            {
                direct_state(direct, Some(command), queued, questions)
            } else {
                state(command, queued, questions)
            };
            (command.id, current)
        })
        .collect()
}

/// One stored-facts projection for background tab polling and session views.
pub fn direct_state(
    direct: &directs::Direct,
    command: Option<&RunnerCommand>,
    queued: bool,
    questions: bool,
) -> InteractiveState {
    if direct.decision_pending {
        return InteractiveState::NeedsInput;
    }
    if direct.preparation_failed {
        return InteractiveState::Failed;
    }
    let mut current = command.map_or_else(
        || {
            if direct.current_command_id.is_some() {
                InteractiveState::Preparing
            } else {
                InteractiveState::Idle
            }
        },
        |command| state(command, queued, questions),
    );
    if let Some(wait) = direct.queue_wait.as_ref() {
        use directs::DirectQueueWait as Q;
        current = match wait {
            Q::Publication => InteractiveState::Finalizing,
            Q::Paused => InteractiveState::Paused,
            Q::Admission => InteractiveState::Delivering,
            Q::CurrentTurn
                if matches!(
                    current,
                    InteractiveState::NeedsInput
                        | InteractiveState::Retry(_)
                        | InteractiveState::Finalizing
                        | InteractiveState::Recovering
                ) =>
            {
                current
            }
            Q::CurrentTurn => InteractiveState::WaitingTurn,
            Q::Retry(detail) => InteractiveState::Retry(detail.clone()),
        };
    }
    current
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/interactive/support/prompt_receipts_transition_from_delivery_to_queue_to_work_for_all_roles.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/interactive/support/all_interactive_roles_keep_accepted_work_visible_until_factory_completion.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/interactive/support/relational_queue_and_operating_projections_never_disagree_about_idle.rs"));
