//! Status for open tabs, independent of the currently displayed transcript.
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use factory_core::{BootId, CommandId, CommandKind, CommandState, RunnerCommand, Ticket};
use factory_protocol::desktop_reads::{
    TabSessionStatus, TabStatus, TabStatusTarget, TAB_STATUS_CAPABILITY,
};

use crate::{
    app::{App, AMBER, BLUE, GREEN, MUTED, PURPLE, RED},
    design::SessionTabStatus,
    model::server_supports,
};

#[derive(Default)]
pub(crate) struct Read {
    server: Option<(u64, BootId)>,
    tabs: Vec<TabStatusTarget>,
    request: u64,
    loading: bool,
    dirty: bool,
    retry_after: Option<Instant>,
    event_window: Option<Instant>,
    statuses: BTreeMap<TabStatusTarget, TabStatus>,
}

fn server(app: &App) -> Option<(u64, BootId)> {
    let snapshot = app.snapshot.as_deref()?;
    server_supports(snapshot, TAB_STATUS_CAPABILITY)
        .then_some((app.backend.generation, snapshot.boot_id))
}

pub(crate) fn current_run<'a>(
    snapshot: &'a factory_protocol::Snapshot,
    ticket: &Ticket,
) -> Option<&'a RunnerCommand> {
    let assigned = ticket
        .execution_command
        .or_else(|| snapshot.intent_routing_commands.get(&ticket.id).copied());
    if assigned.is_some_and(|id| !snapshot.commands.iter().any(|command| command.id == id)) {
        return None;
    }
    let mut run = crate::model::current_intent_run(snapshot, ticket)?;
    // A completed Orchestrator is history once an execution has been assigned.
    if Some(&run.id) == snapshot.intent_routing_commands.get(&ticket.id)
        && crate::model::intent_run_role(run) == "Orchestrator"
        && !matches!(run.state, CommandState::Pending | CommandState::Accepted)
    {
        if let Some(execution) = snapshot
            .commands
            .iter()
            .find(|c| Some(c.id) == ticket.execution_command && c.kind == CommandKind::RunAgent)
        {
            run = execution;
        }
    }
    snapshot
        .commands
        .iter()
        .filter(|c| c.kind == run.kind && c.session_root() == run.session_root())
        .max_by_key(|c| (c.created_unix_ms, c.id))
}

fn target(
    _app: &App,
    tab: &crate::app::SessionTab,
    _server: Option<(u64, BootId)>,
) -> TabStatusTarget {
    // Stable logical identities only. The server resolves the assigned command
    // from persisted data, never from whichever phase/view was just loaded.
    let root = tab
        .direct_id
        .unwrap_or_else(|| tab.intent.map_or(tab.root, |intent| CommandId(intent.0)));
    TabStatusTarget {
        project: tab.project,
        root,
        intent: tab.intent,
    }
}

pub(crate) fn poll(app: &mut App, ctx: &egui::Context) {
    let server = server(app);
    let mut tabs = app
        .tabs
        .iter()
        .map(|tab| target(app, tab, server))
        .collect::<Vec<_>>();
    tabs.sort_unstable();
    tabs.dedup();
    let read = &mut app.tab_activity;
    if read.server != server || read.tabs != tabs {
        if read.server != server {
            read.statuses.clear();
        }
        read.statuses
            .retain(|tab, _| tabs.binary_search(tab).is_ok());
        read.server = server;
        read.tabs = tabs;
        read.request = read.request.wrapping_add(1);
        read.loading = false;
        read.dirty = true;
        read.retry_after = None;
        read.event_window = None;
    }
    let now = crate::overview::now_ms();
    for status in read.statuses.values() {
        if let Some(deadline) = status
            .intent_status
            .and_then(|state| state.wait_yellow_after_ms())
            .and_then(|delay| status.intent_state_changed_unix_ms.checked_add(delay))
            .filter(|deadline| *deadline > now)
        {
            ctx.request_repaint_after(Duration::from_millis(deadline - now));
        }
    }
    if server.is_none()
        || read.tabs.is_empty()
        || !app.online
        || !app.backend.is_connected()
        || read.loading
    {
        return;
    }
    let remaining = read
        .retry_after
        .or(read.event_window)
        .map_or(Duration::ZERO, |at| {
            at.saturating_duration_since(Instant::now())
        });
    if read.dirty && remaining.is_zero() {
        if !read.statuses.is_empty() {
            read.event_window = Some(Instant::now() + Duration::from_millis(250));
        }
        read.request = read.request.wrapping_add(1);
        read.loading = true;
        read.dirty = false;
        app.backend.tab_status(read.tabs.clone(), read.request);
    } else if read.dirty {
        ctx.request_repaint_after(remaining);
    }
}

pub(crate) fn receive(app: &mut App, request: u64, statuses: Vec<(TabStatusTarget, TabStatus)>) {
    let server = server(app);
    let read = &mut app.tab_activity;
    if read.server.is_none() || read.server != server || read.request != request {
        return;
    }
    read.loading = false;
    if statuses.len() != read.tabs.len() {
        read.dirty = true;
        read.retry_after = Some(Instant::now() + Duration::from_secs(3));
    } else {
        read.retry_after = None;
    }
    read.statuses.extend(
        statuses
            .into_iter()
            .filter(|(tab, _)| read.tabs.binary_search(tab).is_ok()),
    );
}

pub(crate) fn session(app: &App, index: usize) -> Option<TabSessionStatus> {
    let server = server(app)?;
    let read = &app.tab_activity;
    read.statuses
        .get(&target(app, &app.tabs[index], Some(server)))
        .filter(|_| read.server == Some(server))
        .map(|summary| summary.session)
}

/// An explicit write receipt invalidates the affected status immediately.
/// Loading or switching views must never invalidate an observation.
pub(crate) fn prompt_accepted(app: &mut App, root: CommandId) {
    let read = &mut app.tab_activity;
    let affected = app
        .tabs
        .iter()
        .filter(|tab| tab.root == root || tab.direct_id == Some(root))
        .filter_map(|tab| tab.direct_id)
        .collect::<Vec<_>>();
    read.statuses
        .retain(|target, _| target.root != root && !affected.contains(&target.root));
    read.request = read.request.wrapping_add(1);
    read.loading = false;
    read.dirty = true;
    read.retry_after = None;
    read.event_window = None;
}

pub(crate) fn event_relevant(kind: &str) -> bool {
    [
        "command.",
        "stream.",
        "ticket.",
        "intent.",
        "task.",
        "question.",
        "direct.",
        "session.",
        "runner.",
        "device.",
    ]
    .iter()
    .any(|prefix| kind.starts_with(prefix))
        || matches!(
            kind,
            "project.updated" | "project.deleted" | "project.paused" | "project.session_limit"
        )
}

pub(crate) fn changed(app: &mut App, event: Option<&factory_protocol::FactoryEvent>) {
    let read = &mut app.tab_activity;
    if let Some(event) = event {
        if !event_relevant(&event.kind) {
            return;
        }
        if let Some(project) = event.payload["project_id"]
            .as_str()
            .and_then(|id| id.parse().ok())
        {
            if !read.tabs.iter().any(|tab| tab.project == project) {
                return;
            }
        }
    } else {
        read.event_window = None;
        read.retry_after = None;
    }
    read.dirty = true;
}

pub(crate) fn presence_changed(app: &mut App, runners: &[factory_protocol::RunnerView]) {
    let connections = |runners: &[factory_protocol::RunnerView]| {
        runners
            .iter()
            .map(|runner| (runner.id, runner.connection))
            .collect::<BTreeMap<_, _>>()
    };
    if app
        .snapshot
        .as_ref()
        .is_some_and(|snapshot| connections(&snapshot.runners) != connections(runners))
    {
        changed(app, None);
    }
}

pub(crate) fn offline<'a>(
    app: &'a App,
    index: usize,
    status: &SessionTabStatus,
) -> crate::runner_status::Offline<'a> {
    use crate::runner_status::{active, Offline};
    let Some(s) = app.snapshot.as_deref() else {
        return Offline::default();
    };
    let tab = &app.tabs[index];
    let summary = server(app)
        .filter(|server| app.tab_activity.server == Some(*server))
        .and_then(|server| {
            app.tab_activity
                .statuses
                .get(&target(app, tab, Some(server)))
        });
    if let Some(summary) = summary {
        if summary.intent_status.is_some_and(|state| !active(state))
            || summary.intent_status.is_none()
                && (matches!(
                    summary.session,
                    TabSessionStatus::Closed | TabSessionStatus::Done
                ) || status.color == GREEN)
        {
            return Offline::default();
        }
        if summary.runner_id.is_some() {
            return Offline::assigned(s, summary.runner_id);
        }
    }
    if let Some(id) = tab.direct_id {
        return s
            .directs
            .iter()
            .find(|d| d.id == id)
            .map_or_else(Offline::default, |d| Offline::direct(s, d, status));
    }
    if let Some(ticket) = tab.title_intent(s) {
        return Offline::intent(s, ticket);
    }
    Offline::assigned(
        s,
        s.commands
            .iter()
            .find(|c| {
                c.session_root() == tab.root && crate::model::runner_offline_for_command(s, c)
            })
            .map(|c| c.runner_id),
    )
}

pub(crate) fn direct_status(app: &App, index: usize) -> Option<SessionTabStatus> {
    let server = server(app)?;
    let read = &app.tab_activity;
    let summary = read
        .statuses
        .get(&target(app, &app.tabs[index], Some(server)))
        .filter(|_| read.server == Some(server))?;
    let direct = summary.direct.as_ref()?;
    if summary.session == TabSessionStatus::WaitingRunner {
        let snapshot = app.snapshot.as_deref()?;
        let chat = snapshot
            .directs
            .iter()
            .find(|d| Some(d.id) == app.tabs[index].direct_id);
        return Some(crate::directs::runner_wait(
            snapshot,
            direct.command_id,
            chat,
        ));
    }
    if matches!(
        summary.session,
        TabSessionStatus::Closed
            | TabSessionStatus::Stopped
            | TabSessionStatus::Stopping
            | TabSessionStatus::Paused
    ) {
        return Some(session_status(summary.session, app.online));
    }
    Some(direct_turn_status(
        app.snapshot.as_deref()?,
        direct.command_id,
        &direct.state,
        true,
    ))
}

pub(crate) fn direct_turn_status(
    snapshot: &factory_protocol::Snapshot,
    command: Option<CommandId>,
    state: &factory_protocol::interactive::InteractiveState,
    continuation: bool,
) -> SessionTabStatus {
    use factory_protocol::interactive::InteractiveState::*;
    match state {
        NeedsInput => crate::directs::input_status(snapshot, command, continuation),
        Idle if command.is_none() => {
            crate::directs::activity(crate::tr!("Neuer Chat"), MUTED, false)
        }
        _ => interactive_status(state),
    }
}

pub(crate) fn status(app: &App, index: usize) -> Option<SessionTabStatus> {
    use TabSessionStatus::*;

    if app.session_prompt_transferring(index) {
        return Some(crate::directs::activity(
            crate::tr!("Nachricht wird übertragen …"),
            BLUE,
            true,
        ));
    }
    let server = server(app)?;
    let read = &app.tab_activity;
    let target = target(app, &app.tabs[index], Some(server));
    let summary = read
        .statuses
        .get(&target)
        .filter(|_| read.server == Some(server));
    let session = summary.map_or(Idle, |summary| summary.session);
    let pending = app.online && app.tab_prompt_pending_for(index, target.root);
    if let Some(intent) = summary.and_then(|summary| summary.intent_status) {
        let color =
            crate::views::intent_wait_color(intent, summary.unwrap().intent_state_changed_unix_ms);
        let label = if summary.is_some_and(|summary| summary.awaiting_title)
            && crate::model::intent_analyzing_state(intent)
            && intent.pill_status() == "working"
        {
            crate::tr!("Analysiere Intent")
        } else {
            crate::model::intent_status_label(intent)
        };
        if intent.pill_status() == "working" {
            // Session completion ends one agent turn, not the owning workflow.
            // Between phases the Intent remains active even without a live turn.
            let mut activity = session_status(
                if pending || matches!(session, Done | Idle) {
                    Working
                } else {
                    session
                },
                app.online,
            );
            if activity.working {
                activity.label = Some(label.into());
            }
            return Some(activity);
        }
        return Some(SessionTabStatus {
            label: Some(label.into()),
            glyph: crate::design::labeled_status_icon(label, color),
            color,
            working: false,
        });
    }
    if pending {
        return Some(SessionTabStatus {
            label: Some(crate::tr!("In Bearbeitung").into()),
            glyph: egui_phosphor::regular::TERMINAL_WINDOW,
            color: BLUE,
            working: true,
        });
    }
    summary.map(|_| session_status(session, app.online))
}

pub(crate) fn session_status(session: TabSessionStatus, online: bool) -> SessionTabStatus {
    use egui_phosphor::regular::{CHECK, CLOCK, QUESTION, TERMINAL_WINDOW, WARNING};
    use TabSessionStatus::*;
    let (label, glyph, color) = match session {
        Idle => (None, TERMINAL_WINDOW, MUTED),
        Queued => (Some(crate::tr!("Eingereiht")), CLOCK, AMBER),
        Working if online => (
            Some(crate::tr!("In Bearbeitung")),
            crate::design::status_icon(BLUE),
            BLUE,
        ),
        Working => (
            Some(crate::tr!("Keine Verbindung zur Factory.")),
            TERMINAL_WINDOW,
            MUTED,
        ),
        NeedsAnswer => (Some(crate::tr!("Braucht Antwort")), QUESTION, PURPLE),
        Paused => (Some(crate::tr!("Pausiert")), WARNING, AMBER),
        Closed => (
            Some(crate::tr!("Session geschlossen")),
            TERMINAL_WINDOW,
            MUTED,
        ),
        Stopped => (Some(crate::tr!("Runtime beendet")), TERMINAL_WINDOW, MUTED),
        Stopping => (Some(crate::tr!("Beendigung angefordert")), WARNING, AMBER),
        WaitingRunner => (
            Some(crate::tr!("Wartet auf Runner-Rückmeldung")),
            CLOCK,
            AMBER,
        ),
        Done => (Some(crate::tr!("Abgeschlossen")), CHECK, GREEN),
        Failed => (Some(crate::tr!("Fehlgeschlagen")), WARNING, RED),
    };
    SessionTabStatus {
        label: label.map(Into::into),
        glyph,
        color,
        working: online && session == Working,
    }
}

pub(crate) fn interactive_status(
    state: &factory_protocol::interactive::InteractiveState,
) -> SessionTabStatus {
    use factory_protocol::interactive::InteractiveState::*;
    let (label, color, working) = match state {
        Preparing | Delivering | WaitingTurn => {
            (crate::tr!("Antwort wird vorbereitet …"), BLUE, true)
        }
        Working | Finalizing => (crate::tr!("Antwort entsteht …"), BLUE, true),
        NeedsInput => (crate::tr!("Deine Antwort erforderlich"), PURPLE, false),
        Recovering => (crate::tr!("Session wird wiederhergestellt"), BLUE, true),
        Paused => (crate::tr!("Projekt pausiert"), AMBER, false),
        Retry(detail) => {
            return crate::directs::activity(
                crate::tr!(
                    "Automatischer Wiederholungsversuch: {reason}",
                    reason = detail
                ),
                RED,
                false,
            )
        }
        Failed => (crate::tr!("Fehlgeschlagen"), RED, false),
        Idle => (crate::tr!("Fertig"), GREEN, false),
    };
    crate::directs::activity(label, color, working)
}

#[cfg(test)]
#[path = "../tests/unit/tab_activity/event_reads.rs"]
mod event_reads;
#[cfg(test)]
#[path = "../tests/unit/tab_activity/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../tests/unit/tab_activity/workflow_completion.rs"]
mod workflow_completion;
