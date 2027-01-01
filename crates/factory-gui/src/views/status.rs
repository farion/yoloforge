use super::*;

pub(super) fn indexed_navigation_badges(
    n: &factory_protocol::desktop_reads::NavigationCounts,
    page: Page,
) -> (Vec<(usize, egui::Color32)>, String) {
    let rows = match page {
        Page::Tasks => vec![(n.drafts, MUTED, TaskBucket::Draft.title())],
        Page::ProjectActivity => vec![(
            n.working_agents.unwrap_or(n.activity_working),
            BLUE,
            crate::tr!("Arbeitende Agenten"),
        )],
        _ => vec![],
    };
    let hint = rows
        .iter()
        .filter(|(count, _, _)| *count > 0)
        .map(|(count, _, title)| format!("{count} × {title}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut badges = Vec::new();
    for (count, color, _) in rows.into_iter().filter(|(count, _, _)| *count > 0) {
        if let Some((n, _)) = badges.iter_mut().find(|(_, c)| *c == color) {
            *n += count;
        } else {
            badges.push((count, color));
        }
    }
    (badges, hint)
}

pub(super) fn project_navigation_badges_with_archive(
    s: &Snapshot,
    project: ProjectId,
    page: Page,
    manually_archived: &std::collections::BTreeSet<CommandId>,
    archived_intents: &std::collections::BTreeSet<TicketId>,
) -> (Vec<(usize, egui::Color32)>, String) {
    let now = crate::overview::now_ms();
    let mut badges = [GREEN, BLUE, AMBER, crate::app::PURPLE, RED, MUTED].map(|color| (0, color));
    let mut statuses = BTreeMap::new();
    let mut count = |(status, color)| {
        if let Some((n, _)) = badges
            .iter_mut()
            .find(|(_, badge_color)| *badge_color == color)
        {
            *n += 1;
        }
        *statuses.entry(status).or_insert(0) += 1;
    };
    match page {
        Page::Tasks => s
            .tickets
            .iter()
            .filter(|t| t.project_id == project && !archived_intents.contains(&t.id))
            .filter(|t| task_bucket(s, t) == TaskBucket::Draft)
            .for_each(|_| count((TaskBucket::Draft.title(), MUTED))),
        Page::ProjectActivity
        | Page::Orchestrator
        | Page::Supervisor
        | Page::Reviewer
        | Page::Memorizer
        | Page::Merger => {
            sessions_for_page(s, project, page)
                .iter()
                .filter(|c| !session_archived_for_page(s, c, page, now, manually_archived))
                .map(|c| session_list_pill(s, page, c, None))
                .filter(|(_, color)| page != Page::ProjectActivity || *color == BLUE)
                .for_each(&mut count);
        }
        _ => {}
    }
    let hint = statuses
        .into_iter()
        .map(|(status, n)| format!("{n} × {status}"))
        .collect::<Vec<_>>()
        .join("\n");
    (badges.into_iter().filter(|(n, _)| *n > 0).collect(), hint)
}

pub(super) fn session_query_role(page: Page) -> &'static str {
    match page {
        Page::Sessions => "directs",
        Page::ProjectActivity => "activity",
        Page::Orchestrator => "orchestrator",
        Page::Reviewer => "reviewer",
        Page::Supervisor => "supervisor",
        Page::Memorizer => "memorizer",
        Page::Merger => "merger",
        _ => "",
    }
}

pub(crate) fn project_activity_pill(c: &RunnerCommand) -> (&'static str, egui::Color32) {
    match c.state {
        CommandState::Pending => (crate::tr!("Wartet auf Start"), AMBER),
        CommandState::Succeeded => (crate::tr!("Abgeschlossen"), GREEN),
        CommandState::Failed
            if c.agent_progress
                .as_ref()
                .is_some_and(|p| p.phase == AgentPhase::Interrupted) =>
        {
            (crate::tr!("Abgebrochen"), MUTED)
        }
        CommandState::Failed => (crate::tr!("Fehlgeschlagen"), MUTED),
        CommandState::Accepted => match c.agent_progress.as_ref().map(|p| p.phase) {
            Some(
                AgentPhase::Unknown
                | AgentPhase::Interrupted
                | AgentPhase::Failed
                | AgentPhase::WaitingInput,
            ) => (crate::tr!("Automatische Wiederherstellung"), AMBER),
            Some(AgentPhase::Starting) => (crate::tr!("Wird gestartet"), BLUE),
            Some(AgentPhase::Finalizing | AgentPhase::Succeeded) => {
                (crate::tr!("Wird abgeschlossen"), BLUE)
            }
            None => (crate::tr!("Wartet auf Runner-Rückmeldung"), AMBER),
            _ => (crate::tr!("In Bearbeitung"), BLUE),
        },
    }
}

pub(super) fn session_list_pill(
    s: &Snapshot,
    page: Page,
    c: &RunnerCommand,
    last_task: Option<&Ticket>,
) -> (&'static str, egui::Color32) {
    let page = if page == Page::Sessions {
        session_role_page(c)
    } else {
        page
    };
    if matches!(
        page,
        Page::ProjectActivity | Page::Orchestrator | Page::Supervisor | Page::Memorizer
    ) {
        return project_activity_pill(c);
    }
    if page == Page::Sessions && !session_closed(s, c) {
        if let Some(ticket) = last_task {
            let status = task_display_status(s, ticket);
            return (status, intent_display_color(s, ticket));
        }
    }
    if let Some(status) = merger_pending_status(s, c) {
        return (status, pill_status_color(status));
    }
    if page == Page::Merger && command_publication_blocked(c) {
        return (crate::tr!("Übernahme blockiert"), RED);
    }
    let phase = c.agent_progress.as_ref().map(|p| p.phase);
    if (page != Page::Sessions && c.state == CommandState::Failed)
        || (page == Page::Sessions
            && !session_closed(s, c)
            && (phase == Some(AgentPhase::Failed)
                || c.state == CommandState::Failed && phase != Some(AgentPhase::Interrupted)))
    {
        return (crate::tr!("Fehlgeschlagen"), RED);
    }
    let status = session_row_status(s, c);
    let color = if status == "Working" {
        BLUE
    } else {
        pill_status_color(status)
    };
    (status, color)
}

pub(super) fn analysis_gear_angle(ui: &egui::Ui, animate: bool) -> f32 {
    design::gear_angle(ui, animate)
}

pub(super) fn intent_status_badge(
    ui: &mut egui::Ui,
    snapshot: &Snapshot,
    ticket: &Ticket,
    animate: bool,
) {
    let (label, color) = intent_presentation(snapshot, ticket);
    let offline = crate::runner_status::Offline::intent(snapshot, ticket);
    ui.scope(|ui| design::runner_badge(ui, label.into_owned(), color, animate, offline))
        .response
        .on_hover_ui(|ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(crate::model::intent_status_description(snapshot, ticket))
                        .color(offline.color(color)),
                )
                .wrap(),
            );
        });
}

pub(crate) fn intent_display_color(snapshot: &Snapshot, ticket: &Ticket) -> egui::Color32 {
    let state = if crate::model::intent_waiting_runner(snapshot, ticket).is_some() {
        TicketState::WaitingRunner
    } else {
        ticket.status
    };
    intent_wait_color(state, ticket.state_changed_unix_ms)
}

pub(crate) fn intent_presentation(
    snapshot: &Snapshot,
    ticket: &Ticket,
) -> (std::borrow::Cow<'static, str>, egui::Color32) {
    (
        crate::overview::intent_status_label(snapshot, ticket),
        intent_display_color(snapshot, ticket),
    )
}

pub(crate) fn intent_pill_color(state: TicketState) -> egui::Color32 {
    match state.pill_status() {
        "ready" => GREEN,
        "working" => BLUE,
        "technical" if state.wait_yellow_after_ms().is_none() => BLUE,
        "technical" => AMBER,
        "user" => crate::app::PURPLE,
        "error" => RED,
        "inactive" => MUTED,
        status => unreachable!("Invalid pill status: {status}"),
    }
}

pub(crate) fn intent_wait_color(state: TicketState, since: u64) -> egui::Color32 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    if state.presentation_status(since, now) == "waiting" {
        BLUE
    } else {
        intent_pill_color(state)
    }
}

/// Status pills are independent of log levels and native OpenCode content.

pub(crate) fn pill_status_color(status: &str) -> egui::Color32 {
    if let Some(state) = TicketState::ALL
        .iter()
        .find(|state| state.label_de() == status || state.label_en() == status)
    {
        return intent_pill_color(*state);
    }
    if [
        crate::tr!("Runner offline"),
        crate::tr!("Abgebrochen"),
        crate::tr!("Archiviert"),
        crate::tr!("Entwurf"),
        crate::tr!("Geschlossen"),
        crate::tr!("Session geschlossen"),
        crate::tr!("Runtime beendet"),
        crate::tr!("Projekt pausiert"),
        crate::tr!("Verteilung pausiert"),
    ]
    .contains(&status)
    {
        MUTED
    } else if [
        crate::tr!("Fehlgeschlagen"),
        crate::tr!("Git Merge fehlgeschlagen"),
        crate::tr!("Blockiert"),
        crate::tr!("Übernahme blockiert"),
        crate::tr!("Abgelehnt"),
        crate::tr!("OpenCode-Modell prüfen"),
        crate::tr!("Runner unterstützt Merger nicht"),
        crate::tr!("Runner unterstützt Git Merge nicht"),
        crate::tr!("Merger-Wiederaufnahme braucht einen neueren Runner"),
    ]
    .contains(&status)
    {
        RED
    } else if [
        crate::tr!("Wartend"),
        crate::tr!("Eingereiht"),
        crate::tr!("Wartet auf Wiederholung"),
        crate::tr!("Orchestrator wartet"),
        crate::tr!("Wartet auf Runner"),
        crate::tr!("Wartet auf Session"),
        crate::tr!("Warten auf Session"),
        crate::tr!("Wartet auf Start"),
        crate::tr!("Wartet auf OpenCode"),
        crate::tr!("Antwort gespeichert – wartet auf OpenCode"),
        crate::tr!("Merger eingereiht"),
        crate::tr!("Git Merge eingereiht"),
        crate::tr!("Merger wartet auf Runner"),
        crate::tr!("Git Merge wartet auf Runner"),
        crate::tr!("Warten auf Merger"),
        crate::tr!("Wartet auf Ausführungsumgebung"),
    ]
    .contains(&status)
    {
        AMBER
    } else if [
        crate::tr!("Offen"),
        crate::tr!("Braucht Antwort"),
        crate::tr!("Wartet auf Eingabe"),
        crate::tr!("Eingabe nötig"),
        crate::tr!("Antwort erforderlich"),
        crate::tr!("Unbeantwortet"),
        crate::tr!("Teilweise beantwortet"),
        crate::tr!("Diskussion: Antwort benötigt"),
        crate::tr!("Diskussion: Entscheidung benötigt"),
        crate::tr!("Diskussion: Umsetzung einreihen"),
        crate::tr!("Warten auf Abnahme"),
    ]
    .contains(&status)
    {
        crate::app::PURPLE
    } else if [
        crate::tr!("Bereit"),
        crate::tr!("Fertig"),
        crate::tr!("Abgeschlossen"),
        crate::tr!("Beantwortet"),
        crate::tr!("Synchron"),
        crate::tr!("Verbunden"),
    ]
    .contains(&status)
    {
        GREEN
    } else {
        BLUE
    }
}

pub(crate) fn status_color(status: &str) -> egui::Color32 {
    if [
        crate::tr!("Braucht Antwort"),
        crate::tr!("Diskussion: Antwort benötigt"),
        crate::tr!("Diskussion: Entscheidung benötigt"),
        crate::tr!("Diskussion: Umsetzung einreihen"),
        crate::tr!("Offen"),
        crate::tr!("Antwort erforderlich"),
        crate::tr!("Antwort abgelehnt · erneut prüfen"),
        crate::tr!("Eingabe nötig"),
        crate::tr!("Wartet auf Eingabe"),
        crate::tr!("Unbeantwortet"),
        crate::tr!("Teilweise beantwortet"),
        crate::tr!("Warten auf Abnahme"),
    ]
    .contains(&status)
    {
        return crate::app::PURPLE;
    }
    if [
        crate::tr!("Wartend"),
        crate::tr!("Wartet auf Runner"),
        crate::tr!("Wartet auf Session"),
        crate::tr!("Wartet auf Start"),
        crate::tr!("Merger wartet auf Runner"),
        crate::tr!("Git Merge wartet auf Runner"),
        crate::tr!("Warten auf Session"),
        crate::tr!("Eingereiht"),
        crate::tr!("Antwort gespeichert – wartet auf OpenCode"),
        crate::tr!("Merger eingereiht"),
        crate::tr!("Git Merge eingereiht"),
        crate::tr!("Warten auf Merger"),
    ]
    .contains(&status)
    {
        return AMBER;
    }
    if [
        crate::tr!("Fehlgeschlagen"),
        crate::tr!("Git Merge fehlgeschlagen"),
        crate::tr!("Abgebrochen"),
        crate::tr!("Übernahme blockiert"),
    ]
    .contains(&status)
    {
        RED
    } else if [
        crate::tr!("Blockiert"),
        crate::tr!("Factory prüft den OpenCode-Lauf"),
        crate::tr!("Wartet auf OpenCode"),
        crate::tr!("OpenCode-Modell prüfen"),
        crate::tr!("Wartet auf Ausführungsumgebung"),
        crate::tr!("Runner offline"),
        crate::tr!("Orchestrator · Runner offline"),
        crate::tr!("Unterbrochen"),
        crate::tr!("Pause angefordert – wartet auf Runner"),
        crate::tr!("Abgelehnt"),
        crate::tr!("Wartet auf Wiederholung"),
        crate::tr!("Orchestrator wartet"),
        crate::tr!("Merger-Wiederaufnahme braucht einen neueren Runner"),
        crate::tr!("Runner unterstützt Merger nicht"),
        crate::tr!("Runner unterstützt Git Merge nicht"),
        crate::tr!("Projekt pausiert"),
        crate::tr!("Verteilung pausiert"),
    ]
    .contains(&status)
    {
        AMBER
    } else if [
        crate::tr!("In Bearbeitung"),
        crate::tr!("Wird gestartet"),
        crate::tr!("Abgeschlossen"),
        crate::tr!("Fertig"),
    ]
    .contains(&status)
    {
        GREEN
    } else if [
        crate::tr!("Wird vorbereitet"),
        crate::tr!("Orchestrator prüft"),
        crate::tr!("Wird abgeschlossen"),
        crate::tr!("Wird fortgesetzt"),
        crate::tr!("In Validierung"),
        crate::tr!("Review"),
        crate::tr!("Dispatching"),
        crate::tr!("Initialisiere OpenCode"),
        crate::tr!("Implementieren"),
        crate::tr!("Mergen"),
        crate::tr!("Git Merge läuft"),
    ]
    .contains(&status)
    {
        BLUE
    } else {
        MUTED
    }
}
