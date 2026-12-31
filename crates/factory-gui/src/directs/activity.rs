use super::*;
use factory_protocol::interactive::{direct_state, InteractiveState as I};

pub(crate) fn activity(
    label: impl Into<std::borrow::Cow<'static, str>>,
    color: egui::Color32,
    working: bool,
) -> design::SessionTabStatus {
    let label = label.into();
    design::SessionTabStatus {
        glyph: design::labeled_status_icon(&label, color),
        label: Some(label),
        color,
        working,
    }
}

pub(crate) fn navigation_indicator(
    s: &Snapshot,
    project: ProjectId,
    online: bool,
    counts: Option<&NavigationCounts>,
) -> Option<design::RowIndicator> {
    if !online {
        return None;
    }
    let attention = if server_supports(s, desktop_reads::CAPABILITY) {
        counts
            .filter(|n| n.project_id == project)?
            .directs_attention?
    } else {
        DirectsAttention::summarize(
            s.directs
                .iter()
                .filter(|d| {
                    d.project_id == project && !d.release_agent && d.state != DirectState::Archived
                })
                .map(|d| {
                    let status = status(s, d);
                    if status.working {
                        DirectsAttention::Working
                    } else if status.color == PURPLE {
                        DirectsAttention::NeedsInput
                    } else {
                        DirectsAttention::Idle
                    }
                }),
        )
    };
    match attention {
        DirectsAttention::NeedsInput => Some(design::RowIndicator::Status(
            egui_phosphor::regular::CHAT_CIRCLE_TEXT,
            PURPLE,
            crate::tr!("Bereit"),
        )),
        DirectsAttention::Working => Some(design::RowIndicator::Activity(
            BLUE,
            crate::tr!("Arbeitende Sessions"),
        )),
        DirectsAttention::WorkingNeedsInput => Some(design::RowIndicator::Activity(
            PURPLE,
            crate::tr!("Eingabe nötig"),
        )),
        DirectsAttention::Idle => None,
    }
}

pub(crate) fn navigation_badges(
    s: &Snapshot,
    project: ProjectId,
    online: bool,
    counts: Option<&NavigationCounts>,
) -> Vec<(usize, egui::Color32)> {
    if navigation_indicator(s, project, online, counts).is_some() {
        return Vec::new();
    }
    let count = if server_supports(s, desktop_reads::CAPABILITY) {
        counts
            .filter(|n| n.project_id == project)
            .and_then(|n| n.directs_open)
            .unwrap_or(0)
    } else {
        s.directs
            .iter()
            .filter(|d| {
                d.project_id == project && !d.release_agent && d.state != DirectState::Archived
            })
            .count()
    };
    if count > 0 {
        vec![(count, MUTED)]
    } else {
        Vec::new()
    }
}

pub(crate) fn prompt_received(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent
        && (command.state == CommandState::Succeeded
            || command.state == CommandState::Accepted
                && command.agent_progress.as_ref().is_some_and(|p| {
                    matches!(
                        p.phase,
                        AgentPhase::Running
                            | AgentPhase::WaitingInput
                            | AgentPhase::Finalizing
                            | AgentPhase::Succeeded
                    )
                }))
}

fn input_questions(s: &Snapshot, command: Option<CommandId>) -> impl Iterator<Item = &Question> {
    s.questions.iter().filter(move |q| {
        Some(q.command_id) == command
            && matches!(q.state, QuestionState::Pending | QuestionState::Rejected)
            && !q.is_factory_handoff()
    })
}

pub(crate) fn input_status(
    s: &Snapshot,
    command: Option<CommandId>,
    continuation: bool,
) -> design::SessionTabStatus {
    let (question, approval) =
        input_questions(s, command).fold((false, false), |(_, approval), q| {
            (
                true,
                approval || q.external.kind == QuestionKind::Permission,
            )
        });
    activity(
        if approval {
            crate::tr!("Freigabe erforderlich")
        } else if continuation && !question {
            crate::tr!("Bereit")
        } else {
            crate::tr!("Deine Antwort erforderlich")
        },
        PURPLE,
        false,
    )
}

pub(crate) fn runner_wait(
    s: &Snapshot,
    command: Option<CommandId>,
    direct: Option<&Direct>,
) -> design::SessionTabStatus {
    let runner = command
        .and_then(|id| s.commands.iter().find(|c| c.id == id).map(|c| c.runner_id))
        .or_else(|| {
            direct?
                .selection
                .as_ref()
                .map(|selection| selection.runner_id)
        });
    let mut status =
        crate::tab_activity::session_status(desktop_reads::TabSessionStatus::WaitingRunner, true);
    if let Some(id) = runner {
        let name = s
            .runner_names
            .get(&id)
            .filter(|name| !name.trim().is_empty())
            .or_else(|| s.runners.iter().find(|r| r.id == id).map(|r| &r.name))
            .filter(|name| !name.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| id.to_string());
        if let Some(label) = &mut status.label {
            label.to_mut().push_str(&format!(": {name}"));
        }
    }
    status
}

pub(crate) fn status(s: &Snapshot, direct: &Direct) -> design::SessionTabStatus {
    use crate::tab_activity::direct_turn_status;
    if direct.state == DirectState::Archived {
        return activity(crate::tr!("Archiviert"), MUTED, false);
    }
    let id = direct.current_command_id;
    if direct.decision_pending {
        return input_status(s, id, true);
    }
    if direct.queue_wait == Some(DirectQueueWait::Publication) {
        return activity(crate::tr!("Wartet auf Git-Übernahme"), AMBER, false);
    }
    let command = id.and_then(|id| s.commands.iter().find(|c| c.id == id));
    let projected = id
        .and_then(|id| s.session_states.get(&id))
        .and_then(|state| match direct.queue_wait {
            None if command.is_some() && !direct.preparation_failed => Some(state),
            // The queue overrides an older projection except for a blocker
            // belonging to the current turn.
            Some(DirectQueueWait::CurrentTurn) => Some(match state {
                I::NeedsInput | I::Retry(_) | I::Finalizing | I::Recovering => state,
                _ => &I::WaitingTurn,
            }),
            _ => None,
        });
    let fallback;
    let state = match projected {
        Some(state) => state,
        None => {
            let queued = s
                .prompt_deliveries
                .iter()
                .any(|p| Some(p.command_id) == id && !p.is_terminal());
            fallback = direct_state(
                direct,
                command,
                queued,
                input_questions(s, id).next().is_some(),
            );
            &fallback
        }
    };
    if direct.queue_wait.is_some() {
        return direct_turn_status(s, id, state, false);
    }

    let Some(command) = command else {
        // A prompt receipt can arrive before the first scoped command read.
        if *state == I::Preparing
            && direct.selection.as_ref().is_some_and(|selection| {
                s.runners.iter().any(|runner| {
                    runner.id == selection.runner_id
                        && runner.connection == ConnectionState::Unreachable
                })
            })
        {
            return runner_wait(s, id, Some(direct));
        }
        return direct_turn_status(s, id, state, false);
    };
    if let Some(reason) = command_failure_detail(command) {
        return activity(reason.to_owned(), RED, false);
    }
    if !direct.preparation_failed && projected.is_none() {
        if let Some(override_status) = legacy_command_status(s, direct, command) {
            return override_status;
        }
    }
    let status = direct_turn_status(s, id, state, false);
    if projected.is_some() && status.working && runner_offline_for_command(s, command) {
        return runner_wait(s, id, Some(direct));
    }
    if *state == I::Preparing
        || *state == I::Delivering
            && projected.is_none()
            && factory_protocol::interactive::prompt_wait(command.agent_progress.as_ref()).is_none()
    {
        if let Some(label) = startup_label(command) {
            return activity(label, BLUE, true);
        }
    }
    status
}

fn command_failure_detail(command: &RunnerCommand) -> Option<&str> {
    match command.result.as_ref() {
        Some(CommandOutput::WorkspaceError { workspace_error }) => Some(workspace_error.as_str()),
        Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed => {
            Some(agent.summary.as_str())
        }
        _ => None,
    }
    .filter(|reason| !reason.is_empty())
}

fn legacy_command_status(
    s: &Snapshot,
    direct: &Direct,
    command: &RunnerCommand,
) -> Option<design::SessionTabStatus> {
    use crate::tab_activity::interactive_status;
    if command.state == CommandState::Accepted {
        if let Some(progress) = command.agent_progress.as_ref().filter(|p| {
            p.phase == AgentPhase::Unknown && p.summary.starts_with("Project Engineer:")
        }) {
            return Some(activity(progress.summary.clone(), RED, false));
        }
    }
    if command.state == CommandState::Pending
        && s.projects
            .iter()
            .any(|p| p.id == direct.project_id && p.paused)
    {
        return Some(interactive_status(&I::Paused));
    }
    let label = session_status(s, command);
    if command.state != CommandState::Failed
        && label != command_status(command)
        && !crate::overview::agent_running(s, command)
    {
        if label == crate::tr!("Braucht Antwort") {
            return Some(input_status(s, Some(command.id), false));
        }
        let color = crate::views::pill_status_color(label);
        return Some(activity(
            label,
            if color == BLUE { MUTED } else { color },
            false,
        ));
    }
    if runner_offline_for_command(s, command) {
        return Some(runner_wait(s, Some(command.id), Some(direct)));
    }
    if command.kind == CommandKind::PrepareWorkspace && command.state == CommandState::Succeeded {
        return Some(interactive_status(&I::Preparing));
    }
    if command.state == CommandState::Pending {
        if let Some(("runner_wait", detail)) = startup_step(command.agent_progress.as_ref()) {
            return Some(activity(detail.to_owned(), AMBER, false));
        }
    }
    None
}
