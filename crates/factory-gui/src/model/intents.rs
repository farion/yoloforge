use super::*;

pub fn command_project(s: &Snapshot, c: &RunnerCommand) -> Option<ProjectId> {
    s.streams
        .iter()
        .find(|w| w.id == c.stream_id)
        .map(|w| w.project_id)
}

pub fn task_command<'a>(s: &'a Snapshot, t: &Ticket) -> Option<&'a RunnerCommand> {
    t.execution_command
        .and_then(|id| s.commands.iter().find(|c| c.id == id))
        .or_else(|| {
            s.commands.iter().rev().find(|c| {
                s.streams
                    .iter()
                    .any(|w| w.id == c.stream_id && w.ticket_ids.contains(&t.id))
            })
        })
}

pub fn question_intent<'a>(s: &'a Snapshot, question: &Question) -> Option<&'a Ticket> {
    let command = s.commands.iter().find(|c| c.id == question.command_id)?;
    let stream = s.streams.iter().find(|w| w.id == command.stream_id)?;
    let mut assigned = s
        .tickets
        .iter()
        .filter(|t| t.project_id == stream.project_id && t.execution_command == Some(command.id));
    if let Some(ticket) = assigned.next() {
        return assigned.next().is_none().then_some(ticket);
    }
    // Legacy assignments predate execution_command. Only use an unambiguous
    // original execution, never the root intent for an unrelated follow-up.
    let [id] = stream.ticket_ids.as_slice() else {
        return None;
    };
    if command.kind != CommandKind::RunAgent
        || command
            .agent_spec
            .as_ref()
            .is_some_and(|spec| spec.read_only || spec.continuation.is_some())
        || s.commands.iter().any(|c| {
            c.stream_id == stream.id && c.id != command.id && c.kind == CommandKind::RunAgent
        })
    {
        return None;
    }
    s.tickets
        .iter()
        .find(|t| t.id == *id && t.project_id == stream.project_id && t.execution_command.is_none())
}

pub fn task_tokens(s: &Snapshot, t: &Ticket) -> Option<u64> {
    s.token_totals.by_intent.get(&t.id).copied()
}

pub fn task_session_command<'a>(s: &'a Snapshot, t: &Ticket) -> Option<&'a RunnerCommand> {
    let command = intent_routing_command(s, t).or_else(|| {
        if t.execution_command.is_none()
            && t.requested_session.is_none()
            && matches!(
                t.status.lifecycle(),
                TicketState::Backlog | TicketState::Ready
            )
        {
            return None;
        }
        task_command(s, t)
    })?;
    let command = publication_session_source(s, command).unwrap_or(command);
    Some(command).filter(|c| {
        t.status != TicketState::Draft
            && c.kind == CommandKind::RunAgent
            && (c.agent_progress.is_some()
                || matches!(&c.result, Some(CommandOutput::Agent { .. })))
    })
}

pub(crate) fn intent_runs<'a>(s: &'a Snapshot, t: &Ticket) -> Vec<&'a RunnerCommand> {
    let routing = s.intent_routing_commands.get(&t.id).copied();
    let mut runs: Vec<_> = s
        .commands
        .iter()
        .filter(|c| {
            c.kind == CommandKind::RunAgent
                && (Some(c.id) == routing
                    || Some(c.id) == t.execution_command
                    || c.agent_spec
                        .as_ref()
                        .is_some_and(|a| a.review_of == Some(t.id))
                    || (matches!(
                        intent_run_role(c),
                        "Implementer" | "Integrator" | "Git Merge"
                    ) && s.streams.iter().any(|stream| {
                        stream.id == c.stream_id && stream.ticket_ids.contains(&t.id)
                    })))
        })
        .collect();
    runs.sort_by_key(|c| (c.created_unix_ms, c.id));
    runs
}

pub(crate) fn current_intent_run<'a>(s: &'a Snapshot, t: &Ticket) -> Option<&'a RunnerCommand> {
    if matches!(
        t.status.lifecycle(),
        TicketState::Done | TicketState::Cancelled
    ) {
        return task_session_command(s, t);
    }
    if t.status.lifecycle() == TicketState::Validating {
        if let Some(review) = intent_runs(s, t).into_iter().rev().find(|c| {
            intent_run_role(c) == "Reviewer"
                && matches!(c.state, CommandState::Pending | CommandState::Accepted)
        }) {
            return Some(review);
        }
    }
    intent_routing_command(s, t)
        .or_else(|| {
            task_command(s, t).filter(|c| {
                c.kind == CommandKind::RunAgent
                    && is_merger(c)
                    && c.agent_spec
                        .as_ref()
                        .is_some_and(|spec| !spec.prompt.starts_with(DIRECT_MERGE_PREFIX))
            })
        })
        // A pinned continuation already identifies its existing session, even
        // before the Runner accepts it or reports its first native progress.
        // Do not replace that session's history with an empty Intent placeholder.
        .or_else(|| {
            t.execution_command.and_then(|id| {
                s.commands.iter().find(|c| {
                    c.id == id
                        && t.status != TicketState::Draft
                        && c.kind == CommandKind::RunAgent
                        && command_project(s, c) == Some(t.project_id)
                        && matches!(c.state, CommandState::Pending | CommandState::Accepted)
                        && c.agent_spec
                            .as_ref()
                            .is_some_and(|spec| spec.continuation.is_some())
                })
            })
        })
        .or_else(|| task_session_command(s, t))
}

pub(super) fn intent_routing_command<'a>(s: &'a Snapshot, t: &Ticket) -> Option<&'a RunnerCommand> {
    let id = s.intent_routing_commands.get(&t.id)?;
    s.commands
        .iter()
        .find(|c| c.id == *id && command_project(s, c) == Some(t.project_id))
}

pub fn runner_offline_for_command(s: &Snapshot, c: &RunnerCommand) -> bool {
    matches!(c.state, CommandState::Accepted | CommandState::Pending)
        && s.runners
            .iter()
            .any(|r| r.id == c.runner_id && r.connection == ConnectionState::Unreachable)
}

/// The live execution owns placement; a publication's historical source only
/// owns the transcript. Never mistake that completed source for the merger.
pub(crate) fn intent_waiting_runner<'a>(
    s: &'a Snapshot,
    t: &Ticket,
) -> Option<&'a factory_protocol::RunnerView> {
    if t.status.is_candidate_phase() || !matches!(t.status.pill_status(), "working" | "technical") {
        return None;
    }
    let command = live_intent_command(s, t, current_intent_run(s, t))?;
    s.runners
        .iter()
        .find(|r| r.id == command.runner_id && r.connection == ConnectionState::Unreachable)
}

pub(crate) fn live_intent_command<'a>(
    s: &'a Snapshot,
    t: &Ticket,
    current: Option<&'a RunnerCommand>,
) -> Option<&'a RunnerCommand> {
    let live =
        |c: &&RunnerCommand| matches!(c.state, CommandState::Pending | CommandState::Accepted);
    let execution = s
        .commands
        .iter()
        .find(|c| Some(c.id) == t.execution_command)
        .filter(live);
    execution
        .filter(|c| {
            direct_merge_source(c).is_some()
                || c.agent_spec
                    .as_ref()
                    .is_some_and(|spec| spec.role == APPROVED_PUBLICATION_ROLE)
        })
        .or_else(|| current.filter(live))
        .or(execution)
}

pub(crate) fn intent_runner_wait_description(s: &Snapshot, t: &Ticket) -> Option<String> {
    let runner = intent_waiting_runner(s, t)?;
    let blocker = crate::tr!(
        "Wartet auf Runner „{}“ – nicht erreichbar.",
        crate::runner_status::marked(&runner.name)
    );
    let next = match t.status {
        TicketState::IntegrationQueued
        | TicketState::IntegrationRetry
        | TicketState::IntegrationAgentMerge
        | TicketState::IntegrationCheckoutBlocked
        | TicketState::IntegrationCheckoutResume
        | TicketState::TargetMainPending => {
            crate::tr!("Review freigegeben; Integration ausstehend.")
        }
        TicketState::SnapshotRetry => crate::tr!("Ergebnissicherung ausstehend."),
        _ => match t.status.overview() {
            IntentOverviewColumn::Validation => crate::tr!("Review ausstehend."),
            IntentOverviewColumn::Orchestrator => crate::tr!("Intent-Analyse ausstehend."),
            _ => crate::tr!("Ausführung ausstehend."),
        },
    };
    Some(format!("{blocker} {next}"))
}

/// Delivery can repoint a ticket at a separate Git or Merger run. Follow its
/// explicit ancestry, not the latest Implementer (which may belong to another intent).
pub(crate) fn publication_session_source<'a>(
    s: &'a Snapshot,
    mut command: &'a RunnerCommand,
) -> Option<&'a RunnerCommand> {
    let stream = command.stream_id;
    for _ in 0..s.commands.len() {
        let spec = command.agent_spec.as_ref()?;
        let parent = match spec.role.as_str() {
            MERGER_ROLE => direct_merge_source(command).or_else(|| {
                spec.prompt
                    .lines()
                    .next()?
                    .strip_prefix(MERGE_PARENT_PREFIX)?
                    .parse()
                    .ok()
            }),
            APPROVED_PUBLICATION_ROLE => spec.prompt.parse().ok(),
            _ => return is_implementer(command).then_some(command),
        }?;
        command = s
            .commands
            .iter()
            .find(|c| c.id == parent && c.stream_id == stream)?;
    }
    None
}

pub fn execution_was_published(s: &Snapshot, command: &RunnerCommand) -> bool {
    s.tickets.iter().filter(|t| t.status.completed()).any(|t| {
        let Some(delivery) = t.execution_command.filter(|id| *id != command.id)
            .and_then(|id| s.commands.iter().find(|c| c.id == id && c.stream_id == command.stream_id)) else { return false; };
        delivery.state == CommandState::Succeeded
            && matches!(&delivery.result, Some(CommandOutput::Agent { agent }) if publication_was_confirmed(&agent.summary))
            && publication_session_source(s, delivery).is_some_and(|source| source.id == command.id)
    })
}

pub fn command_status(c: &RunnerCommand) -> &'static str {
    if command_publication_blocked(c) {
        return crate::tr!("Übernahme blockiert");
    }
    if let Some(p) = &c.agent_progress {
        return match p.phase {
            AgentPhase::Starting => crate::tr!("Wird gestartet"),
            AgentPhase::Running => crate::tr!("In Bearbeitung"),
            AgentPhase::WaitingInput => crate::tr!("Braucht Antwort"),
            AgentPhase::Finalizing => crate::tr!("Wird abgeschlossen"),
            AgentPhase::Unknown => crate::tr!("Wartet auf Runner-Rückmeldung"),
            AgentPhase::Succeeded => crate::tr!("Fertig"),
            AgentPhase::Failed => crate::tr!("Fehlgeschlagen"),
            AgentPhase::Interrupted => crate::tr!("Unterbrochen"),
        };
    }
    match c.state {
        CommandState::Pending => crate::tr!("Eingereiht"),
        CommandState::Accepted => crate::tr!("In Bearbeitung"),
        CommandState::Succeeded => crate::tr!("Abgeschlossen"),
        CommandState::Failed => crate::tr!("Fehlgeschlagen"),
    }
}

pub(crate) fn discussion_turn_needs_decision(ticket: &Ticket) -> bool {
    ticket.status == TicketState::DiscussionNeedsDecision
}

pub(crate) fn visible_routing_note(t: &Ticket) -> Option<&str> {
    // Hide redundant historical boilerplate in the explanation only. Neither
    // this text nor its visibility can affect the canonical state or actions.
    (!t.routing_note.is_empty() && t.routing_note != factory_protocol::DISCUSSION_OPEN_NOTE)
        .then_some(t.routing_note.as_str())
}

pub(crate) fn intent_has_blocker(t: &Ticket) -> bool {
    t.status.pill_status() == "error"
        || matches!(
            t.status,
            TicketState::RecoveryQueued | TicketState::MergerExhausted
        )
}

pub(crate) fn intent_blocker_detail<'a>(s: &'a Snapshot, t: &'a Ticket) -> Option<&'a str> {
    if !intent_has_blocker(t) {
        return None;
    }
    // A previous failure in a reused session is not the reason for this Intent.
    let failed = s
        .commands
        .iter()
        .find(|c| Some(c.id) == t.execution_command && c.state == CommandState::Failed);
    failed
        .and_then(|c| match c.result.as_ref()? {
            CommandOutput::Agent { agent } => Some(agent.summary.as_str()),
            CommandOutput::WorkspaceError { workspace_error } => Some(workspace_error.as_str()),
            CommandOutput::CheckpointError { checkpoint_error } => Some(checkpoint_error.as_str()),
            CommandOutput::ReviewError { review_error } => Some(review_error.as_str()),
            CommandOutput::TargetGit {
                git_summary,
                git_succeeded: false,
            } => Some(git_summary.as_str()),
            _ => None,
        })
        .filter(|detail| !detail.trim().is_empty())
        .or_else(|| {
            s.intent_problems
                .iter()
                .find(|problem| {
                    problem.ticket_id == t.id
                        && Some(problem.command_id) == t.execution_command
                        && !problem.reason.trim().is_empty()
                })
                .map(|problem| problem.reason.as_str())
        })
        .or_else(|| visible_routing_note(t).filter(|note| !note.trim().is_empty()))
}

pub fn task_status(_s: &Snapshot, t: &Ticket) -> &'static str {
    intent_status_label(t.status)
}

pub(crate) fn intent_status_label(status: TicketState) -> &'static str {
    if crate::i18n::is_german() {
        status.label_de()
    } else {
        status.label_en()
    }
}

/// Presentation only: explanations never select a state, color or action.

pub(crate) fn intent_status_description(s: &Snapshot, t: &Ticket) -> String {
    if let Some(detail) = intent_runner_wait_description(s, t) {
        return detail;
    }
    if let Some(step) = implementation_startup_label(s, t) {
        return step;
    }
    use TicketState::*;
    let detail = if t.status.permits("answer")
        || t.status.completed()
        || matches!(
            t.status,
            Draft
                | Cancelled
                | Ready
                | InProgress
                | DiscussionRunning
                | DiscussionNeedsDecision
                | Validating
                | ValidationFinalizing
        ) {
        None
    } else {
        visible_routing_note(t)
            .filter(|text| !text.trim().is_empty())
            .or_else(|| intent_blocker_detail(s, t))
            .or_else(|| {
                if !matches!(
                    t.status,
                    ImplementationStarting
                        | ImplementationPreparing
                        | ValidationStarting
                        | DiscussionPreparing
                ) {
                    return None;
                }
                let command = live_intent_command(s, t, current_intent_run(s, t))?;
                let assigned = if t.status == ValidationStarting {
                    command
                        .agent_spec
                        .as_ref()
                        .is_some_and(|a| a.review_of == Some(t.id))
                } else {
                    Some(command.id) == t.execution_command
                };
                command
                    .agent_progress
                    .as_ref()
                    .filter(|p| assigned && p.phase == AgentPhase::Starting)
                    .map(|p| p.summary.as_str())
                    .filter(|text| !text.starts_with("direct-start:"))
            })
    };
    detail
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| t.status.explanation(crate::i18n::is_german()))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Submitted prompts need a generated title; drafts and explicit blockers keep their own status.

pub(crate) fn intent_analyzing(t: &Ticket) -> bool {
    t.prompt.is_some() && t.intent_title.is_none() && intent_analyzing_state(t.status)
}

pub(crate) fn intent_analyzing_state(status: TicketState) -> bool {
    matches!(
        status,
        TicketState::Backlog
            | TicketState::Ready
            | TicketState::DispatchPreparing
            | TicketState::Dispatching
    )
}

/// User-facing Intent status shared by lists, Overview and sessions.

pub fn task_display_status(s: &Snapshot, t: &Ticket) -> &'static str {
    if intent_waiting_runner(s, t).is_some() {
        crate::tr!("Wartet auf Runner")
    } else if intent_analyzing(t) && t.status.pill_status() == "working" {
        crate::tr!("Analysiere Intent")
    } else {
        task_status(s, t)
    }
}

pub(crate) fn implementation_startup_label(s: &Snapshot, t: &Ticket) -> Option<String> {
    if !matches!(
        t.status,
        TicketState::ImplementationPreparing
            | TicketState::ImplementationStarting
            | TicketState::InProgress
    ) {
        return None;
    }
    let c = s
        .commands
        .iter()
        .find(|c| Some(c.id) == t.execution_command)?;
    if c.kind != CommandKind::PrepareWorkspace || t.status != TicketState::ImplementationPreparing {
        if !is_implementer(c) || !factory_protocol::directs::reports_agent_startup(c) {
            return None;
        }
    }
    if runner_offline_for_command(s, c) || session_status(s, c) != command_status(c) {
        return None;
    }
    if c.state == CommandState::Pending {
        return Some(crate::tr!("Warte auf Runner").into());
    }
    crate::directs::startup_label(c)
}

pub fn task_runner_blocker(s: &Snapshot, t: &Ticket) -> Option<&'static str> {
    if t.status == TicketState::Draft
        || t.execution_command.is_some()
        || t.status != TicketState::WaitingRunner
    {
        return None;
    }
    let assigned_online = s
        .scheduler_policies
        .iter()
        .find(|p| p.project_id == t.project_id)
        .is_some_and(|p| {
            s.runners
                .iter()
                .any(|r| p.runner_ids.contains(&r.id) && r.connection == ConnectionState::Online)
        });
    Some(if assigned_online {
        crate::tr!("Kein zugeordneter Runner ist für die ausgewählten MCPs bereit.")
    } else {
        crate::tr!("Kein zugeordneter Runner ist online. Prüfe die Runner-Zuordnung im Projekt.")
    })
}

pub fn task_summary(snapshot: &Snapshot, ticket: &Ticket) -> String {
    let text = task_text(snapshot, ticket);
    if ticket.key.is_empty() {
        text
    } else {
        format!("{} {text}", ticket.key)
    }
}

pub fn task_preview_source<'a>(snapshot: &'a Snapshot, ticket: &'a Ticket) -> &'a str {
    snapshot
        .task_result_summary(ticket)
        .unwrap_or_else(|| ticket.prompt.as_deref().unwrap_or(&ticket.description))
}

pub fn task_text(_snapshot: &Snapshot, ticket: &Ticket) -> String {
    task_intent_text(ticket)
}

pub fn task_intent_text(ticket: &Ticket) -> String {
    if let Some(title) = &ticket.intent_title {
        return title.clone();
    }
    if ticket.prompt.is_some() {
        return crate::tr!("Intent wird bearbeitet...").into();
    }
    // Technical tickets have an explicitly supplied title, not a generated one.
    let source = task_intent_source(ticket);
    if ticket.title.trim().is_empty() {
        return crate::design::elide_first_line(source, 80);
    }
    let mut summary = ticket.title.clone();
    if source
        .strip_prefix(&ticket.title)
        .is_some_and(|tail| !tail.trim().is_empty())
        && !summary.ends_with('…')
    {
        summary.push('…');
    }
    summary
}

pub fn task_intent_source(ticket: &Ticket) -> &str {
    ticket
        .prompt
        .as_deref()
        .filter(|prompt| !prompt.trim().is_empty())
        .unwrap_or(&ticket.description)
}

impl TaskBucket {
    pub const ALL: [Self; 3] = [Self::Current, Self::Draft, Self::Archive];

    pub fn title(self) -> &'static str {
        match self {
            Self::Current => "Queue",
            Self::Draft => crate::tr!("Draft"),
            Self::Archive => crate::tr!("Archiv"),
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// Keep results in the current list until the user accepts them.

pub fn task_bucket(_snapshot: &Snapshot, ticket: &Ticket) -> TaskBucket {
    if (ticket.status.completed() && !ticket.status.permits("accept"))
        || ticket.status == TicketState::Cancelled
    {
        return TaskBucket::Archive;
    }
    if ticket.status == TicketState::Draft {
        return TaskBucket::Draft;
    }
    TaskBucket::Current
}
