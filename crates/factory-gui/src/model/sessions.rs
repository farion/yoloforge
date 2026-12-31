use super::*;

pub fn sessions(s: &Snapshot, project: ProjectId, controller: bool) -> Vec<RunnerCommand> {
    let mut latest = BTreeMap::new();
    for c in &s.commands {
        if c.kind != CommandKind::RunAgent
            || is_direct(c)
            || is_merger(c)
            || command_project(s, c) != Some(project)
        {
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
    command
        .agent_spec
        .as_ref()
        .is_some_and(|a| factory_protocol::directs::is_manual_role(&a.role))
}

pub fn is_merger(command: &RunnerCommand) -> bool {
    command
        .agent_spec
        .as_ref()
        .is_some_and(|a| a.role == MERGER_ROLE)
}

pub(crate) fn merger_pending_status(s: &Snapshot, c: &RunnerCommand) -> Option<&'static str> {
    if !is_merger(c) || c.state != CommandState::Pending {
        return None;
    }
    let git = direct_merge_source(c).is_some();
    Some(match s.runners.iter().find(|r| r.id == c.runner_id) {
        Some(r) if r.connection == ConnectionState::Online => {
            if is_merger_recovery(c)
                && !r
                    .capabilities
                    .iter()
                    .any(|capability| capability == MERGER_RECOVERY_CAPABILITY)
            {
                crate::tr!("Merger-Wiederaufnahme braucht einen neueren Runner")
            } else if r
                .capabilities
                .iter()
                .any(|capability| capability == MERGER_CAPABILITY)
            {
                if git {
                    crate::tr!("Git Merge eingereiht")
                } else {
                    crate::tr!("Merger eingereiht")
                }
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
    is_merger(c)
        .then(|| s.tickets.iter().find(|t| t.execution_command == Some(c.id)))
        .flatten()
}

pub(crate) fn session_role_page(c: &RunnerCommand) -> Page {
    if is_merger(c) {
        return Page::Merger;
    }
    match c
        .agent_spec
        .as_ref()
        .filter(|a| a.read_only)
        .map(|a| a.role.as_str())
    {
        Some("supervisor") => Page::Supervisor,
        Some("reviewer") => Page::Reviewer,
        Some("memorizer" | "orchestrator-memory") => Page::Memorizer,
        Some(_) => Page::Orchestrator,
        None => Page::Sessions,
    }
}

pub fn sessions_for_page(s: &Snapshot, project: ProjectId, page: Page) -> Vec<RunnerCommand> {
    if page == Page::Sessions {
        return Vec::new();
    }
    if page == Page::ProjectActivity {
        let mut commands = sessions_for_page(s, project, Page::Supervisor);
        commands.extend(sessions_for_page(s, project, Page::Memorizer));
        commands.extend(
            sessions_for_page(s, project, Page::Orchestrator)
                .into_iter()
                .filter(|command| command.kind == CommandKind::RunAgent),
        );
        commands.sort_by_key(|c| std::cmp::Reverse((c.created_unix_ms, c.id)));
        return commands;
    }
    if page == Page::Merger {
        return s
            .commands
            .iter()
            .rev()
            .filter(|c| is_merger(c) && command_project(s, c) == Some(project))
            .cloned()
            .collect();
    }
    let mut commands: Vec<_> = sessions(s, project, true)
        .into_iter()
        .filter(|c| session_role_page(c) == page)
        .collect();
    if page == Page::Orchestrator {
        commands.extend(
            s.commands
                .iter()
                .filter(|c| {
                    c.kind == CommandKind::PrepareWorkspace
                        && matches!(
                            c.state,
                            CommandState::Pending | CommandState::Accepted | CommandState::Failed
                        )
                        && s.streams.iter().any(|w| {
                            w.id == c.stream_id
                                && w.project_id == project
                                && w.goal == "Orchestrator"
                        })
                })
                .cloned(),
        );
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

pub(crate) fn intent_stage_attempt(
    s: &Snapshot,
    t: &Ticket,
    run: &RunnerCommand,
    stage: &str,
) -> Option<usize> {
    if intent_run_stage(run) != stage {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let key = |command: &RunnerCommand| {
        if stage == "Integrator" {
            command.id
        } else {
            command.session_root()
        }
    };
    intent_runs(s, t)
        .into_iter()
        .filter(|c| intent_run_stage(c) == stage)
        .map(key)
        .filter(|root| seen.insert(*root))
        .position(|root| root == key(run))
        .map(|index| index + 1)
}

pub(crate) fn intent_merge_receipt(command: &RunnerCommand) -> Option<&CommandOutput> {
    let result = command.result.as_ref()?;
    (matches!(intent_run_role(command), "Integrator" | "Git Merge")
        && command.state == CommandState::Succeeded
        && !command_publication_blocked(command)
        && matches!(result, CommandOutput::Agent { agent }
            if agent.phase == AgentPhase::Succeeded && publication_was_confirmed(&agent.summary)))
    .then_some(result)
}

pub(crate) fn intent_run_summary(
    command: &RunnerCommand,
    entry: Option<&TaskHistoryEntry>,
) -> (String, Option<TaskHistoryLevel>) {
    use TaskHistoryLevel::*;
    let status = || (command_status(command).into(), None);
    if is_implementer(command) && command_publication_blocked(command) {
        return (
            crate::tr!("Arbeitsstand erhalten · Git-Schritt nicht abgeschlossen").into(),
            Some(Warning),
        );
    }
    if is_implementer(command)
        && matches!(&command.result, Some(CommandOutput::Agent { agent })
        if agent.summary.lines().next() == Some(PUBLICATION_PREPARED_PREFIX))
    {
        return (
            crate::tr!("Review-Snapshot gesichert").into(),
            Some(Success),
        );
    }
    if command_publication_blocked(command) || command_publication_unconfirmed(command) {
        return status();
    }
    if intent_merge_receipt(command).is_some() {
        return (
            crate::tr!("Merge erfolgreich durchgeführt.").into(),
            Some(Success),
        );
    }
    let role = intent_run_role(command);
    let result = match &command.result {
        Some(CommandOutput::Agent { agent })
            if command.state == CommandState::Succeeded && agent.phase == AgentPhase::Succeeded =>
        {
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
                            value[*field]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                        })
                    })
                    .unwrap_or_else(|| crate::tr!("Branch-Wissen gespeichert.").into());
                (observation, Some(Success))
            }
            "Memorizer-Auswertung abgeschlossen" => {
                (crate::tr!("Auswertung abgeschlossen.").into(), Some(Info))
            }
            "Memorizer prüft den abgeschlossenen Lauf" => {
                (crate::tr!("Prüft den Lauf.").into(), Some(Info))
            }
            _ => status(),
        };
    }
    if let Some(result) = result {
        if role == "Implementer" {
            let detail = result
                .split_once("\nAgentenergebnis:\n")
                .map(|(_, text)| text.trim())
                .unwrap_or(result);
            if !detail.is_empty() && !detail.starts_with("[yoloforge:") {
                return (detail.into(), Some(Success));
            }
        }
    }
    if let Some(entry) = entry {
        let summary = match (role, entry.message.as_str()) {
            ("Supervisor", "Supervisor-Auswertung abgeschlossen") => {
                crate::tr!("Auswertung abgeschlossen.")
            }
            ("Supervisor", "Supervisor prüft die Session") => crate::tr!("Prüft den Lauf."),
            ("Reviewer", "Reviewer hat die Erfüllung anhand des Textes bestätigt") => {
                crate::tr!("Ergebnis per Textprüfung bestätigt.")
            }
            ("Reviewer", "Reviewer hat Nacharbeit mit Vorrang eingereiht") => {
                crate::tr!("Nacharbeit eingereiht.")
            }
            ("Reviewer", "Reviewer konnte die Erfüllung anhand des Textes nicht beurteilen") => {
                crate::tr!("Ergebnis nicht beurteilbar.")
            }
            ("Reviewer", "Reviewer konnte kein gültiges Urteil abgeben") => {
                crate::tr!("Kein gültiges Urteil.")
            }
            ("Reviewer", "Limit für automatische Nacharbeit erreicht") => {
                crate::tr!("Limit für automatische Nacharbeit erreicht")
            }
            _ => return status(),
        };
        return (summary.into(), Some(entry.level));
    }
    status()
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
        || matches!(
            command.state,
            CommandState::Succeeded | CommandState::Failed
        )
}

pub fn orchestrator_failure_archive_at(s: &Snapshot, command: &RunnerCommand) -> u64 {
    // Older servers provide activity for agent runs, but no timestamp for preparation failures.
    s.command_failed_unix_ms
        .get(&command.id)
        .copied()
        .or_else(|| {
            s.session_activity_unix_ms
                .get(&command.session_id())
                .copied()
        })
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
    let page = if page == Page::Sessions {
        session_role_page(command)
    } else {
        page
    };
    match page {
        Page::Sessions => session_closed(s, command),
        Page::Orchestrator
            if command.state == CommandState::Failed
                && !command
                    .agent_spec
                    .as_ref()
                    .is_some_and(|spec| spec.read_only) =>
        {
            manually_archived.contains(&command.id)
                || now_ms >= orchestrator_failure_archive_at(s, command)
        }
        Page::Orchestrator if command.kind == CommandKind::PrepareWorkspace => false,
        _ => controller_archived(s, command),
    }
}

/// A normal closure retires scheduling but can be reopened by a user prompt.
/// An explicitly terminated runtime must not be restarted through this editor.
pub fn can_prompt_session(s: &Snapshot, project: ProjectId, root: CommandId) -> bool {
    !s.draft_resets.iter().any(|reset| reset.root_id == root)
        && !s.session_closures.iter().any(|closure| {
            closure.root_command_id == root && closure.reason == DISCARDED_SESSION_REASON
        })
        && s.commands.iter().any(|c| {
            c.kind == CommandKind::RunAgent
                && !is_direct(c)
                && !is_merger(c)
                && c.session_root() == root
                && command_project(s, c) == Some(project)
                && !session_requires_new_worktree(s, root)
                && c.agent_spec.as_ref().is_some_and(|agent| !agent.read_only)
        })
        && !s.runtime_terminations.iter().any(|termination| {
            s.commands
                .iter()
                .any(|c| c.id == termination.command_id && c.session_root() == root)
        })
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
    s.commands
        .iter()
        .find(|c| c.id == root)
        .is_some_and(|source| {
            s.commands.iter().any(|c| {
                c.stream_id == source.stream_id
                    && is_merger(c)
                    && (retired_worktree_after_publication(c)
                        || c.agent_spec
                            .as_ref()
                            .is_some_and(|spec| !spec.prompt.starts_with(DIRECT_MERGE_PREFIX)))
            })
        })
}

pub fn session_title(s: &Snapshot, c: &RunnerCommand) -> String {
    if c.agent_spec
        .as_ref()
        .is_some_and(|spec| spec.role == factory_protocol::releases::AGENT_ROLE)
    {
        return crate::tr!("Projekt-Engineer").into();
    }
    if let Some(ticket) = merger_ticket(s, c) {
        return task_summary(s, ticket);
    }
    if c.kind == CommandKind::PrepareWorkspace {
        return crate::tr!("Orchestrator-Vorbereitung").into();
    }
    if let Some(ticket) = c
        .agent_spec
        .as_ref()
        .and_then(|a| a.review_of)
        .and_then(|id| s.tickets.iter().find(|t| t.id == id))
    {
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
                    "orchestrator-question" => {
                        Some(crate::tr!("Orchestrator-Rückfragenauswertung"))
                    }
                    "memorizer" | "orchestrator-memory" => {
                        Some(crate::tr!("Memorizer-Wissensauswertung"))
                    }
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

impl<'a> SessionListIndex<'a> {
    pub(crate) fn new(s: &'a Snapshot) -> Self {
        let mut index = Self {
            commands: HashMap::with_capacity(s.commands.len()),
            created: HashMap::new(),
            changed: HashMap::new(),
            tickets: HashMap::with_capacity(s.tickets.len()),
            assigned: HashMap::new(),
            unassigned: HashMap::new(),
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
            if let Some(command) = ticket
                .execution_command
                .and_then(|id| index.commands.get(&id))
            {
                let root = command.session_root();
                let changed = index.changed.entry(root).or_default();
                *changed = (*changed).max(ticket.updated_unix_ms);
                let key = (command.created_unix_ms, ticket.created_unix_ms, position);
                let latest = index.assigned.entry(root).or_insert((ticket, key));
                if key > latest.1 {
                    *latest = (ticket, key);
                }
            }
        }
        for stream in &s.streams {
            for id in &stream.ticket_ids {
                if let Some(&(position, ticket)) = index
                    .tickets
                    .get(id)
                    .filter(|(_, ticket)| ticket.execution_command.is_none())
                {
                    let latest = index
                        .unassigned
                        .entry(stream.id)
                        .or_insert((ticket, position));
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
        self.created
            .get(&root)
            .copied()
            .unwrap_or(command.created_unix_ms)
            .max(self.changed.get(&root).copied().unwrap_or(0))
    }

    pub(crate) fn direct_activity(&self, direct: &factory_protocol::directs::Direct) -> u64 {
        direct
            .root_command_id
            .and_then(|id| self.commands.get(&id))
            .map(|command| self.activity(command))
            .unwrap_or(direct.created_unix_ms)
    }

    pub(crate) fn last_task(&self, command: &RunnerCommand) -> Option<&'a Ticket> {
        if let Some(id) = command.agent_spec.as_ref().and_then(|spec| spec.review_of) {
            return self.tickets.get(&id).map(|(_, ticket)| *ticket);
        }
        let assigned = self.assigned.get(&command.session_root()).copied();
        let unassigned = self
            .unassigned
            .get(&command.stream_id)
            .map(|&(ticket, position)| {
                (
                    ticket,
                    (command.created_unix_ms, ticket.created_unix_ms, position),
                )
            });
        assigned
            .into_iter()
            .chain(unassigned)
            .max_by_key(|(_, key)| *key)
            .map(|(ticket, _)| ticket)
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
