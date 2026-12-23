use factory_core::*;
use factory_protocol::{IntentProblem, IntentSolution, Snapshot, TaskHistoryEntry, TaskHistoryLevel, DISCARDED_SESSION_REASON};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub(crate) fn server_supports(snapshot: &Snapshot, capability: &str) -> bool {
    snapshot.protocol_version == factory_protocol::PROTOCOL_VERSION
        && snapshot.server_capabilities.iter().any(|cap| cap == capability)
}

pub fn hash_of(value: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

pub fn timestamp(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d.%m.%Y %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| crate::tr!("unbekannt").into())
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum Page {
    #[serde(alias = "Questions", alias = "Notifications")]
    Tasks,
    #[serde(alias = "Directs")]
    Sessions,
    Releases,
    ProjectActivity,
    Synchronization,
    Reviewer,
    Orchestrator,
    Supervisor,
    Memorizer,
    Merger,
    Diagnostics,
    Settings,
    // Preserve the former saved Overview destination.
    #[serde(rename = "Overview", alias = "Infrastructure", alias = "Runners")]
    Infrastructure,
    #[default]
    #[serde(rename = "FactoryOverview")]
    Overview,
}
impl Page {
    pub fn available_offline(self) -> bool {
        matches!(self, Self::Tasks | Self::Diagnostics)
    }

    pub fn icon(self) -> &'static str {
        use egui_phosphor::regular as icons;
        match self {
            Self::Tasks => icons::LIST_CHECKS,
            Self::Sessions => icons::TERMINAL_WINDOW,
            Self::Releases => icons::PACKAGE,
            Self::ProjectActivity => icons::ROBOT,
            Self::Synchronization => icons::ARROWS_CLOCKWISE,
            Self::Reviewer => icons::CLIPBOARD_TEXT,
            Self::Orchestrator => icons::FLOW_ARROW,
            Self::Supervisor => icons::EYE,
            Self::Memorizer => icons::BRAIN,
            Self::Merger => icons::GIT_MERGE,
            Self::Diagnostics => icons::CHART_LINE,
            Self::Settings => icons::GEAR,
            Self::Overview => icons::SQUARES_FOUR,
            Self::Infrastructure => icons::HARD_DRIVES,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Tasks => crate::tr!("Intents"),
            Self::Sessions => crate::tr!("Chats"),
            Self::Releases => crate::tr!("Releases"),
            Self::ProjectActivity => crate::tr!("Agenten"),
            Self::Synchronization => crate::tr!("Synchronisierung"),
            Self::Reviewer => "Reviewer",
            Self::Orchestrator => "Orchestrator",
            Self::Supervisor => "Supervisor",
            Self::Memorizer => "Memorizer",
            Self::Merger => "Integrator",
            Self::Diagnostics => "Log",
            Self::Settings => crate::tr!("Factory-Einstellungen"),
            Self::Overview => "Overview",
            Self::Infrastructure => "Infrastructure",
        }
    }
    pub fn global(self) -> bool {
        matches!(
            self,
            Self::Infrastructure
                | Self::Diagnostics
                | Self::Settings
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Target {
    Task(ProjectId, TicketId),
    Questions(ProjectId, String),
    IntentProblem(ProjectId, TicketId),
    Session(ProjectId, CommandId),
    RunDetails(CommandId),
    Release(ProjectId, RequestId),
    Diagnose(Option<ProjectId>),
}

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
    let mut assigned = s.tickets.iter().filter(|t|
        t.project_id == stream.project_id && t.execution_command == Some(command.id));
    if let Some(ticket) = assigned.next() {
        return assigned.next().is_none().then_some(ticket);
    }
    // Legacy assignments predate execution_command. Only use an unambiguous
    // original execution, never the root intent for an unrelated follow-up.
    let [id] = stream.ticket_ids.as_slice() else { return None; };
    if command.kind != CommandKind::RunAgent
        || command.agent_spec.as_ref().is_some_and(|spec| spec.read_only || spec.continuation.is_some())
        || s.commands.iter().any(|c| c.stream_id == stream.id && c.id != command.id
            && c.kind == CommandKind::RunAgent)
    {
        return None;
    }
    s.tickets.iter().find(|t| t.id == *id && t.project_id == stream.project_id && t.execution_command.is_none())
}

pub fn task_tokens(s: &Snapshot, t: &Ticket) -> Option<u64> {
    s.token_totals.by_intent.get(&t.id).copied()
}

pub fn task_session_command<'a>(s: &'a Snapshot, t: &Ticket) -> Option<&'a RunnerCommand> {
    let command = intent_routing_command(s, t).or_else(|| {
        if t.execution_command.is_none() && t.requested_session.is_none()
            && matches!(t.status.lifecycle(), TicketState::Backlog | TicketState::Ready)
        {
            return None;
        }
        task_command(s, t)
    })?;
    let command = publication_session_source(s, command).unwrap_or(command);
    Some(command).filter(|c| {
        t.status != TicketState::Draft && c.kind == CommandKind::RunAgent
            && (c.agent_progress.is_some() || matches!(&c.result, Some(CommandOutput::Agent { .. })))
    })
}

pub(crate) fn intent_runs<'a>(s: &'a Snapshot, t: &Ticket) -> Vec<&'a RunnerCommand> {
    let routing = s.intent_routing_commands.get(&t.id).copied();
    let mut runs: Vec<_> = s.commands.iter().filter(|c| c.kind == CommandKind::RunAgent
        && (Some(c.id) == routing || Some(c.id) == t.execution_command
            || c.agent_spec.as_ref().is_some_and(|a| a.review_of == Some(t.id))
            || (matches!(intent_run_role(c), "Implementer" | "Integrator" | "Git Merge") && s.streams.iter()
                .any(|stream| stream.id == c.stream_id && stream.ticket_ids.contains(&t.id)))))
        .collect();
    runs.sort_by_key(|c| (c.created_unix_ms, c.id));
    runs
}

pub(crate) fn current_intent_run<'a>(s: &'a Snapshot, t: &Ticket) -> Option<&'a RunnerCommand> {
    if matches!(t.status.lifecycle(), TicketState::Done | TicketState::Cancelled) {
        return task_session_command(s, t);
    }
    if t.status.lifecycle() == TicketState::Validating {
        if let Some(review) = intent_runs(s, t).into_iter().rev().find(|c|
            intent_run_role(c) == "Reviewer" && matches!(c.state, CommandState::Pending | CommandState::Accepted))
        {
            return Some(review);
        }
    }
    intent_routing_command(s, t).or_else(|| task_command(s, t).filter(|c|
        c.kind == CommandKind::RunAgent && is_merger(c) && c.agent_spec.as_ref()
            .is_some_and(|spec| !spec.prompt.starts_with(DIRECT_MERGE_PREFIX))))
        // A pinned continuation already identifies its existing session, even
        // before the Runner accepts it or reports its first native progress.
        // Do not replace that session's history with an empty Intent placeholder.
        .or_else(|| t.execution_command.and_then(|id| s.commands.iter().find(|c|
            c.id == id && t.status != TicketState::Draft && c.kind == CommandKind::RunAgent
                && command_project(s, c) == Some(t.project_id)
                && matches!(c.state, CommandState::Pending | CommandState::Accepted)
                && c.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_some()))))
        .or_else(|| task_session_command(s, t))
}

fn intent_routing_command<'a>(s: &'a Snapshot, t: &Ticket) -> Option<&'a RunnerCommand> {
    let id = s.intent_routing_commands.get(&t.id)?;
    s.commands.iter().find(|c| c.id == *id && command_project(s, c) == Some(t.project_id))
}

pub fn runner_offline_for_command(s: &Snapshot, c: &RunnerCommand) -> bool {
    matches!(c.state, CommandState::Accepted | CommandState::Pending)
        && s.runners.iter().any(|r| r.id == c.runner_id && r.connection == ConnectionState::Unreachable)
}

/// The live execution owns placement; a publication's historical source only
/// owns the transcript. Never mistake that completed source for the merger.
pub(crate) fn intent_waiting_runner<'a>(s: &'a Snapshot, t: &Ticket) -> Option<&'a factory_protocol::RunnerView> {
    if !matches!(t.status.pill_status(), "working" | "technical") { return None; }
    let live = |c: &&RunnerCommand| matches!(c.state, CommandState::Pending | CommandState::Accepted);
    let execution = s.commands.iter().find(|c| Some(c.id) == t.execution_command).filter(live);
    let command = execution.filter(|c| direct_merge_source(c).is_some()
            || c.agent_spec.as_ref().is_some_and(|spec| spec.role == APPROVED_PUBLICATION_ROLE))
        .or_else(|| current_intent_run(s, t).filter(live))
        .or(execution)?;
    s.runners.iter().find(|r| r.id == command.runner_id && r.connection == ConnectionState::Unreachable)
}

pub(crate) fn intent_runner_wait_description(s: &Snapshot, t: &Ticket) -> Option<String> {
    let runner = intent_waiting_runner(s, t)?;
    let blocker = crate::tr!("Wartet auf Runner „{}“ – nicht erreichbar.", runner.name);
    let next = match t.status {
        TicketState::IntegrationQueued | TicketState::IntegrationRetry | TicketState::IntegrationAgentMerge
        | TicketState::IntegrationCheckoutBlocked | TicketState::IntegrationCheckoutResume | TicketState::TargetMainPending =>
            crate::tr!("Review freigegeben; Integration ausstehend."),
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
pub(crate) fn publication_session_source<'a>(s: &'a Snapshot, mut command: &'a RunnerCommand) -> Option<&'a RunnerCommand> {
    let stream = command.stream_id;
    for _ in 0..s.commands.len() {
        let spec = command.agent_spec.as_ref()?;
        let parent = match spec.role.as_str() {
            MERGER_ROLE => direct_merge_source(command).or_else(||
                spec.prompt.lines().next()?.strip_prefix(MERGE_PARENT_PREFIX)?.parse().ok()),
            APPROVED_PUBLICATION_ROLE => spec.prompt.parse().ok(),
            _ => return is_implementer(command).then_some(command),
        }?;
        command = s.commands.iter().find(|c| c.id == parent && c.stream_id == stream)?;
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
    if command_publication_blocked(c) { return crate::tr!("Übernahme blockiert"); }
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
        || matches!(t.status, TicketState::RecoveryQueued | TicketState::MergerExhausted)
}

pub(crate) fn intent_blocker_detail<'a>(s: &'a Snapshot, t: &'a Ticket) -> Option<&'a str> {
    if !intent_has_blocker(t) { return None; }
    // A previous failure in a reused session is not the reason for this Intent.
    let failed = s.commands.iter().find(|c|
        Some(c.id) == t.execution_command && c.state == CommandState::Failed);
    failed.and_then(|c| match c.result.as_ref()? {
        CommandOutput::Agent { agent } => Some(agent.summary.as_str()),
        CommandOutput::WorkspaceError { workspace_error } => Some(workspace_error.as_str()),
        CommandOutput::CheckpointError { checkpoint_error } => Some(checkpoint_error.as_str()),
        CommandOutput::ReviewError { review_error } => Some(review_error.as_str()),
        CommandOutput::TargetGit { git_summary, git_succeeded: false } => Some(git_summary.as_str()),
        _ => None,
    }).filter(|detail| !detail.trim().is_empty())
        .or_else(|| s.intent_problems.iter().find(|problem| problem.ticket_id == t.id
            && Some(problem.command_id) == t.execution_command && !problem.reason.trim().is_empty())
            .map(|problem| problem.reason.as_str()))
        .or_else(|| visible_routing_note(t).filter(|note| !note.trim().is_empty()))
}

pub fn task_status(_s: &Snapshot, t: &Ticket) -> &'static str {
    intent_status_label(t.status)
}

pub(crate) fn intent_status_label(status: TicketState) -> &'static str {
    if crate::i18n::is_german() { status.label_de() } else { status.label_en() }
}

/// Presentation only: explanations never select a state, color or action.
pub(crate) fn intent_status_description(s: &Snapshot, t: &Ticket) -> String {
    if let Some(detail) = intent_runner_wait_description(s, t) { return detail; }
    let detail = if t.status.permits("accept") || t.status.completed() {
        None
    } else {
        visible_routing_note(t).or_else(||intent_blocker_detail(s,t)).or_else(|| {
            let command = if t.status.lifecycle()==TicketState::Validating {
                s.commands.iter().rev().find(|c|c.agent_spec.as_ref()
                    .is_some_and(|a|a.review_of==Some(t.id)))
            } else {
                s.commands.iter().find(|c|Some(c.id)==t.execution_command)
            }?;
            command.agent_progress.as_ref().filter(|p|
                matches!(p.phase,AgentPhase::Starting|AgentPhase::Unknown|AgentPhase::Failed|AgentPhase::Finalizing))
                .map(|p|p.summary.as_str()).filter(|text| !text.starts_with("direct-start:"))
        })
    };
    detail.filter(|s|!s.trim().is_empty())
        .unwrap_or_else(||t.status.explanation(crate::i18n::is_german()))
        .split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Submitted prompts need a generated title; drafts and explicit blockers keep their own status.
pub(crate) fn intent_analyzing(t: &Ticket) -> bool {
    t.prompt.is_some() && t.intent_title.is_none() && intent_analyzing_state(t.status)
}

pub(crate) fn intent_analyzing_state(status: TicketState) -> bool {
    matches!(status,
        TicketState::Backlog | TicketState::Ready | TicketState::DispatchPreparing | TicketState::Dispatching)
}

/// User-facing Intent status shared by lists, Overview and sessions.
pub fn task_display_status(s: &Snapshot, t: &Ticket) -> &'static str {
    if intent_waiting_runner(s, t).is_some() {
        crate::tr!("Wartet auf Runner")
    } else if intent_analyzing(t) && t.status.pill_status() == "working" {
        crate::tr!("Analysiere Intent")
    } else { task_status(s, t) }
}

pub(crate) fn implementation_startup_label(s: &Snapshot, t: &Ticket) -> Option<String> {
    if !matches!(t.status, TicketState::ImplementationPreparing | TicketState::ImplementationStarting | TicketState::InProgress) {
        return None;
    }
    let c = s.commands.iter().find(|c| Some(c.id) == t.execution_command)?;
    if c.kind != CommandKind::PrepareWorkspace || t.status != TicketState::ImplementationPreparing {
        if !is_implementer(c) || !factory_protocol::directs::reports_agent_startup(c) { return None; }
    }
    if runner_offline_for_command(s, c) || session_status(s, c) != command_status(c) { return None; }
    if c.state == CommandState::Pending { return Some(crate::tr!("Warte auf Runner").into()); }
    crate::directs::startup_label(c)
}

pub fn task_runner_blocker(s: &Snapshot, t: &Ticket) -> Option<&'static str> {
    if t.status == TicketState::Draft || t.execution_command.is_some()
        || t.status != TicketState::WaitingRunner
    {
        return None;
    }
    let assigned_online = s.scheduler_policies.iter()
        .find(|p| p.project_id == t.project_id)
        .is_some_and(|p| s.runners.iter().any(|r|
            p.runner_ids.contains(&r.id) && r.connection == ConnectionState::Online));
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
    if let Some(title) = &ticket.intent_title { return title.clone(); }
    if ticket.prompt.is_some() { return crate::tr!("Intent wird bearbeitet...").into(); }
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
    ticket.prompt.as_deref().filter(|prompt| !prompt.trim().is_empty()).unwrap_or(&ticket.description)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskBucket {
    #[default]
    Current,
    Draft,
    Archive,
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
    if (ticket.status.completed() && !ticket.status.permits("accept")) || ticket.status == TicketState::Cancelled {
        return TaskBucket::Archive;
    }
    if ticket.status == TicketState::Draft {
        return TaskBucket::Draft;
    }
    TaskBucket::Current
}

pub fn needs_answer(q: &Question) -> bool {
    !q.is_factory_handoff() && matches!(q.state, QuestionState::Pending | QuestionState::Rejected)
}
pub(crate) fn question_metadata_only(q: &Question) -> bool {
    q.external.payload["_factory_metadata_only"]==true
        // Older indexed servers did not tag their abbreviated Form payload.
        || (q.external.kind==QuestionKind::Form && q.external.payload.get("fields").is_none()
            && q.external.payload["questions"].as_array().is_some_and(|questions|
                questions.iter().all(|q|q.get("options").is_none())))
}

pub fn question_under_automation(q: &Question) -> bool {
    q.state == QuestionState::Pending && q.orchestration_note == QUESTION_AUTOMATION_PENDING
}

pub fn visible_question(q: &Question) -> bool {
    !q.is_factory_handoff() && (needs_answer(q) || q.state == QuestionState::AnswerQueued) && !question_under_automation(q)
}

pub fn question_blocks_prompt(q: &Question) -> bool {
    !q.is_factory_handoff() && (needs_answer(q) || q.state == QuestionState::AnswerQueued)
}

pub(crate) fn factory_handoff_status(q: &Question) -> &'static str {
    if q.answer.as_ref().is_some_and(|a| a["decision"] == "reject") {
        crate::tr!("Factory hat Übergabe zurückgestellt")
    } else {
        match q.state {
            QuestionState::AnswerQueued => crate::tr!("Factory bestätigt die Übergabe an OpenCode"),
            QuestionState::Answered => crate::tr!("Übergabe an Factory angefordert"),
            QuestionState::Rejected => crate::tr!("Factory-Übergabe wird erneut zugestellt"),
            _ => crate::tr!("Factory-Übergabe wird verarbeitet"),
        }
    }
}

pub(crate) fn factory_handoff_receipt(q: &Question, command: Option<&RunnerCommand>, transferred: bool) -> String {
    if q.answer.as_ref().is_some_and(|a| a["decision"] == "reject") {
        return factory_handoff_status(q).into();
    }
    let target = command.and_then(|c| c.agent_spec.as_ref()).and_then(|spec| match spec.role.as_str() {
        "" | "implementer" => Some("Reviewer"),
        _ => None,
    });
    let Some(target) = target else { return factory_handoff_status(q).into(); };
    match command.map(|c| c.state) {
        Some(CommandState::Succeeded) if transferred => format!("{} {target}", crate::tr!("Übergeben an")),
        Some(CommandState::Failed) => format!("{} {target} · {}", crate::tr!("Übergabe an"), crate::tr!("Agent-Ausführung fehlgeschlagen")),
        _ => format!("{} {target} · {}", crate::tr!("Übergabe an"), crate::tr!("wird vorbereitet")),
    }
}

pub(crate) fn has_saved_answer(q: &Question) -> bool {
    q.answer.as_ref().is_some_and(|answer| !answer.is_null())
}

pub(crate) fn intent_clarification(question: &Question, ticket: &Ticket) -> bool {
    question.state == QuestionState::Pending
        && question.external.external_id.starts_with("intent-clarification-")
        && question.external.payload["ticket_id"] == ticket.id.to_string()
        && ticket.execution_command.is_some_and(|id| question.external.payload["source_command_id"] == id.to_string())
}

pub fn active_intent_problems(s: &Snapshot, project: ProjectId) -> impl Iterator<Item = (&IntentProblem, &Ticket)> {
    intent_problems_for_status(s, project, false)
}

pub fn intent_problems_for_status(s: &Snapshot, project: ProjectId, archived: bool) -> impl Iterator<Item = (&IntentProblem, &Ticket)> {
    s.intent_problems.iter().filter_map(move |problem| {
        let ticket = s.tickets.iter().find(|t| t.id == problem.ticket_id && t.project_id == project)?;
        let active = (ticket.status.requires_attention() || ticket.status == TicketState::RecoveryQueued)
            && !s.draft_resets.iter().any(|r| r.ticket_id == ticket.id && r.command_id == problem.command_id)
            && (matches!(ticket.status.lifecycle(), TicketState::RecoveryQueued | TicketState::InProgress)
                && ticket.execution_command == Some(problem.command_id)
                || problem.solution == Some(IntentSolution::ReassignSession)
                    && matches!(ticket.status.lifecycle(), TicketState::Backlog | TicketState::Ready)
                    && ticket.execution_command.is_none() && ticket.requested_session == Some(problem.command_id));
        (active != archived).then_some((problem, ticket))
    })
}

pub fn retryable_task(snapshot: &Snapshot, ticket: &Ticket) -> bool {
    ticket.status.permits("retry")
        && task_command(snapshot, ticket).is_some_and(|c| !is_merger(c) && (
            (c.state == CommandState::Failed
                && matches!(c.kind, CommandKind::PrepareWorkspace | CommandKind::RunAgent | CommandKind::TargetGit))
            || (c.kind == CommandKind::RunAgent && c.state == CommandState::Succeeded
                && validation_blocked(ticket))))
}

pub fn validation_blocked(ticket: &Ticket) -> bool {
    matches!(ticket.status, TicketState::ValidationBlocked | TicketState::ValidationExhausted)
}

pub fn can_offer_handoff(s: &Snapshot, root: CommandId) -> bool {
    let Some(command) = s.commands.iter().rev().find(|c| c.session_root() == root) else { return false; };
    command.state == CommandState::Succeeded && implementer_needs_review_snapshot(command)
        && s.tickets.iter().any(|t| t.execution_command == Some(command.id) && t.status.permits("handoff")
            && can_take_over_session(s, t.project_id, root))
}

pub fn generic_question_title(title: &str) -> bool {
    matches!(
        title.trim().to_ascii_lowercase().as_str(),
        "questions" | "question" | "fragen" | "frage"
    )
}

pub fn question_description(payload: &serde_json::Value) -> Option<&str> {
    payload["description"].as_str().filter(|text| !text.trim().is_empty())
        .or_else(|| (payload["metadata"]["kind"] == "mcp-elicitation")
            .then(|| payload["metadata"]["message"].as_str()).flatten()
            .filter(|text| !text.trim().is_empty()))
}

#[cfg(test)]
pub fn question_field_count(q: &Question) -> usize {
    q.external.payload["fields"].as_array().into_iter().flatten()
        .filter(|field| field["hidden"] != true).count()
}

#[cfg(test)]
pub fn question_summary(q: &Question) -> String {
    if let Some(title) = q.external.payload["title"].as_str()
        .map(str::trim).filter(|title| !title.is_empty() && !generic_question_title(title))
    {
        return title.to_string();
    }
    let titles: Vec<_> = q.external.payload["fields"].as_array().into_iter().flatten()
        .filter(|field| field["hidden"] != true)
        .filter_map(|field| field["title"].as_str().or(field["description"].as_str()))
        .map(str::trim).filter(|title| !title.is_empty()).collect();
    if !titles.is_empty() {
        return titles.join(" · ");
    }
    q.external.payload["description"].as_str().filter(|text| !text.trim().is_empty())
        .unwrap_or(if q.external.kind == QuestionKind::Permission { crate::tr!("Berechtigung") } else { crate::tr!("Rückfrage") })
        .to_string()
}

pub fn question_status(state: QuestionState) -> &'static str {
    match state {
        QuestionState::Pending => crate::tr!("Antwort erforderlich"),
        QuestionState::AnswerQueued => crate::tr!("Antwort gespeichert – wartet auf OpenCode"),
        QuestionState::Answered => crate::tr!("Beantwortet"),
        QuestionState::Rejected => crate::tr!("Antwort abgelehnt · erneut prüfen"),
        QuestionState::Unknown => crate::tr!("Wartet auf OpenCode-Rückmeldung zur Antwort"),
    }
}

#[cfg(test)]
pub(crate) fn command_waits_for_answer(s: &Snapshot, c: &RunnerCommand) -> bool {
    waits_for_answer(s, c, !c.agent_spec.as_ref().is_some_and(|spec| spec.discussion))
}

fn waits_for_answer(s: &Snapshot, c: &RunnerCommand, use_phase_hint: bool) -> bool {
    if s.tickets.iter().any(|t|t.execution_command==Some(c.id)
        && (t.status.is_execution_recovery() || matches!(t.status,
            TicketState::DiscussionWaitingRunner|TicketState::ImplementationWaitingRunner))) {
        return false;
    }
    if c.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::Finalizing) {
        return false;
    }
    let questions = || s.questions.iter().filter(|q| q.command_id == c.id);
    questions().any(|q| needs_answer(q) && visible_question(q))
        || (use_phase_hint && c.state == CommandState::Accepted
            && (questions().next().is_none() || c.agent_spec.as_ref().is_some_and(|spec|
                factory_protocol::directs::is_manual_role(&spec.role) || spec.manual_turn))
            && c.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::WaitingInput))
}

pub fn session_status(s: &Snapshot, c: &RunnerCommand) -> &'static str {
    session_status_with_answer_hint(s, c, !c.agent_spec.as_ref().is_some_and(|spec| spec.discussion))
}

fn session_status_with_answer_hint(s: &Snapshot, c: &RunnerCommand, use_phase_hint: bool) -> &'static str {
    if s.session_closures
        .iter()
        .any(|v| v.root_command_id == c.session_root())
    {
        return crate::tr!("Session geschlossen");
    }
    if let Some(v) = s.runtime_terminations.iter().find(|v| v.command_id == c.id) {
        return match v.state {
            TerminationState::Stopped => crate::tr!("Runtime beendet"),
            TerminationState::Requested => crate::tr!("Beendigung angefordert"),
            TerminationState::Unknown => crate::tr!("Wartet auf Runner-Stopp"),
        };
    }
    if let Some(v) = s.controls.iter().find(|v| v.stream_id == c.stream_id) {
        match v.state {
            PauseState::HeldBeforeExecution
            | PauseState::Frozen => return crate::tr!("Pausiert"),
            PauseState::Requested => return crate::tr!("Pause angefordert – wartet auf Runner"),
            PauseState::InterruptUnverified => return crate::tr!("Wartet auf Runner-Stopp"),
            PauseState::SessionInterrupted => return crate::tr!("OpenCode-Turn pausiert"),
            PauseState::ResumeRequested => return crate::tr!("Fortsetzung angefordert"),
            PauseState::Released => {}
        }
    }
    if let Some(ticket)=s.tickets.iter().find(|t|t.execution_command==Some(c.id)
        && (t.status.is_execution_recovery() || matches!(t.status,
            TicketState::DiscussionWaitingRunner|TicketState::ImplementationWaitingRunner))) {
        return task_display_status(s,ticket);
    }
    if waits_for_answer(s, c, use_phase_hint) {
        return crate::tr!("Braucht Antwort");
    }
    if c.state == CommandState::Accepted
        && c.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::WaitingInput)
    {
        let questions = || s.questions.iter().filter(|q| q.command_id == c.id);
        if questions().all(|q|q.is_factory_handoff()) {
            if let Some(q)=questions().next() {return factory_handoff_status(q);}
        }
        if questions().any(question_under_automation) {
            return crate::tr!("In Bearbeitung");
        }
        if questions().any(|q| q.state == QuestionState::AnswerQueued) {
            return question_status(QuestionState::AnswerQueued);
        }
        if questions().any(|q| q.state == QuestionState::Unknown && has_saved_answer(q)) {
            return question_status(QuestionState::Unknown);
        }
        if questions().any(|q| q.state == QuestionState::Answered) {
            return crate::tr!("Wird fortgesetzt");
        }
        if !use_phase_hint {
            return crate::tr!("In Bearbeitung");
        }
    }
    command_status(c)
}

#[cfg(test)]
pub fn question_groups(
    s: &Snapshot,
    project: ProjectId,
    only_pending: bool,
) -> BTreeMap<String, Vec<Question>> {
    let mut groups = BTreeMap::new();
    for q in &s.questions {
        if only_pending && !needs_answer(q) {
            continue;
        }
        if s.commands
            .iter()
            .any(|c| c.id == q.command_id && !is_direct(c) && command_project(s, c) == Some(project))
        {
            groups
                .entry(q.session_id.clone())
                .or_insert_with(Vec::new)
                .push(q.clone());
        }
    }
    groups
}

pub fn sessions(s: &Snapshot, project: ProjectId, controller: bool) -> Vec<RunnerCommand> {
    let mut latest = BTreeMap::new();
    for c in &s.commands {
        if c.kind != CommandKind::RunAgent || is_direct(c) || is_merger(c) || command_project(s, c) != Some(project) {
            continue;
        }
        if c.agent_spec.as_ref().is_some_and(|a| a.read_only) != controller {
            continue;
        }
        let entry = latest.entry(c.session_root()).or_insert(c);
        if c.created_unix_ms >= entry.created_unix_ms {
            *entry = c;
        }
    }
    let mut v: Vec<_> = latest.into_values().cloned().collect();
    v.sort_by_key(|c| std::cmp::Reverse(c.created_unix_ms));
    v
}

pub fn is_direct(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|a| factory_protocol::directs::is_manual_role(&a.role))
}

pub fn is_merger(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|a| a.role == MERGER_ROLE)
}

pub(crate) fn merger_pending_status(s: &Snapshot, c: &RunnerCommand) -> Option<&'static str> {
    if !is_merger(c) || c.state != CommandState::Pending {
        return None;
    }
    let git = direct_merge_source(c).is_some();
    Some(match s.runners.iter().find(|r| r.id == c.runner_id) {
        Some(r) if r.connection == ConnectionState::Online => {
            if is_merger_recovery(c) && !r.capabilities.iter().any(|capability| capability == MERGER_RECOVERY_CAPABILITY) {
                crate::tr!("Merger-Wiederaufnahme braucht einen neueren Runner")
            } else if r.capabilities.iter().any(|capability| capability == MERGER_CAPABILITY) {
                if git { crate::tr!("Git Merge eingereiht") } else { crate::tr!("Merger eingereiht") }
            } else if git {
                crate::tr!("Runner unterstützt Git Merge nicht")
            } else {
                crate::tr!("Runner unterstützt Merger nicht")
            }
        }
        _ if git => crate::tr!("Git Merge wartet auf Runner"),
        _ => crate::tr!("Merger wartet auf Runner"),
    })
}

pub(crate) fn merger_ticket<'a>(s: &'a Snapshot, c: &RunnerCommand) -> Option<&'a Ticket> {
    is_merger(c).then(|| s.tickets.iter().find(|t| t.execution_command == Some(c.id))).flatten()
}

pub(crate) fn session_role_page(c: &RunnerCommand) -> Page {
    if is_merger(c) {
        return Page::Merger;
    }
    match c.agent_spec.as_ref().filter(|a| a.read_only).map(|a| a.role.as_str()) {
        Some("supervisor") => Page::Supervisor,
        Some("reviewer") => Page::Reviewer,
        Some("memorizer" | "orchestrator-memory") => Page::Memorizer,
        Some(_) => Page::Orchestrator,
        None => Page::Sessions,
    }
}

pub fn sessions_for_page(s: &Snapshot, project: ProjectId, page: Page) -> Vec<RunnerCommand> {
    if page == Page::Sessions { return Vec::new(); }
    if page == Page::ProjectActivity {
        let mut commands = sessions_for_page(s, project, Page::Supervisor);
        commands.extend(sessions_for_page(s, project, Page::Memorizer));
        commands.extend(sessions_for_page(s, project, Page::Orchestrator)
            .into_iter().filter(|command| command.kind == CommandKind::RunAgent));
        commands.sort_by_key(|c| std::cmp::Reverse((c.created_unix_ms, c.id)));
        return commands;
    }
    if page == Page::Merger {
        return s.commands.iter().rev().filter(|c| is_merger(c) && command_project(s, c) == Some(project)).cloned().collect();
    }
    let mut commands: Vec<_> = sessions(s, project, true)
        .into_iter()
        .filter(|c| session_role_page(c) == page)
        .collect();
    if page == Page::Orchestrator {
        commands.extend(s.commands.iter().filter(|c| {
            c.kind == CommandKind::PrepareWorkspace
                && matches!(c.state, CommandState::Pending | CommandState::Accepted | CommandState::Failed)
                && s.streams.iter().any(|w| w.id == c.stream_id && w.project_id == project && w.goal == "Orchestrator")
        }).cloned());
        commands.sort_by_key(|c| std::cmp::Reverse(c.created_unix_ms));
    }
    commands
}

pub(crate) fn intent_run_role(c: &RunnerCommand) -> &'static str {
    match c.agent_spec.as_ref().map(|a| a.role.as_str()) {
        Some("orchestrator" | "orchestrator-question") => "Orchestrator",
        Some("reviewer") => "Reviewer",
        Some(MERGER_ROLE) if direct_merge_source(c).is_some() => "Git Merge",
        Some(MERGER_ROLE) => "Integrator",
        Some(APPROVED_PUBLICATION_ROLE) => "Git Merge",
        Some("supervisor") => "Supervisor",
        Some("memorizer" | "orchestrator-memory") => "Memorizer",
        Some("direct") => crate::tr!("Chat"),
        Some(factory_protocol::releases::AGENT_ROLE) => crate::tr!("Projekt-Engineer"),
        _ if c.kind == CommandKind::RunAgent => "Implementer",
        _ if c.kind == CommandKind::TargetGit => "Git",
        _ => crate::tr!("Arbeitsbereich"),
    }
}

pub(crate) fn intent_run_stage(c: &RunnerCommand) -> &'static str {
    if c.agent_spec.as_ref().is_some_and(|spec| spec.discussion) {
        "Discussion"
    } else {
        intent_run_role(c)
    }
}

pub(crate) fn intent_stage_attempt(s: &Snapshot, t: &Ticket, run: &RunnerCommand, stage: &str) -> Option<usize> {
    if intent_run_stage(run) != stage {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let key = |command: &RunnerCommand| if stage == "Integrator" { command.id } else { command.session_root() };
    intent_runs(s, t).into_iter().filter(|c| intent_run_stage(c) == stage)
        .map(key).filter(|root| seen.insert(*root))
        .position(|root| root == key(run)).map(|index| index + 1)
}

pub(crate) fn intent_run_summary(
    command: &RunnerCommand,
    entry: Option<&TaskHistoryEntry>,
) -> (String, Option<TaskHistoryLevel>) {
    use TaskHistoryLevel::*;
    let status = || (command_status(command).into(), None);
    if is_implementer(command) && command_publication_blocked(command) {
        return (crate::tr!("Arbeitsstand erhalten · Git-Schritt nicht abgeschlossen").into(), Some(Warning));
    }
    if is_implementer(command) && matches!(&command.result, Some(CommandOutput::Agent { agent })
        if agent.summary.lines().next() == Some(PUBLICATION_PREPARED_PREFIX))
    {
        return (crate::tr!("Review-Snapshot gesichert").into(), Some(Success));
    }
    if command_publication_blocked(command) || command_publication_unconfirmed(command) {
        return status();
    }
    let role = intent_run_role(command);
    let result = match &command.result {
        Some(CommandOutput::Agent { agent })
            if command.state == CommandState::Succeeded && agent.phase == AgentPhase::Succeeded => {
            Some(agent.summary.trim())
        }
        _ => None,
    };
    if role == "Memorizer" {
        // A successful model response alone doesn't prove the notes were saved.
        let Some(entry) = entry else { return status() };
        return match entry.message.as_str() {
            "Memorizer hat Wissen für den Branch gespeichert" => {
                let observation = result
                    .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
                    .and_then(|value| {
                        ["summary", "memory"].iter().find_map(|field| {
                            value[*field].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
                        })
                    })
                    .unwrap_or_else(|| crate::tr!("Branch-Wissen gespeichert.").into());
                (observation, Some(Success))
            }
            "Memorizer-Auswertung abgeschlossen" => (crate::tr!("Auswertung abgeschlossen.").into(), Some(Info)),
            "Memorizer prüft den abgeschlossenen Lauf" => (crate::tr!("Prüft den Lauf.").into(), Some(Info)),
            _ => status(),
        };
    }
    if let Some(result) = result {
        if matches!(role, "Integrator" | "Git Merge") && publication_was_confirmed(result) {
            return (crate::tr!("Merge erfolgreich durchgeführt.").into(), Some(Success));
        }
        if role == "Implementer" {
            let detail = result.split_once("\nAgentenergebnis:\n").map(|(_, text)| text.trim())
                .unwrap_or(result);
            if !detail.is_empty() && !detail.starts_with("[yoloforge:") {
                return (detail.into(), Some(Success));
            }
        }
    }
    if let Some(entry) = entry {
        let summary = match (role, entry.message.as_str()) {
            ("Supervisor", "Supervisor-Auswertung abgeschlossen") => crate::tr!("Auswertung abgeschlossen."),
            ("Supervisor", "Supervisor prüft die Session") => crate::tr!("Prüft den Lauf."),
            ("Reviewer", "Reviewer hat die Erfüllung anhand des Textes bestätigt") => crate::tr!("Ergebnis per Textprüfung bestätigt."),
            ("Reviewer", "Reviewer hat Nacharbeit mit Vorrang eingereiht") => crate::tr!("Nacharbeit eingereiht."),
            ("Reviewer", "Reviewer konnte die Erfüllung anhand des Textes nicht beurteilen") => crate::tr!("Ergebnis nicht beurteilbar."),
            ("Reviewer", "Reviewer konnte kein gültiges Urteil abgeben") => crate::tr!("Kein gültiges Urteil."),
            ("Reviewer", "Limit für automatische Nacharbeit erreicht") => crate::tr!("Limit für automatische Nacharbeit erreicht"),
            _ => return status(),
        };
        return (summary.into(), Some(entry.level));
    }
    status()
}

/// Include both assigned and queued Intents. An explicitly selected Intent can
/// also be shown here when viewing a run outside its original session.
#[cfg(test)]
pub fn session_intents(s: &Snapshot, root: CommandId, selected: Option<TicketId>) -> Vec<&Ticket> {
    let commands: Vec<_> = s.commands.iter()
        .filter(|c| c.kind == CommandKind::RunAgent && c.session_root() == root)
        .collect();
    let project = commands.iter().min_by_key(|c| c.created_unix_ms).and_then(|c| command_project(s, c));
    // Publication moves an Intent's execution pointer to the Merger. Use
    // its explicit source chain to put the Intent back in the original session.
    let executions: BTreeMap<_, _> = s.tickets.iter().filter_map(|ticket| {
        let id = ticket.execution_command?;
        let source = s.commands.iter().find(|c| c.id == id)
            .and_then(|c| publication_session_source(s, c))
            .map_or(id, |c| c.id);
        Some((ticket.id, source))
    }).collect();
    let runs: Vec<_> = commands.iter().filter_map(|c| {
        Some((c.id, s.streams.iter().find(|w| w.id == c.stream_id)?))
    }).collect();
    let mut intents: Vec<_> = s.tickets.iter().filter(|t| {
        selected == Some(t.id) || (t.status != TicketState::Draft && (
            (t.requested_session == Some(root) && t.execution_command.is_none() && Some(t.project_id) == project)
            || runs.iter().any(|(id, stream)| stream.project_id == t.project_id
                && (t.execution_command == Some(*id) || executions.get(&t.id) == Some(id)
                    || (t.execution_command.is_none() && *id == root && stream.ticket_ids.contains(&t.id))))
        ))
    }).collect();
    intents.sort_by_key(|t| std::cmp::Reverse((t.created_unix_ms, t.id)));
    intents
}

#[cfg(test)]
pub fn question_groups_for_tab(
    s: &Snapshot,
    project: ProjectId,
    archived: bool,
) -> BTreeMap<String, Vec<Question>> {
    question_groups(s, project, false)
        .into_iter()
        .filter_map(|(session, mut questions)| {
            questions.retain(|q| (q.state == QuestionState::Answered) == archived);
            (!questions.is_empty()).then_some((session, questions))
        })
        .collect()
}

#[cfg(test)]
pub struct QuestionTaskGroup<'a> {
    pub command: &'a RunnerCommand,
    pub questions: Vec<Question>,
}

#[cfg(test)]
pub fn question_task_groups(s: &Snapshot, project: ProjectId, archived: bool) -> Vec<QuestionTaskGroup<'_>> {
    let mut groups: Vec<QuestionTaskGroup<'_>> = Vec::new();
    for q in &s.questions {
        let Some(command) = s.commands.iter().find(|c| c.id == q.command_id
            && command_project(s, c) == Some(project)
            && !c.agent_spec.as_ref().is_some_and(|spec| spec.discussion)) else { continue };
        if let Some(group) = groups.iter_mut().find(|group| group.command.id == command.id) {
            group.questions.push(q.clone());
        } else {
            groups.push(QuestionTaskGroup {command,questions:vec![q.clone()]});
        }
    }
    groups.retain(|group| group.questions.iter().all(|q| q.state == QuestionState::Answered) == archived);
    groups.reverse();
    groups
}

pub fn session_closed(s: &Snapshot, command: &RunnerCommand) -> bool {
    s.session_closures
        .iter()
        .any(|c| c.root_command_id == command.session_root())
        || s.runtime_terminations
            .iter()
            .any(|t| t.command_id == command.id && t.state == TerminationState::Stopped)
}

/// Controller runs are one-shot evaluations, not reusable worker sessions.
/// Terminal results are retained in the archive, including failed evaluations.
pub fn controller_archived(s: &Snapshot, command: &RunnerCommand) -> bool {
    session_closed(s, command)
        || matches!(command.state, CommandState::Succeeded | CommandState::Failed)
}

const ORCHESTRATOR_FAILURE_ARCHIVE_DELAY_MS: u64 = 60 * 60 * 1000;

pub fn orchestrator_failure_archive_at(s: &Snapshot, command: &RunnerCommand) -> u64 {
    // Older servers provide activity for agent runs, but no timestamp for preparation failures.
    s.command_failed_unix_ms
        .get(&command.id)
        .copied()
        .or_else(|| s.session_activity_unix_ms.get(&command.session_id()).copied())
        .unwrap_or(command.created_unix_ms)
        .max(command.created_unix_ms)
        .saturating_add(ORCHESTRATOR_FAILURE_ARCHIVE_DELAY_MS)
}

pub fn session_archived_for_page(
    s: &Snapshot,
    command: &RunnerCommand,
    page: Page,
    now_ms: u64,
    manually_archived: &std::collections::BTreeSet<CommandId>,
) -> bool {
    let page = if page == Page::Sessions { session_role_page(command) } else { page };
    match page {
        Page::Sessions => session_closed(s, command),
        Page::Orchestrator if command.state == CommandState::Failed
            && !command.agent_spec.as_ref().is_some_and(|spec|spec.read_only) => {
            manually_archived.contains(&command.id)
                || now_ms >= orchestrator_failure_archive_at(s, command)
        }
        Page::Orchestrator if command.kind == CommandKind::PrepareWorkspace => false,
        _ => controller_archived(s, command),
    }
}

#[cfg(test)]
pub fn assignable_sessions(s: &Snapshot, project: ProjectId) -> Vec<RunnerCommand> {
    sessions(s, project, false)
        .into_iter()
        .filter(|c| {
            !s.session_closures
                .iter()
                .any(|v| v.root_command_id == c.session_root())
                && !s.runtime_terminations.iter().any(|v| v.command_id == c.id)
                && !s.commands.iter().any(|v| v.stream_id == c.stream_id && is_merger(v))
        })
        .collect()
}

/// A normal closure retires scheduling but can be reopened by a user prompt.
/// An explicitly terminated runtime must not be restarted through this editor.
pub fn can_prompt_session(s: &Snapshot, project: ProjectId, root: CommandId) -> bool {
    !s.draft_resets.iter().any(|reset| reset.root_id == root)
        && !s.session_closures.iter().any(|closure| closure.root_command_id == root
        && closure.reason == DISCARDED_SESSION_REASON)
        && s.commands.iter().any(|c| c.kind == CommandKind::RunAgent && !is_direct(c) && !is_merger(c) && c.session_root() == root
        && command_project(s, c) == Some(project)
        && !session_requires_new_worktree(s, root)
        && c.agent_spec.as_ref().is_some_and(|agent| !agent.read_only))
        && !s.runtime_terminations.iter().any(|termination| s.commands.iter().any(|c|
            c.id == termination.command_id && c.session_root() == root))
}

pub fn can_take_over_session(s: &Snapshot, project: ProjectId, root: CommandId) -> bool {
    can_prompt_session(s, project, root)
        // Context pages may contain only recent continuation turns, not the
        // original root command. Takeover belongs to the current execution.
        && s.commands.iter().filter(|c| c.session_root() == root)
            .max_by_key(|c| (c.created_unix_ms, c.id)).is_some_and(|current|
            s.commands.iter().filter(|c| c.stream_id == current.stream_id)
                .max_by_key(|c| (c.created_unix_ms, c.id)).is_some_and(|latest|
                latest.session_root() == root && is_implementer(latest) && implementer_needs_review_snapshot(latest)
                && s.tickets.iter().any(|t| t.execution_command == Some(latest.id)
                     && t.status.permits("manual") && !t.status.is_discussion() && !t.status.blocks_implementation_prompt())))
}

/// Publication can remove the old worktree, even when the Merger ran only Git.
pub fn session_requires_new_worktree(s: &Snapshot, root: CommandId) -> bool {
    s.commands.iter().find(|c| c.id == root).is_some_and(|source| {
        s.commands.iter().any(|c| c.stream_id == source.stream_id && is_merger(c)
            && (retired_worktree_after_publication(c)
                || c.agent_spec.as_ref().is_some_and(|spec| !spec.prompt.starts_with(DIRECT_MERGE_PREFIX))))
    })
}

pub fn session_title(s: &Snapshot, c: &RunnerCommand) -> String {
    if c.agent_spec.as_ref().is_some_and(|spec| spec.role == factory_protocol::releases::AGENT_ROLE) {
        return crate::tr!("Projekt-Engineer").into();
    }
    if let Some(ticket) = merger_ticket(s, c) {
        return task_summary(s, ticket);
    }
    if c.kind == CommandKind::PrepareWorkspace {
        return crate::tr!("Orchestrator-Vorbereitung").into();
    }
    if let Some(ticket) = c.agent_spec.as_ref().and_then(|a| a.review_of)
        .and_then(|id| s.tickets.iter().find(|t| t.id == id)) {
        return task_summary(s, ticket);
    }
    s.session_titles
        .get(&c.session_id())
        .map(|v| v.trim())
        .filter(|v| !v.is_empty() && *v != format!("Factory {}", c.session_root()))
        .or_else(|| {
            c.agent_spec.as_ref().and_then(|spec| {
                if !spec.read_only {
                    return None;
                }
                match spec.role.as_str() {
                    "supervisor" => Some(crate::tr!("Supervisor-Auswertung")),
                    "orchestrator" => Some(crate::tr!("Orchestrator-Auswertung")),
                    "orchestrator-question" => Some(crate::tr!("Orchestrator-Rückfragenauswertung")),
                    "memorizer" | "orchestrator-memory" => Some(crate::tr!("Memorizer-Wissensauswertung")),
                    "reviewer" => Some(crate::tr!("Reviewer-Validierung")),
                    _ => None,
                }
            })
        })
        .or_else(|| {
            s.streams
                .iter()
                .find(|w| w.id == c.stream_id)
                .map(|w| w.goal.trim())
                .filter(|v| !v.is_empty())
        })
        .unwrap_or("Session")
        .to_string()
}

/// Build once per session-list frame, never from a sort comparator or a row.
/// Snapshot-wide joins are linear; row metadata is then a constant-time lookup.
pub(crate) struct SessionListIndex<'a> {
    commands: HashMap<CommandId, &'a RunnerCommand>,
    created: HashMap<CommandId, u64>,
    changed: HashMap<CommandId, u64>,
    tickets: HashMap<TicketId, (usize, &'a Ticket)>,
    assigned: HashMap<CommandId, (&'a Ticket, (u64, u64, usize))>,
    unassigned: HashMap<StreamId, (&'a Ticket, usize)>,
}

impl<'a> SessionListIndex<'a> {
    pub(crate) fn new(s: &'a Snapshot) -> Self {
        let mut index = Self {
            commands: HashMap::with_capacity(s.commands.len()),
            created: HashMap::new(), changed: HashMap::new(),
            tickets: HashMap::with_capacity(s.tickets.len()),
            assigned: HashMap::new(), unassigned: HashMap::new(),
        };
        for command in &s.commands {
            index.commands.entry(command.id).or_insert(command);
            let root = command.session_root();
            let created = index.created.entry(root).or_default();
            *created = (*created).max(command.created_unix_ms);
            if let Some(activity) = s.session_activity_unix_ms.get(&command.session_id()) {
                let changed = index.changed.entry(root).or_default();
                *changed = (*changed).max(*activity);
            }
        }
        for closure in &s.session_closures {
            let changed = index.changed.entry(closure.root_command_id).or_default();
            *changed = (*changed).max(closure.closed_unix_ms);
        }
        for (position, ticket) in s.tickets.iter().enumerate() {
            index.tickets.entry(ticket.id).or_insert((position, ticket));
            if let Some(command) = ticket.execution_command.and_then(|id| index.commands.get(&id)) {
                let root = command.session_root();
                let changed = index.changed.entry(root).or_default();
                *changed = (*changed).max(ticket.updated_unix_ms);
                let key = (command.created_unix_ms, ticket.created_unix_ms, position);
                let latest = index.assigned.entry(root).or_insert((ticket, key));
                if key > latest.1 { *latest = (ticket, key); }
            }
        }
        for stream in &s.streams {
            for id in &stream.ticket_ids {
                if let Some(&(position, ticket)) = index.tickets.get(id).filter(|(_, ticket)| ticket.execution_command.is_none()) {
                    let latest = index.unassigned.entry(stream.id).or_insert((ticket, position));
                    if (ticket.created_unix_ms, position) > (latest.0.created_unix_ms, latest.1) {
                        *latest = (ticket, position);
                    }
                }
            }
        }
        index
    }

    pub(crate) fn command(&self, id: CommandId) -> Option<&'a RunnerCommand> {
        self.commands.get(&id).copied()
    }

    pub(crate) fn activity(&self, command: &RunnerCommand) -> u64 {
        let root = command.session_root();
        self.created.get(&root).copied().unwrap_or(command.created_unix_ms)
            .max(self.changed.get(&root).copied().unwrap_or(0))
    }

    pub(crate) fn direct_activity(&self, direct: &factory_protocol::directs::Direct) -> u64 {
        direct.root_command_id.and_then(|id| self.commands.get(&id))
            .map(|command| self.activity(command)).unwrap_or(direct.created_unix_ms)
    }

    pub(crate) fn last_task(&self, command: &RunnerCommand) -> Option<&'a Ticket> {
        if let Some(id) = command.agent_spec.as_ref().and_then(|spec| spec.review_of) {
            return self.tickets.get(&id).map(|(_, ticket)| *ticket);
        }
        let assigned = self.assigned.get(&command.session_root()).copied();
        let unassigned = self.unassigned.get(&command.stream_id).map(|&(ticket, position)|
            (ticket, (command.created_unix_ms, ticket.created_unix_ms, position)));
        assigned.into_iter().chain(unassigned).max_by_key(|(_, key)| *key).map(|(ticket, _)| ticket)
    }
}

pub fn session_last_task<'a>(s: &'a Snapshot, c: &RunnerCommand) -> Option<&'a Ticket> {
    if let Some(id) = c.agent_spec.as_ref().and_then(|a| a.review_of) {
        return s.tickets.iter().find(|t| t.id == id);
    }
    s.tickets
        .iter()
        .filter_map(|ticket| {
            if let Some(id) = ticket.execution_command {
                let assigned = s.commands.iter().find(|command| {
                    command.id == id && command.session_root() == c.session_root()
                })?;
                Some((ticket, (assigned.created_unix_ms, ticket.created_unix_ms)))
            } else if s
                .streams
                .iter()
                .any(|w| w.id == c.stream_id && w.ticket_ids.contains(&ticket.id))
            {
                Some((ticket, (c.created_unix_ms, ticket.created_unix_ms)))
            } else {
                None
            }
        })
        .max_by_key(|(_, key)| *key)
        .map(|(ticket, _)| ticket)
}

#[cfg(test)]
pub fn session_last_activity(s: &Snapshot, c: &RunnerCommand) -> u64 {
    let commands = s
        .commands
        .iter()
        .filter(|command| command.session_root() == c.session_root())
        .map(|command| command.created_unix_ms)
        .max()
        .unwrap_or(c.created_unix_ms);
    let closed = s
        .session_closures
        .iter()
        .filter(|v| v.root_command_id == c.session_root())
        .map(|v| v.closed_unix_ms)
        .max()
        .unwrap_or(0);
    let tasks = s
        .tickets
        .iter()
        .filter(|ticket| {
            ticket.execution_command.is_some_and(|id| {
                s.commands
                    .iter()
                    .any(|command| command.id == id && command.session_root() == c.session_root())
            })
        })
        .map(|ticket| ticket.updated_unix_ms)
        .max()
        .unwrap_or(0);
    s.session_activity_unix_ms
        .get(&c.session_id())
        .copied()
        .unwrap_or(0)
        .max(commands)
        .max(closed)
        .max(tasks)
}

pub fn session_row_status(s: &Snapshot, c: &RunnerCommand) -> &'static str {
    if c.agent_spec.as_ref().is_some_and(|a| a.read_only) && controller_archived(s, c) {
        return crate::tr!("Archiviert");
    }
    if session_closed(s, c) {
        return crate::tr!("Geschlossen");
    }
    let working = s.commands.iter().any(|command| {
        command.session_root() == c.session_root()
            && command.state == CommandState::Accepted
            && command
                .agent_progress
                .as_ref()
                .is_none_or(|p| matches!(p.phase, AgentPhase::Starting | AgentPhase::Running))
            && !s
                .runtime_terminations
                .iter()
                .any(|t| t.command_id == command.id)
            && !s.controls.iter().any(|control| {
                control.stream_id == command.stream_id && control.state != PauseState::Released
            })
            && !s
                .questions
                .iter()
                .any(|q| q.command_id == command.id && q.state != QuestionState::Answered)
    });
    if working {
        "Working"
    } else {
        crate::tr!("Offen")
    }
}
pub fn viewed_execution(
    s: &Snapshot,
    root: CommandId,
    selected: Option<CommandId>,
) -> Option<&RunnerCommand> {
    let matches = |c: &&RunnerCommand| c.kind == CommandKind::RunAgent && c.session_root() == root;
    selected
        .and_then(|id| s.commands.iter().find(|c| c.id == id && matches(c)))
        .or_else(|| {
            s.commands
                .iter()
                .rev()
                .filter(matches)
                .find(|c| c.state != CommandState::Pending)
        })
        .or_else(|| s.commands.iter().rev().find(matches))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_are_scoped_and_time_is_safe() {
        assert_eq!(Page::Tasks.title(), "Intents");
        assert!(!timestamp(0).is_empty());
    }
}
