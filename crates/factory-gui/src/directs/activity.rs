use super::*;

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
                    let status = status(s, d, true, false, false);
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

pub(crate) fn input_status(
    s: &Snapshot,
    command: Option<CommandId>,
    continuation: bool,
) -> design::SessionTabStatus {
    let (question, approval) = s
        .questions
        .iter()
        .filter(|q| {
            Some(q.command_id) == command
                && matches!(q.state, QuestionState::Pending | QuestionState::Rejected)
                && !q.is_factory_handoff()
        })
        .fold((false, false), |(_, approval), q| {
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

pub(crate) fn status(
    s: &Snapshot,
    direct: &Direct,
    online: bool,
    sending: bool,
    ended: bool,
) -> design::SessionTabStatus {
    let active = |label: &'static str| activity(label, BLUE, true);
    let input = || input_status(s, direct.current_command_id, false);
    let failed = || activity(crate::tr!("Fehlgeschlagen"), RED, false);
    let wait = || runner_wait(s, direct.current_command_id, Some(direct));
    if !online {
        return activity(crate::tr!("Keine Verbindung zur Factory."), AMBER, false);
    }
    if direct.state == DirectState::Archived {
        return activity(crate::tr!("Archiviert"), MUTED, false);
    }
    if sending {
        return active(crate::tr!("Wird gesendet …"));
    }
    if direct.decision_pending {
        return input_status(s, direct.current_command_id, true);
    }
    if let Some(wait) = &direct.queue_wait {
        return match wait {
            DirectQueueWait::Publication => {
                activity(crate::tr!("Wartet auf Git-Übernahme"), AMBER, false)
            }
            DirectQueueWait::Paused => activity(crate::tr!("Projekt pausiert"), AMBER, false),
            DirectQueueWait::Admission => active(crate::tr!("Antwort wird vorbereitet …")),
            DirectQueueWait::CurrentTurn => {
                if let Some(state) = direct
                    .current_command_id
                    .and_then(|id| s.session_states.get(&id))
                {
                    use factory_protocol::interactive::InteractiveState as I;
                    if matches!(
                        state,
                        I::NeedsInput | I::Retry(_) | I::Finalizing | I::Recovering
                    ) {
                        if matches!(state, I::NeedsInput) {
                            return input();
                        }
                        return crate::tab_activity::interactive_status(state);
                    }
                }
                active(crate::tr!("Antwort wird vorbereitet …"))
            }
            DirectQueueWait::Retry(detail) => activity(
                crate::tr!(
                    "Automatischer Wiederholungsversuch: {reason}",
                    reason = detail
                ),
                RED,
                false,
            ),
        };
    }
    let idle = || activity(crate::tr!("Fertig"), GREEN, false);
    let Some(id) = direct.current_command_id else {
        return activity(crate::tr!("Neuer Chat"), MUTED, false);
    };
    let Some(command) = s.commands.iter().find(|c| c.id == id) else {
        if direct.preparation_failed {
            return failed();
        }
        // The prompt receipt can arrive before the first scoped command read.
        if direct.selection.as_ref().is_some_and(|selection| {
            s.runners.iter().any(|runner| {
                runner.id == selection.runner_id
                    && runner.connection == ConnectionState::Unreachable
            })
        }) {
            return wait();
        }
        return active(crate::tr!("Antwort wird vorbereitet …"));
    };
    if let Some(reason) = match command.result.as_ref() {
        Some(CommandOutput::WorkspaceError { workspace_error }) => Some(workspace_error.as_str()),
        Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed => {
            Some(agent.summary.as_str())
        }
        _ => None,
    }
    .filter(|reason| !reason.is_empty())
    {
        return activity(reason.to_owned(), RED, false);
    }
    if direct.preparation_failed {
        return failed();
    }
    if let Some(state) = s.session_states.get(&command.id) {
        if matches!(
            state,
            factory_protocol::interactive::InteractiveState::NeedsInput
        ) {
            return input();
        }
        if crate::tab_activity::interactive_status(state).working
            && runner_offline_for_command(s, command)
        {
            return wait();
        }
        if matches!(
            state,
            factory_protocol::interactive::InteractiveState::Preparing
        ) {
            if let Some(label) = startup_label(command) {
                return activity(label, BLUE, true);
            }
        }
        return crate::tab_activity::interactive_status(state);
    }
    if command.state == CommandState::Accepted {
        if let Some(progress) = command.agent_progress.as_ref().filter(|p| {
            p.phase == AgentPhase::Unknown && p.summary.starts_with("Project Engineer:")
        }) {
            return activity(progress.summary.clone(), RED, false);
        }
    }
    if command.state == CommandState::Pending
        && s.projects
            .iter()
            .any(|p| p.id == direct.project_id && p.paused)
    {
        return activity(crate::tr!("Projekt pausiert"), AMBER, false);
    }
    let label = session_status(s, command);
    if command.state == CommandState::Failed {
        return failed();
    }
    if ended {
        return if label == crate::tr!("Braucht Antwort")
            || command
                .agent_progress
                .as_ref()
                .is_some_and(|p| p.phase == AgentPhase::WaitingInput)
        {
            input()
        } else {
            idle()
        };
    }
    if label != command_status(command) && !crate::overview::agent_running(s, command) {
        if label == crate::tr!("Braucht Antwort") {
            return input();
        }
        let color = crate::views::pill_status_color(label);
        return activity(label, if color == BLUE { MUTED } else { color }, false);
    }
    if runner_offline_for_command(s, command) {
        return wait();
    }
    if command.kind == CommandKind::PrepareWorkspace && command.state == CommandState::Succeeded {
        return active(crate::tr!("Antwort wird vorbereitet …"));
    }
    if command.state == CommandState::Pending {
        if let Some(("runner_wait", detail)) = startup_step(command.agent_progress.as_ref()) {
            return activity(detail.to_owned(), AMBER, false);
        }
        return active(crate::tr!("Antwort wird vorbereitet …"));
    }
    if command.state == CommandState::Accepted {
        if let Some(wait) =
            factory_protocol::interactive::prompt_wait(command.agent_progress.as_ref())
        {
            return crate::tab_activity::interactive_status(&wait);
        }
        if let Some(label) = startup_label(command) {
            return activity(label, BLUE, true);
        }
    }
    match (
        command.state,
        command.agent_progress.as_ref().map(|p| p.phase),
    ) {
        (CommandState::Succeeded, _) => idle(),
        (CommandState::Pending, _) => active(crate::tr!("Antwort wird vorbereitet …")),
        (CommandState::Accepted, Some(AgentPhase::Failed | AgentPhase::Interrupted)) => failed(),
        (CommandState::Accepted, Some(AgentPhase::Unknown)) => wait(),
        (CommandState::Accepted, Some(AgentPhase::WaitingInput)) => input(),
        (CommandState::Accepted, Some(AgentPhase::Succeeded)) => idle(),
        (CommandState::Accepted, _) if label == crate::tr!("Braucht Antwort") => input(),
        (CommandState::Accepted, _) if !prompt_received(command) => {
            active(crate::tr!("Antwort wird vorbereitet …"))
        }
        (CommandState::Accepted, _) => active(crate::tr!("Antwort entsteht …")),
        (CommandState::Failed, _) => failed(),
    }
}
