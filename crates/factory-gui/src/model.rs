use factory_core::*;
use factory_protocol::{IntentProblem, IntentSolution, Snapshot, TaskHistoryEntry, TaskHistoryLevel, DISCARDED_SESSION_REASON};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InboxFilter {
    #[default]
    All,
    Questions,
    Problems,
}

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
    #[default]
    Tasks,
    Questions,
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
    Notifications,
    Settings,
    // Preserve the former saved Overview destination.
    #[serde(rename = "Overview", alias = "Infrastructure", alias = "Runners")]
    Infrastructure,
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
            Self::Questions => icons::TRAY,
            Self::Sessions => icons::TERMINAL_WINDOW,
            Self::Releases => icons::PACKAGE,
            Self::ProjectActivity => icons::PULSE,
            Self::Synchronization => icons::ARROWS_CLOCKWISE,
            Self::Reviewer => icons::CLIPBOARD_TEXT,
            Self::Orchestrator => icons::FLOW_ARROW,
            Self::Supervisor => icons::EYE,
            Self::Memorizer => icons::BRAIN,
            Self::Merger => icons::GIT_MERGE,
            Self::Diagnostics => icons::CHART_LINE,
            Self::Notifications => icons::BELL,
            Self::Settings => icons::GEAR,
            Self::Overview => icons::SQUARES_FOUR,
            Self::Infrastructure => icons::HARD_DRIVES,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Tasks => crate::tr!("Intents"),
            Self::Questions => crate::tr!("Inbox"),
            Self::Sessions => crate::tr!("Sessions"),
            Self::Releases => crate::tr!("Releases"),
            Self::ProjectActivity => crate::tr!("Projektaktivität"),
            Self::Synchronization => crate::tr!("Synchronisierung"),
            Self::Reviewer => "Reviewer",
            Self::Orchestrator => "Orchestrator",
            Self::Supervisor => "Supervisor",
            Self::Memorizer => "Memorizer",
            Self::Merger => "Merger",
            Self::Diagnostics => "Log",
            Self::Notifications => crate::tr!("Benachrichtigungen"),
            Self::Settings => crate::tr!("Einstellungen"),
            Self::Overview => "Overview",
            Self::Infrastructure => "Infrastructure",
        }
    }
    pub fn global(self) -> bool {
        matches!(
            self,
            Self::Overview
                | Self::Infrastructure
                | Self::Diagnostics
                | Self::Notifications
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

impl Target {
    pub fn notification_label(&self) -> &'static str {
        match self {
            Self::Task(..) => crate::tr!("Zur Aufgabe"),
            Self::Questions(..) => crate::tr!("Zur Rückfrage"),
            Self::IntentProblem(..) => crate::tr!("Zur Inbox"),
            Self::Session(..) => crate::tr!("Zur Session"),
            Self::RunDetails(..) => crate::tr!("Laufdetails …"),
            Self::Release(..) => crate::tr!("Zum Release"),
            Self::Diagnose(..) => crate::tr!("Zum Log"),
        }
    }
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
    t.execution_command.and_then(|id| s.token_totals.by_execution.get(&id).copied())
}

pub fn task_session_command<'a>(s: &'a Snapshot, t: &Ticket) -> Option<&'a RunnerCommand> {
    let command = intent_routing_command(s, t).or_else(|| {
        if t.execution_command.is_none() && t.requested_session.is_none()
            && matches!(t.status, TicketState::Backlog | TicketState::Ready)
        {
            return None;
        }
        task_command(s, t)
    })?;
    let command = publication_session_source(s, command).unwrap_or(command);
    Some(command).filter(|c| {
        !t.draft && c.kind == CommandKind::RunAgent
            && (c.agent_progress.is_some() || matches!(&c.result, Some(CommandOutput::Agent { .. })))
    })
}

pub(crate) fn intent_runs<'a>(s: &'a Snapshot, t: &Ticket) -> Vec<&'a RunnerCommand> {
    let routing = s.intent_routing_commands.get(&t.id).copied();
    let mut runs: Vec<_> = s.commands.iter().filter(|c| c.kind == CommandKind::RunAgent
        && (Some(c.id) == routing || Some(c.id) == t.execution_command
            || c.agent_spec.as_ref().is_some_and(|a| a.review_of == Some(t.id))
            || (matches!(intent_run_role(c), "Implementer" | "Merger" | "Git Merge") && s.streams.iter()
                .any(|stream| stream.id == c.stream_id && stream.ticket_ids.contains(&t.id)))))
        .collect();
    runs.sort_by_key(|c| (c.created_unix_ms, c.id));
    runs
}

pub(crate) fn current_intent_run<'a>(s: &'a Snapshot, t: &Ticket) -> Option<&'a RunnerCommand> {
    if matches!(t.status, TicketState::Done | TicketState::Cancelled) {
        return task_session_command(s, t);
    }
    if t.status == TicketState::Validating {
        if let Some(review) = intent_runs(s, t).into_iter().rev().find(|c|
            intent_run_role(c) == "Reviewer" && matches!(c.state, CommandState::Pending | CommandState::Accepted))
        {
            return Some(review);
        }
    }
    intent_routing_command(s, t).or_else(|| task_command(s, t).filter(|c|
        c.kind == CommandKind::RunAgent && is_merger(c) && c.agent_spec.as_ref()
            .is_some_and(|spec| !spec.prompt.starts_with(DIRECT_MERGE_PREFIX))))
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
    s.tickets.iter().filter(|t| t.status == TicketState::Done).any(|t| {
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
            AgentPhase::Unknown if p.summary.starts_with(EXECUTION_JOURNAL_MISSING) =>
                crate::tr!("Blockiert"),
            AgentPhase::Unknown if p.summary.contains("model") || p.summary.contains("provider") =>
                crate::tr!("OpenCode-Modell prüfen"),
            AgentPhase::Unknown if p.summary.contains("registration") || p.summary.contains("service unavailable") =>
                crate::tr!("Wartet auf OpenCode"),
            AgentPhase::Unknown if p.summary.contains("runtime") => crate::tr!("Wartet auf Ausführungsumgebung"),
            AgentPhase::Unknown => crate::tr!("Factory prüft den OpenCode-Lauf"),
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

pub(crate) fn discussion_turn_needs_decision(command: &RunnerCommand) -> bool {
    let summary=match &command.result {
        Some(CommandOutput::Agent {agent})=>Some(agent.summary.as_str()),
        _=>command.agent_progress.as_ref().map(|p|p.summary.as_str()),
    };
    // Keep plain-text follow-up questions conservative as well as native
    // question forms. This is an offer of explicit actions, never approval.
    command.kind==CommandKind::RunAgent && command.state==CommandState::Succeeded
        && summary.is_some_and(|text| !text.trim().is_empty() && !text.contains(['?', '？']))
}

fn discussion_status(s: &Snapshot, t: &Ticket) -> &'static str {
    // A resumed discussion can be queued without an assigned run. Don't use
    // an older command from the stream to decide whose turn it is.
    if let Some(c) = s.commands.iter().find(|c| Some(c.id) == t.execution_command) {
        if runner_offline_for_command(s, c) {
            return crate::tr!("Runner offline");
        }
        if session_closed(s, c) {
            return session_status(s, c);
        }
        if c.state == CommandState::Failed {
            return command_status(c);
        }
        let questions = || s.questions.iter().filter(|q| q.command_id == c.id);
        if waits_for_answer(s, c, false) {
            return crate::tr!("Diskussion: Antwort benötigt");
        }
        if questions().any(|q| q.state == QuestionState::AnswerQueued) {
            return question_status(QuestionState::AnswerQueued);
        }
        match c.state {
            // A completed turn without an open question needs an explicit
            // decision, not an automatic implementation approval.
            CommandState::Succeeded if c.kind == CommandKind::RunAgent => return if discussion_turn_needs_decision(c) {
                crate::tr!("Diskussion: Entscheidung benötigt")
            } else {
                crate::tr!("Diskussion: Antwort benötigt")
            },
            CommandState::Pending | CommandState::Accepted | CommandState::Succeeded
                if c.kind == CommandKind::PrepareWorkspace => return crate::tr!("Wird vorbereitet"),
            _ => {
                let status = session_status_with_answer_hint(s, c, false);
                return if c.state == CommandState::Pending && status == crate::tr!("Eingereiht") {
                    if s.projects.iter().any(|p| p.id == t.project_id && p.paused) {
                        crate::tr!("Projekt pausiert")
                    } else {
                        crate::tr!("Wartet auf Start")
                    }
                } else { status };
            }
        }
    }
    if s.projects.iter().any(|p| p.id == t.project_id && p.paused) {
        crate::tr!("Projekt pausiert")
    } else {
        crate::tr!("Eingereiht")
    }
}

pub(crate) fn visible_routing_note(t: &Ticket) -> Option<&str> {
    // The discussion marker controls workflow, not what the user is waiting for.
    (!t.routing_note.is_empty() && t.routing_note != factory_protocol::DISCUSSION_OPEN_NOTE)
        .then_some(t.routing_note.as_str())
}

pub fn task_status(s: &Snapshot, t: &Ticket) -> &'static str {
    if t.status == TicketState::Cancelled {
        return crate::tr!("Abgebrochen");
    }
    if t.routing_note == INTEGRATION_CHECKOUT_BLOCKED_NOTE {
        return crate::tr!("Merge blockiert: lokale Änderungen");
    }
    if t.routing_note == INTEGRATION_WAITING_NOTE && t.status == TicketState::InProgress {
        return crate::tr!("Reintegrieren");
    }
    if t.draft {
        return crate::tr!("Entwurf");
    }
    if t.routing_note == factory_protocol::DISCUSSION_OPEN_NOTE {
        return discussion_status(s, t);
    }
    match t.status {
        TicketState::Validating => return crate::tr!("In Validierung"),
        TicketState::ReworkQueued => return crate::tr!("Nacharbeit hat Vorrang"),
        TicketState::Blocked if validation_blocked(t) => return crate::tr!("Validierung blockiert"),
        _ => {}
    }
    let paused = s.projects.iter().any(|p| p.id == t.project_id && p.paused);
    if delivery_retry_pending(t) {
        return if paused { crate::tr!("Projekt pausiert") }
            else if t.routing_note == SNAPSHOT_RETRY_NOTE { crate::tr!("Review-Snapshot wird erneut gesichert") }
            else { crate::tr!("Integration wird erneut versucht") };
    }
    if let Some(c) = task_command(s, t) {
        if c.state == CommandState::Pending && paused {
            return crate::tr!("Projekt pausiert");
        }
        if c.kind == CommandKind::PrepareWorkspace
            && matches!(c.state, CommandState::Pending | CommandState::Accepted | CommandState::Succeeded)
        {
            return crate::tr!("Wird vorbereitet");
        }
        if c.kind == CommandKind::RunAgent && c.state == CommandState::Pending
            && session_status(s, c) == crate::tr!("Eingereiht")
        {
            return crate::tr!("Wartet auf Start");
        }
        if matches!(c.state, CommandState::Accepted | CommandState::Pending) {
            return session_status(s, c);
        }
        return command_status(c);
    }
    match t.status {
        TicketState::Backlog | TicketState::Ready => {
            if paused {
                crate::tr!("Projekt pausiert")
            } else if s
                .scheduler_policies
                .iter()
                .any(|p| p.project_id == t.project_id && !p.enabled)
            {
                crate::tr!("Verteilung pausiert")
            } else if task_runner_blocker(s, t).is_some() {
                crate::tr!("Wartend")
            } else if let Some(status) = task_routing_status(&t.routing_note) {
                status
            } else if !s
                .runners
                .iter()
                .any(|r| r.connection == ConnectionState::Online)
            {
                crate::tr!("Wartend")
            } else {
                crate::tr!("Eingereiht")
            }
        }
        TicketState::InProgress => crate::tr!("In Bearbeitung"),
        TicketState::Blocked => crate::tr!("Blockiert"),
        TicketState::Review => crate::tr!("Fertig"),
        TicketState::Done => crate::tr!("Abgeschlossen"),
        TicketState::Cancelled => crate::tr!("Abgebrochen"),
        TicketState::Validating | TicketState::ReworkQueued => unreachable!(),
    }
}

/// Canonical user-facing Intent status shared by lists, Overview and sessions.
pub fn task_display_status(s: &Snapshot, t: &Ticket) -> &'static str {
    if t.status == TicketState::Blocked && t.routing_note == MERGER_ATTEMPTS_EXHAUSTED_NOTE {
        return crate::tr!("Fehlgeschlagen");
    }
    if t.status == TicketState::Done || manually_completed_merger(s, t) {
        return crate::tr!("Abgeschlossen");
    }
    if t.status == TicketState::Cancelled {
        return crate::tr!("Abgebrochen");
    }
    if t.draft || t.routing_note == factory_protocol::DISCUSSION_OPEN_NOTE {
        return task_status(s, t);
    }
    if t.status == TicketState::ReworkQueued {
        return crate::tr!("Nacharbeit hat Vorrang");
    }
    if t.routing_note==INTEGRATION_WAITING_NOTE && t.status==TicketState::InProgress {
        return crate::tr!("Reintegrieren");
    }
    let command = task_command(s, t);
    let routing = intent_routing_command(s, t);
    if command.is_some_and(|c|s.manual_sessions.contains(&c.session_root())) {
        return discussion_status(s,t);
    }
    if routing.into_iter().chain(command).any(|c| runner_offline_for_command(s, c)) {
        return crate::tr!("Runner offline");
    }
    if routing.into_iter().chain(command).any(|c| c.state == CommandState::Accepted
        && c.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::Unknown
            && p.summary.starts_with(EXECUTION_JOURNAL_MISSING)))
    {
        return crate::tr!("Blockiert");
    }
    if routing.into_iter().chain(command).any(|c| command_waits_for_answer(s, c)) {
        return crate::tr!("Braucht Antwort");
    }
    if let Some(git) = command.filter(|c| direct_merge_source(c).is_some()) {
        if delivery_retry_pending(t) || command_publication_blocked(git) || command_publication_unconfirmed(git) {
            return task_status(s, t);
        }
        return match git.state {
            CommandState::Pending => merger_pending_status(s, git).unwrap_or_else(|| command_status(git)),
            CommandState::Accepted => crate::tr!("Git Merge läuft"),
            CommandState::Failed => crate::tr!("Git Merge fehlgeschlagen"),
            _ => command_status(git),
        };
    }
    if let Some(merge) = command.filter(|c| is_merger(c)
        || c.agent_spec.as_ref().is_some_and(|spec| spec.role == APPROVED_PUBLICATION_ROLE))
    {
        return if merge.state == CommandState::Accepted { crate::tr!("Mergen") }
            else { crate::tr!("Warten auf Merger") };
    }
    if t.routing_note == INTEGRATION_RETRY_NOTE || t.routing_note == INTEGRATION_CHECKOUT_BLOCKED_NOTE {
        return crate::tr!("Warten auf Merger");
    }
    if matches!(t.status, TicketState::Validating | TicketState::Review | TicketState::ReworkQueued)
        || validation_blocked(t) || t.routing_note == SNAPSHOT_RETRY_NOTE
    {
        return crate::tr!("Review");
    }
    if routing_waits_for_session(&t.routing_note) {
        return crate::tr!("Warten auf Session");
    }
    if routing.into_iter().chain(command).any(|c| waits_for_opencode(s, c)) {
        return crate::tr!("Initialisiere OpenCode");
    }
    if let Some(command) = command {
        if t.routing_note == factory_protocol::IMPLEMENT_DISCUSSION {
            if command.kind == CommandKind::PrepareWorkspace
                && matches!(command.state, CommandState::Pending | CommandState::Accepted | CommandState::Succeeded)
            {
                return crate::tr!("Wird vorbereitet");
            }
            if command.kind == CommandKind::RunAgent && command.state == CommandState::Pending {
                return crate::tr!("Wartet auf Start");
            }
        }
        return match command.state {
            CommandState::Pending => crate::tr!("Wartet auf Start"),
            CommandState::Failed => if t.status==TicketState::Blocked {
                crate::tr!("Blockiert")
            } else {crate::tr!("Fehlgeschlagen")},
            CommandState::Succeeded => crate::tr!("Wartet auf Review"),
            CommandState::Accepted if command.agent_progress.as_ref()
                .is_some_and(|p|p.phase==AgentPhase::Running) => crate::tr!("Implementieren"),
            CommandState::Accepted => command_status(command),
        };
    }
    if routing.is_some_and(|c| matches!(c.state, CommandState::Accepted | CommandState::Pending))
        || t.routing_note.starts_with("Orchestrator entscheidet")
        || t.routing_note == "Orchestrator wird vorbereitet"
    {
        return crate::tr!("Dispatching");
    }
    if task_runner_blocker(s, t).is_some() && s.scheduler_policies.iter()
        .find(|p| p.project_id == t.project_id)
        .is_some_and(|p| !s.runners.iter().any(|r| p.runner_ids.contains(&r.id)
            && r.connection == ConnectionState::Online))
    {
        return crate::tr!("Runner offline");
    }
    crate::tr!("Eingereiht")
}

fn waits_for_opencode(s: &Snapshot, c: &RunnerCommand) -> bool {
    if c.kind != CommandKind::RunAgent {
        return false;
    }
    let status = session_status(s, c);
    // Use the runner's readiness while there is no progress report; once
    // available, the session status is more specific than the runner heartbeat.
    match c.state {
        CommandState::Accepted if status == crate::tr!("Wartet auf OpenCode") => true,
        CommandState::Accepted | CommandState::Pending if c.agent_progress.is_none()
            && status == command_status(c) =>
        {
            s.runners.iter().any(|r| r.id == c.runner_id && r.connection == ConnectionState::Online
                && matches!(r.opencode, OpenCodeStatus::Unavailable))
        }
        _ => false,
    }
}

pub fn task_runner_blocker(s: &Snapshot, t: &Ticket) -> Option<&'static str> {
    if t.draft || t.execution_command.is_some()
        || !matches!(t.status, TicketState::Backlog | TicketState::Ready)
        || !t.routing_note.starts_with("Wartet auf verfügbaren Runner")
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

pub(crate) fn routing_waits_for_session(note: &str) -> bool {
    note.starts_with("Wartet auf erfolgreichen Abschluss")
        || note.starts_with("Session wartet")
        || note.starts_with("Fortsetzung wartet")
        || note.starts_with("Orchestrator: vorhandene Session")
}

/// The existing server protocol records the orchestration stage in routing_note.
/// Keep older servers and already queued tickets readable without a migration.
fn task_routing_status(note: &str) -> Option<&'static str> {
    if note == "Orchestrator wird vorbereitet" {
        Some(crate::tr!("Wird vorbereitet"))
    } else if note.starts_with("Orchestrator entscheidet") {
        Some(crate::tr!("Orchestrator prüft"))
    } else if note.starts_with("Orchestrator-Vorbereitung fehlgeschlagen")
        || note.starts_with("Orchestrator: Lauf fehlgeschlagen")
    {
        Some(crate::tr!("Wartet auf Wiederholung"))
    } else if note.starts_with("Orchestrator-Vorbereitung wurde abgebrochen")
        || note.starts_with("Orchestrator kann noch nicht starten")
        || note.starts_with("Orchestrator wartet: Im Ausführungsprofil fehlt ein Modell")
        || note.starts_with("Orchestrierungs-Tokenbudget blockiert")
        || note.starts_with("Ausgewaehlte Session nicht mehr")
    {
        Some(crate::tr!("Blockiert"))
    } else if note == "Orchestrator wartet: Kein Repository für den ausgewählten Runner verfügbar" {
        Some(crate::tr!("Projektquelle für diesen Runner fehlt"))
    } else if note == "Orchestrator wartet: Runner hat keinen Zugriff auf den Projektpfad" {
        Some(crate::tr!("Runner hat keinen Zugriff auf den Projektpfad"))
    } else if note.starts_with("Orchestrator wartet:") {
        Some(crate::tr!("Orchestrator wartet"))
    } else if routing_waits_for_session(note) {
        Some(crate::tr!("Wartet auf Session"))
    } else {
        None
    }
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

/// Archive cancelled intents and confirmed successes, not unresolved work.
pub fn task_bucket(snapshot: &Snapshot, ticket: &Ticket) -> TaskBucket {
    if ticket.status == TicketState::Cancelled {
        return TaskBucket::Archive;
    }
    if ticket.draft {
        return TaskBucket::Draft;
    }
    // The central integration receipt supersedes the older execution's
    // publication summary, including list rows without full execution details.
    if ticket.status == TicketState::Done && ticket.routing_note == INTEGRATION_CONFIRMED_NOTE {
        return TaskBucket::Archive;
    }
    if manually_completed_merger(snapshot, ticket) {
        return TaskBucket::Archive;
    }
    if matches!(ticket.status, TicketState::Blocked | TicketState::Validating | TicketState::ReworkQueued) {
        return TaskBucket::Current;
    }
    let Some(command) = task_command(snapshot, ticket) else {
        return if ticket.status == TicketState::Done {
            TaskBucket::Archive
        } else {
            TaskBucket::Current
        };
    };
    // A prepared review snapshot is not a failed publication. If the
    // server closes the intent after reviewing a no-code result, no
    // publication confirmation is expected for that snapshot.
    let completed_without_publication = ticket.status == TicketState::Done
        && matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.summary.starts_with(PUBLICATION_PREPARED_PREFIX));
    if command_publication_blocked(command)
        || (command_publication_unconfirmed(command) && !completed_without_publication)
    {
        return TaskBucket::Current;
    }
    let progress = command.agent_progress.as_ref().or(match &command.result {
        Some(CommandOutput::Agent { agent }) => Some(agent),
        _ => None,
    });
    let positive = (command.kind == CommandKind::RunAgent
        && command.state == CommandState::Succeeded
        && !command
            .agent_spec
            .as_ref()
            .is_some_and(|spec| spec.read_only)
        && progress.is_some_and(|p| p.phase == AgentPhase::Succeeded))
        || (command.kind == CommandKind::TargetGit && command.state == CommandState::Succeeded
            && matches!(&command.result, Some(CommandOutput::TargetGit { git_succeeded: true, .. })));
    let unresolved = snapshot
        .questions
        .iter()
        .any(|q| q.command_id == command.id && q.state != QuestionState::Answered);
    if positive && !unresolved {
        TaskBucket::Archive
    } else {
        TaskBucket::Current
    }
}

fn manually_completed_merger(s: &Snapshot, ticket: &Ticket) -> bool {
    ticket.status == TicketState::Done && task_command(s, ticket).is_some_and(|c|
        is_merger(c) && c.state == CommandState::Failed)
}

pub fn needs_answer(q: &Question) -> bool {
    matches!(q.state, QuestionState::Pending | QuestionState::Rejected)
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

pub fn inbox_question(q: &Question) -> bool {
    (needs_answer(q) || q.state == QuestionState::AnswerQueued) && !question_under_automation(q)
}

pub fn question_blocks_prompt(q: &Question) -> bool {
    needs_answer(q) || q.state == QuestionState::AnswerQueued
}

pub(crate) fn has_saved_answer(q: &Question) -> bool {
    q.answer.as_ref().is_some_and(|answer| !answer.is_null())
}

pub struct DiscussionInboxEntry<'a> {
    pub command: &'a RunnerCommand,
    pub ticket: Option<&'a Ticket>,
    pub open: bool,
}

pub fn inbox_discussions(s: &Snapshot, project: ProjectId) -> Vec<DiscussionInboxEntry<'_>> {
    let discussed_roots: std::collections::BTreeSet<_> = s.questions.iter()
        .filter(|q| !question_under_automation(q))
        .filter_map(|q| s.commands.iter().find(|c| c.id == q.command_id))
        .filter(|c| c.agent_spec.as_ref().is_some_and(|spec| spec.discussion))
        .map(RunnerCommand::session_root)
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    s.commands.iter().rev().filter_map(|command| {
        let root = command.session_root();
        if !command.agent_spec.as_ref().is_some_and(|spec| spec.discussion) || !seen.insert(root)
        {
            return None;
        }
        let stream = s.streams.iter().find(|w| w.id == command.stream_id && w.project_id == project)?;
        let ticket = s.tickets.iter().find(|t| t.project_id == project && t.execution_command == Some(command.id))
            .or_else(|| {
                let [id] = stream.ticket_ids.as_slice() else { return None };
                s.tickets.iter().find(|t| t.id == *id && t.project_id == project)
            });
        let open = matches!(command.state, CommandState::Accepted | CommandState::Succeeded)
            && ticket.is_some_and(|t| !t.draft && t.status == TicketState::InProgress
                && t.routing_note == factory_protocol::DISCUSSION_OPEN_NOTE && t.execution_command == Some(command.id)
                && [crate::tr!("Diskussion: Antwort benötigt"), crate::tr!("Diskussion: Entscheidung benötigt")]
                    .contains(&discussion_status(s, t)));
        (open || discussed_roots.contains(&root)).then_some(DiscussionInboxEntry { command, ticket, open })
    }).collect()
}

pub fn inbox_problems(s: &Snapshot, project: ProjectId) -> impl Iterator<Item = (&IntentProblem, &Ticket)> {
    inbox_problems_for_tab(s, project, false)
}

pub fn inbox_problems_for_tab(s: &Snapshot, project: ProjectId, archived: bool) -> impl Iterator<Item = (&IntentProblem, &Ticket)> {
    s.intent_problems.iter().filter_map(move |problem| {
        let ticket = s.tickets.iter().find(|t| t.id == problem.ticket_id && t.project_id == project)?;
        let active = !ticket.draft && !delivery_retry_pending(ticket)
            && !s.draft_resets.iter().any(|r| r.ticket_id == ticket.id && r.command_id == problem.command_id)
            && (matches!(ticket.status, TicketState::Blocked | TicketState::InProgress)
                && ticket.execution_command == Some(problem.command_id)
                || problem.solution == Some(IntentSolution::ReassignSession)
                    && matches!(ticket.status, TicketState::Backlog | TicketState::Ready)
                    && ticket.execution_command.is_none() && ticket.requested_session == Some(problem.command_id));
        (active != archived).then_some((problem, ticket))
    })
}

pub fn retryable_task(snapshot: &Snapshot, ticket: &Ticket) -> bool {
    !ticket.draft && matches!(ticket.status, TicketState::InProgress | TicketState::Blocked)
        && task_command(snapshot, ticket).is_some_and(|c| !is_merger(c) && (
            (c.state == CommandState::Failed
                && matches!(c.kind, CommandKind::PrepareWorkspace | CommandKind::RunAgent | CommandKind::TargetGit))
            || (c.kind == CommandKind::RunAgent && c.state == CommandState::Succeeded
                && validation_blocked(ticket))))
}

pub fn validation_blocked(ticket: &Ticket) -> bool {
    ticket.status == TicketState::Blocked && ticket.routing_note == "Reviewer: Validierung blockiert"
}

pub fn generic_question_title(title: &str) -> bool {
    matches!(
        title.trim().to_ascii_lowercase().as_str(),
        "questions" | "question" | "fragen" | "frage"
    )
}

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
        QuestionState::Unknown => crate::tr!("Zustellung ungeklärt"),
    }
}

pub(crate) fn command_waits_for_answer(s: &Snapshot, c: &RunnerCommand) -> bool {
    waits_for_answer(s, c, !c.agent_spec.as_ref().is_some_and(|spec| spec.discussion))
}

fn waits_for_answer(s: &Snapshot, c: &RunnerCommand, use_phase_hint: bool) -> bool {
    if c.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::Finalizing) {
        return false;
    }
    let questions = || s.questions.iter().filter(|q| q.command_id == c.id);
    questions().any(|q| needs_answer(q) && inbox_question(q))
        || (use_phase_hint && c.state == CommandState::Accepted && questions().next().is_none()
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
            TerminationState::Unknown => crate::tr!("Beendigung ungeklärt"),
        };
    }
    if let Some(v) = s.controls.iter().find(|v| v.stream_id == c.stream_id) {
        match v.state {
            PauseState::HeldBeforeExecution
            | PauseState::Frozen => return crate::tr!("Pausiert"),
            PauseState::Requested => return crate::tr!("Pause angefordert – wartet auf Runner"),
            PauseState::InterruptUnverified | PauseState::SessionInterrupted => return crate::tr!("Stopp nicht nachgewiesen – Runner-Verbindung prüfen"),
            PauseState::ResumeRequested => return crate::tr!("Fortsetzung angefordert"),
            PauseState::Released => {}
        }
    }
    if waits_for_answer(s, c, use_phase_hint) {
        return crate::tr!("Braucht Antwort");
    }
    if c.state == CommandState::Accepted
        && c.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::WaitingInput)
    {
        let questions = || s.questions.iter().filter(|q| q.command_id == c.id);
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

pub fn working_session_command(s: &Snapshot, root: CommandId, selected: Option<CommandId>) -> Option<CommandId> {
    let latest = s.commands.iter().rev().find(|c| c.kind == CommandKind::RunAgent
        && c.session_root() == root && selected.is_none_or(|id| id == c.id));
    latest.filter(|c| {
        c.state == CommandState::Accepted
            && c.agent_progress.as_ref().is_some_and(|p| matches!(p.phase, AgentPhase::Starting | AgentPhase::Running | AgentPhase::Finalizing))
            && [crate::tr!("Wird gestartet"), crate::tr!("In Bearbeitung"), crate::tr!("Wird abgeschlossen")].contains(&session_status(s, c))
    }).map(|c| c.id)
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
    if page == Page::Sessions {
        let mut commands = sessions(s, project, false);
        commands.extend(sessions(s, project, true));
        commands.extend(sessions_for_page(s, project, Page::Merger)
            .into_iter().filter(|c| c.kind == CommandKind::RunAgent));
        commands.sort_by_key(|c| std::cmp::Reverse((c.created_unix_ms, c.id)));
        let mut seen = std::collections::BTreeSet::new();
        commands.retain(|c| seen.insert(c.session_root()));
        return commands;
    }
    if page == Page::ProjectActivity {
        let mut commands = sessions_for_page(s, project, Page::Supervisor);
        commands.extend(sessions_for_page(s, project, Page::Memorizer));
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
        Some(MERGER_ROLE) => "Merger",
        Some(APPROVED_PUBLICATION_ROLE) => "Git Merge",
        Some("supervisor") => "Supervisor",
        Some("memorizer" | "orchestrator-memory") => "Memorizer",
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
    intent_runs(s, t).into_iter().filter(|c| intent_run_stage(c) == stage)
        .map(RunnerCommand::session_root).filter(|root| seen.insert(*root))
        .position(|root| root == run.session_root()).map(|index| index + 1)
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
        if matches!(role, "Merger" | "Git Merge") && publication_was_confirmed(result) {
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
        selected == Some(t.id) || (!t.draft && (
            (t.requested_session == Some(root) && t.execution_command.is_none() && Some(t.project_id) == project)
            || runs.iter().any(|(id, stream)| stream.project_id == t.project_id
                && (t.execution_command == Some(*id) || executions.get(&t.id) == Some(id)
                    || (t.execution_command.is_none() && *id == root && stream.ticket_ids.contains(&t.id))))
        ))
    }).collect();
    intents.sort_by_key(|t| std::cmp::Reverse((t.created_unix_ms, t.id)));
    intents
}

/// Only the live execution can override its Intent's status with a question state.
pub fn session_active_intent(s: &Snapshot, root: CommandId) -> Option<(TicketId, Option<&'static str>)> {
    let command = viewed_execution(s, root, None).filter(|c| !session_closed(s, c))?;
    let ticket = s.tickets.iter().filter(|t| t.execution_command == Some(command.id))
        .max_by_key(|t| (t.created_unix_ms, t.id)).or_else(|| session_last_task(s, command))?;
    let question = (command.state == CommandState::Accepted).then(|| session_status(s, command))
        .filter(|status| [crate::tr!("Braucht Antwort"), question_status(QuestionState::AnswerQueued),
            question_status(QuestionState::Unknown)].contains(status));
    Some((ticket.id, question))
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

pub struct QuestionTaskGroup<'a> {
    pub command: &'a RunnerCommand,
    pub questions: Vec<Question>,
    pub task: String,
    pub ticket_key: String,
}

pub fn question_task_groups(s: &Snapshot, project: ProjectId, archived: bool) -> Vec<QuestionTaskGroup<'_>> {
    let mut groups: Vec<QuestionTaskGroup<'_>> = Vec::new();
    for q in &s.questions {
        let Some(command) = s.commands.iter().find(|c| c.id == q.command_id
            && command_project(s, c) == Some(project)
            && !c.agent_spec.as_ref().is_some_and(|spec| spec.discussion)) else { continue };
        if let Some(group) = groups.iter_mut().find(|group| group.command.id == command.id) {
            group.questions.push(q.clone());
        } else {
            let ticket=s.tickets.iter().find(|t| t.execution_command == Some(command.id));
            let task = ticket
                .map(|t| task_preview_source(s, t).to_string())
                .filter(|text| !text.trim().is_empty())
                .or_else(|| command.agent_spec.as_ref().map(|spec| spec.prompt.clone()))
                .unwrap_or_else(|| session_title(s, command));
            groups.push(QuestionTaskGroup {command,questions:vec![q.clone()],task,
                ticket_key:ticket.map_or_else(String::new,|ticket|ticket.key.clone())});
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
        Page::Orchestrator if command.state == CommandState::Failed => {
            manually_archived.contains(&command.id)
                || now_ms >= orchestrator_failure_archive_at(s, command)
        }
        Page::Orchestrator if command.kind == CommandKind::PrepareWorkspace => false,
        _ => controller_archived(s, command),
    }
}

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
                    && matches!(t.status, TicketState::InProgress | TicketState::Validating | TicketState::ReworkQueued | TicketState::Blocked)
                    && !matches!(t.routing_note.as_str(), INTEGRATION_RETRY_NOTE | factory_protocol::DISCUSSION_OPEN_NOTE))))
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
        assert!(Page::Notifications.global());
        assert!(!Page::Questions.global());
        assert_eq!(Page::Tasks.title(), "Intents");
        assert!(!timestamp(0).is_empty());
    }
}
