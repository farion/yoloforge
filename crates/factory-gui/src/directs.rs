use crate::{app::{App, AMBER, BLUE, GREEN, MUTED, PURPLE, RED}, design, dialogs::{Dialog,TaskDialog}, model::*};
use factory_core::*;
use factory_protocol::desktop_reads::{self, DirectsAttention, NavigationCounts};
use factory_protocol::{directs::*, models::ModelSelection, AnswerQuestion, Snapshot};
use serde_json::{json, Value};

#[derive(Default)]
pub(crate) struct Options {
    runner: Option<RunnerId>,
    pub(crate) model: Option<ModelSelection>,
    pub(crate) reasoning: Reasoning,
    pub(crate) mcps: Option<Vec<String>>,
}

fn pending(app: &App, path: &str) -> bool {
    app.settings.pending.iter().any(|r| r.server == app.server && r.path == path)
}

pub(crate) fn create_blocked(app: &App, s: &Snapshot) -> Option<&'static str> {
    design::offline(app.online).or(design::incompatible(!server_supports(s, CAPABILITY)))
        .or(design::pending(pending(app, "/v1/directs")))
}

pub(crate) fn create(app: &mut App, project: ProjectId) {
    let request = app.write(crate::tr!("Neuer Chat"), "POST", "/v1/directs".into(), json!(CreateDirect {
        request_id: RequestId::new(), project_id: project,
    }));
    app.chat_creation = Some((request, app.active_tab, app.page()));
}

pub(crate) fn create_with_prompt(app: &mut App, project: ProjectId, prompt: String) {
    app.settings.pending_chat_prompts.insert(app.next_request, prompt);
    create(app, project);
}

pub(crate) fn seed_created_chat(app: &mut App, request: u64, server: &str, direct: &Direct) {
    let Some(prompt) = app.settings.pending_chat_prompts.remove(&request) else { return; };
    let Dialog::Task(mut composer) = Dialog::task(server.to_owned(), direct.project_id, None) else { unreachable!() };
    composer.draft.requested_session = Some(direct.id);
    composer.draft.prompt = prompt;
    app.settings.session_prompts.push(crate::persistence::SessionPromptDraft {
        id: composer.id, draft: composer.draft.clone(),
    });
    app.settings_dirty = true;
}

fn has_chat_input(app: &App, server: &str, id: CommandId) -> bool {
    let has_content = |draft: &crate::persistence::TaskDraft|
        !draft.prompt.is_empty() || !draft.images.is_empty() || !draft.files.is_empty();
    app.session_prompts.get(&id).is_some_and(|composer| has_content(&composer.draft))
        || app.settings.session_prompts.iter().any(|saved|
            saved.draft.server == server && saved.draft.requested_session == Some(id)
                && has_content(&saved.draft))
        || app.settings.pending.iter().any(|request| request.server == server
            && request.path.starts_with(&format!("/v1/directs/{id}/")))
}

/// Navigation, not a read request, owns removal of an untouched chat.
pub(crate) fn leave_unused_chat(app: &mut App) {
    let active_id = app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i))
        .and_then(|tab| tab.direct_id);
    let active = active_id.and_then(|id|
        app.snapshot.as_ref().and_then(|s| s.directs.iter().find(|d| d.id == id))
            .or_else(|| app.last_chat.as_ref().filter(|(server, direct, _)|
                *server == app.server && direct.id == id).map(|(_, direct, _)| direct))).cloned();
    if let Some((server, previous, had_input)) = app.last_chat.take() {
        if active.as_ref().map(|d| d.id) != Some(previous.id) && server == app.server {
            let latest = app.snapshot.as_ref().and_then(|s| s.directs.iter()
                .find(|d| d.id == previous.id)).unwrap_or(&previous);
            let latest = latest.clone();
            if !had_input {
                discard_unused_chat(app, &latest);
            }
        }
    }
    app.last_chat = active.map(|direct| {
        let input = has_chat_input(app, &app.server, direct.id);
        (app.server.clone(), direct, input)
    });
}

pub(crate) fn discard_unused_chat(app: &mut App, direct: &Direct) {
    if direct.is_unused() && !lifecycle_pending(app, direct)
        && !has_chat_input(app, &app.server, direct.id)
        && app.snapshot.as_ref().is_some_and(|s| server_supports(s, EMPTY_DELETE_CAPABILITY)) {
        app.write(crate::tr!("Leeren Chat löschen"), "DELETE", format!("/v1/directs/{}", direct.id),
            json!(DeleteDirect { request_id: RequestId::new(), only_if_empty: true }));
    }
}

pub(crate) fn leave_current_chat(app: &mut App) {
    leave_unused_chat(app);
    if let Some((server, direct, had_input)) = app.last_chat.take() {
        if server == app.server && !had_input {
            discard_unused_chat(app, &direct);
        }
    }
}

pub(crate) fn title(s: &Snapshot, direct: &Direct) -> String {
    let title = card_title(s, direct);
    if direct.release_agent { return title.to_owned(); }
    direct.reference.as_ref().filter(|reference| !reference.trim().is_empty())
        .map_or_else(|| title.to_owned(), |reference| format!("{title}: {reference}"))
}

pub(crate) fn card_title<'a>(s: &'a Snapshot, direct: &Direct) -> &'a str {
    if direct.release_agent { return crate::tr!("Projekt-Engineer"); }
    direct.root_command_id.and_then(|root| {
        s.session_titles.get(&agent_session_id(root))
            .map(|title| title.trim())
            .filter(|title| !title.is_empty() && *title != format!("Factory {root}"))
    }).unwrap_or(crate::tr!("Chat"))
}

pub(crate) fn activity(label: impl Into<std::borrow::Cow<'static, str>>, color: egui::Color32, working: bool) -> design::SessionTabStatus {
    let label = label.into();
    design::SessionTabStatus { glyph: design::labeled_status_icon(&label, color), label: Some(label), color, working }
}

pub(crate) fn navigation_indicator(s: &Snapshot, project: ProjectId, online: bool,
    counts: Option<&NavigationCounts>) -> Option<design::RowIndicator> {
    if !online { return None; }
    let attention = if server_supports(s, desktop_reads::CAPABILITY) {
        counts.filter(|n| n.project_id == project)?.directs_attention?
    } else {
        DirectsAttention::summarize(s.directs.iter()
            .filter(|d| d.project_id == project && !d.release_agent && d.state != DirectState::Archived)
            .map(|d| {
                let status = status(s, d, true, false, false);
                if status.working { DirectsAttention::Working }
                else if status.color == PURPLE { DirectsAttention::NeedsInput }
                else { DirectsAttention::Idle }
            }))
    };
    match attention {
        DirectsAttention::NeedsInput => Some(design::RowIndicator::Status(egui_phosphor::regular::CHAT_CIRCLE_TEXT, PURPLE, crate::tr!("Bereit"))),
        DirectsAttention::Working => Some(design::RowIndicator::Activity(BLUE, crate::tr!("Arbeitende Sessions"))),
        DirectsAttention::WorkingNeedsInput => Some(design::RowIndicator::Activity(PURPLE, crate::tr!("Eingabe nötig"))),
        DirectsAttention::Idle => None,
    }
}

pub(crate) fn navigation_badges(s: &Snapshot, project: ProjectId, online: bool,
    counts: Option<&NavigationCounts>) -> Vec<(usize, egui::Color32)> {
    if navigation_indicator(s, project, online, counts).is_some() { return Vec::new(); }
    let count = if server_supports(s, desktop_reads::CAPABILITY) {
        counts.filter(|n| n.project_id == project).and_then(|n| n.directs_open).unwrap_or(0)
    } else {
        s.directs.iter().filter(|d| d.project_id == project && !d.release_agent
            && d.state != DirectState::Archived).count()
    };
    if count > 0 { vec![(count, MUTED)] } else { Vec::new() }
}

pub(crate) fn prompt_received(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent && (command.state == CommandState::Succeeded || command.state == CommandState::Accepted
        && command.agent_progress.as_ref().is_some_and(|p|
            matches!(p.phase, AgentPhase::Running | AgentPhase::WaitingInput | AgentPhase::Finalizing | AgentPhase::Succeeded)))
}

pub(crate) fn input_status(s: &Snapshot, command: Option<CommandId>, continuation: bool) -> design::SessionTabStatus {
    let (question, approval) = s.questions.iter().filter(|q| Some(q.command_id) == command
            && matches!(q.state, QuestionState::Pending | QuestionState::Rejected)
            && !q.is_factory_handoff())
        .fold((false, false), |(_, approval), q| (true, approval || q.external.kind == QuestionKind::Permission));
    activity(if approval { crate::tr!("Freigabe erforderlich") }
        else if continuation && !question { crate::tr!("Bereit") }
        else { crate::tr!("Deine Antwort erforderlich") }, PURPLE, false)
}

pub(crate) fn runner_wait(s: &Snapshot, command: Option<CommandId>, direct: Option<&Direct>) -> design::SessionTabStatus {
    let runner = command.and_then(|id| s.commands.iter().find(|c| c.id == id).map(|c| c.runner_id))
        .or_else(|| direct?.selection.as_ref().map(|selection| selection.runner_id));
    let mut status = crate::tab_activity::session_status(desktop_reads::TabSessionStatus::WaitingRunner, true);
    if let Some(id) = runner {
        let name = s.runner_names.get(&id).filter(|name| !name.trim().is_empty())
            .or_else(|| s.runners.iter().find(|r| r.id == id).map(|r| &r.name))
            .filter(|name| !name.trim().is_empty()).cloned().unwrap_or_else(|| id.to_string());
        if let Some(label) = &mut status.label {
            label.to_mut().push_str(&format!(": {name}"));
        }
    }
    status
}

pub(crate) fn status(s: &Snapshot, direct: &Direct, online: bool, sending: bool, ended: bool) -> design::SessionTabStatus {
    let active = |label: &'static str| activity(label, BLUE, true);
    let input = || input_status(s, direct.current_command_id, false);
    let failed = || activity(crate::tr!("Fehlgeschlagen"), RED, false);
    let wait = || runner_wait(s, direct.current_command_id, Some(direct));
    if !online { return activity(crate::tr!("Keine Verbindung zur Factory."), AMBER, false); }
    if direct.state == DirectState::Archived { return activity(crate::tr!("Archiviert"), MUTED, false); }
    if sending { return active(crate::tr!("Wird gesendet …")); }
    if direct.decision_pending { return input_status(s, direct.current_command_id, true); }
    if let Some(wait) = &direct.queue_wait {
        return match wait {
            DirectQueueWait::Publication => activity(crate::tr!("Wartet auf Git-Übernahme"), AMBER, false),
            DirectQueueWait::Paused => activity(crate::tr!("Projekt pausiert"), AMBER, false),
            DirectQueueWait::Admission => active(crate::tr!("Antwort wird vorbereitet …")),
            DirectQueueWait::CurrentTurn => {
                if let Some(state)=direct.current_command_id.and_then(|id|s.session_states.get(&id)) {
                    use factory_protocol::interactive::InteractiveState as I;
                    if matches!(state,I::NeedsInput|I::Retry(_)|I::Finalizing|I::Recovering) {
                        if matches!(state,I::NeedsInput) { return input(); }
                        return crate::tab_activity::interactive_status(state);
                    }
                }
                active(crate::tr!("Antwort wird vorbereitet …"))
            },
            DirectQueueWait::Retry(detail) => activity(crate::tr!("Automatischer Wiederholungsversuch: {reason}", reason = detail), RED, false),
        };
    }
    let idle = || activity(crate::tr!("Fertig"), GREEN, false);
    let Some(id) = direct.current_command_id else { return activity(crate::tr!("Neuer Chat"), MUTED, false); };
    let Some(command) = s.commands.iter().find(|c| c.id == id) else {
        if direct.preparation_failed { return failed(); }
        // The prompt receipt can arrive before the first scoped command read.
        if direct.selection.as_ref().is_some_and(|selection| s.runners.iter().any(|runner|
            runner.id == selection.runner_id && runner.connection == ConnectionState::Unreachable)) { return wait(); }
        return active(crate::tr!("Antwort wird vorbereitet …"));
    };
    if let Some(reason) = match command.result.as_ref() {
        Some(CommandOutput::WorkspaceError { workspace_error }) => Some(workspace_error.as_str()),
        Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed => Some(agent.summary.as_str()),
        _ => None,
    }.filter(|reason| !reason.is_empty()) {
        return activity(reason.to_owned(), RED, false);
    }
    if direct.preparation_failed { return failed(); }
    if let Some(state)=s.session_states.get(&command.id) {
        if matches!(state,factory_protocol::interactive::InteractiveState::NeedsInput) { return input(); }
        if crate::tab_activity::interactive_status(state).working && runner_offline_for_command(s, command) {
            return wait();
        }
        if matches!(state,factory_protocol::interactive::InteractiveState::Preparing) {
            if let Some(label)=startup_label(command) { return activity(label,BLUE,true); }
        }
        return crate::tab_activity::interactive_status(state);
    }
    if command.state == CommandState::Accepted {
        if let Some(progress)=command.agent_progress.as_ref().filter(|p|
            p.phase == AgentPhase::Unknown && p.summary.starts_with("Project Engineer:")) {
            return activity(progress.summary.clone(), RED, false);
        }
    }
    if command.state == CommandState::Pending && s.projects.iter().any(|p| p.id == direct.project_id && p.paused) {
        return activity(crate::tr!("Projekt pausiert"), AMBER, false);
    }
    let label = session_status(s, command);
    if command.state == CommandState::Failed { return failed(); }
    if ended {
        return if label == crate::tr!("Braucht Antwort")
            || command.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::WaitingInput) {
            input()
        } else { idle() };
    }
    if label != command_status(command) && !crate::overview::agent_running(s, command) {
        if label == crate::tr!("Braucht Antwort") { return input(); }
        let color = crate::views::pill_status_color(label);
        return activity(label, if color == BLUE { MUTED } else { color }, false);
    }
    if runner_offline_for_command(s, command) { return wait(); }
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
        if let Some(wait) = factory_protocol::interactive::prompt_wait(command.agent_progress.as_ref()) {
            return crate::tab_activity::interactive_status(&wait);
        }
        if let Some(label) = startup_label(command) {
            return activity(label, BLUE, true);
        }
    }
    match (command.state, command.agent_progress.as_ref().map(|p| p.phase)) {
        (CommandState::Succeeded, _) => idle(),
        (CommandState::Pending, _) => active(crate::tr!("Antwort wird vorbereitet …")),
        (CommandState::Accepted, Some(AgentPhase::Failed | AgentPhase::Interrupted)) => failed(),
        (CommandState::Accepted, Some(AgentPhase::Unknown)) => wait(),
        (CommandState::Accepted, Some(AgentPhase::WaitingInput)) => input(),
        (CommandState::Accepted, Some(AgentPhase::Succeeded)) => idle(),
        (CommandState::Accepted, _) if label == crate::tr!("Braucht Antwort") => input(),
        (CommandState::Accepted, _) if !prompt_received(command) => active(crate::tr!("Antwort wird vorbereitet …")),
        (CommandState::Accepted, _) => active(crate::tr!("Antwort entsteht …")),
        (CommandState::Failed, _) => failed(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action { FollowUp, Release }

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::FollowUp => crate::tr!("Folge-Intent erstellen …"),
            Self::Release => crate::tr!("Release vorbereiten"),
        }
    }
}

pub(crate) fn startup_label(command: &RunnerCommand) -> Option<String> {
    let progress = command.agent_progress.as_ref().filter(|p|
        command.state == CommandState::Accepted && p.phase == AgentPhase::Starting)?;
    if let Some((step, detail)) = startup_step(Some(progress)) {
        return Some(match step {
            "clone" => crate::tr!("Klone Repository"),
            "fetch" => crate::tr!("Aktualisiere Git-Stand"),
            "init_repository" => crate::tr!("Initialisiere Repository"),
            "worktree" => crate::tr!("Lege Worktree an"),
            "harness" => crate::tr!("Richte OpenCode-Konfiguration ein"),
            "runner" => crate::tr!("Warte auf Runner"),
            "opencode" => crate::tr!("Prüfe OpenCode"),
            "opencode_retry" => crate::tr!("OpenCode nicht erreichbar – erneuter Versuch"),
            "session" => crate::tr!("Erstelle Session"),
            "send" => crate::tr!("Sende Prompt an OpenCode"),
            "mcp" => return Some(crate::tr!("Verbinde MCP: {}", detail)),
            "mcp_wait" => return Some(crate::tr!("Warte auf MCP: {}", detail)),
            _ => return Some(progress.summary.clone()),
        }.into());
    }
    let summary = progress.summary.as_str();
    if let Some(name) = summary.strip_prefix("Wartet auf MCP: ") {
        return Some(crate::tr!("Warte auf MCP: {}", name));
    }
    (!summary.trim().is_empty()).then(|| summary.to_owned())
}

pub(crate) fn accepts_actions(direct: &Direct) -> bool {
    !direct.release_agent && direct.state != DirectState::Archived
}

pub(crate) fn suggestion(text: &str) -> Option<(Action, &str)> {
    factory_protocol::directs::suggestion(text).map(|(action, brief)| (
        match action { SuggestedAction::FollowUp => Action::FollowUp, SuggestedAction::Release => Action::Release }, brief))
}

pub(crate) fn answer_id(command: CommandId, entry: &ArchivedMessage) -> String {
    entry.message["id"].as_str().filter(|id| !id.is_empty()).map(str::to_owned)
        .unwrap_or_else(|| format!("{command}/{}", entry.sequence))
}

pub(crate) fn confirmed_follow_up(app: &mut App, key: &(String, CommandId, String), value: &Value) {
    if key.0 != app.server { return; }
    let Ok(ticket_id) = serde_json::from_value::<TicketId>(value["id"].clone()) else { return };
    let Some(snapshot) = &mut app.snapshot else { return };
    if let Some(chat) = std::sync::Arc::make_mut(snapshot).directs.iter_mut().find(|d| d.id == key.1) {
        let title = value["intent_title"].as_str().or(value["title"].as_str()).unwrap_or("Intent");
        chat.follow_ups.entry(key.2.clone()).or_insert_with(|| FollowUpIntent { ticket_id, title: title.into() });
    }
}

pub(crate) fn intent_link(ui: &mut egui::Ui, app: &mut App, project: ProjectId, intent: &FollowUpIntent) {
    if ui.link(crate::tr!("{} öffnen", intent.title)).clicked() {
        if app.snapshot.as_ref().is_some_and(|s| app.ticket_for_view(s, intent.ticket_id).is_some()) {
            app.view_intent(intent.ticket_id);
        } else {
            app.open_intent_archive_row(project, intent.ticket_id);
        }
    }
}

pub(crate) fn action_link(ui: &mut egui::Ui, app: &mut App, direct: &Direct, message: &str, action: Action, brief: &str) {
    if let Some(intent) = direct.follow_ups.get(message).filter(|_| action == Action::FollowUp) {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(GREEN, egui_phosphor::regular::CHECK);
            ui.colored_label(GREEN, crate::tr!("Folge-Intent erstellt ·"));
            intent_link(ui, app, direct.project_id, intent);
        });
        return;
    }
    if action == Action::Release && direct.release_deferred() {
        ui.label(crate::tr!("Release auf später verschoben."));
        let blocked = app.snapshot.as_ref().and_then(|s| archive_blocker(app, s, direct));
        let link = design::disabled_tooltip(ui.add_enabled(blocked.is_none(), egui::Link::new(crate::tr!("Chat archivieren"))), blocked);
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("test-deferred-release-archive"), link.rect));
        if link.clicked() {
            confirm_archive(app, direct);
        }
        return;
    }
    let key = (app.server.clone(), direct.id, message.to_owned());
    if action != Action::Release && app.settings.executed_direct_actions.contains(&key) {
        ui.add_enabled(false, egui::Link::new(format!("{} {}", action.label(), crate::tr!("[ausgeführt]"))));
        return;
    }
    let blocked = match action {
        Action::FollowUp => design::offline(app.online),
        Action::Release => crate::releases::blocked(app),
    };
    let link = ui.add_enabled(blocked.is_none(), egui::Link::new(action.label()));
    if design::disabled_tooltip(link, blocked).clicked() {
        match action {
            Action::FollowUp => {
                open_follow_up(app, direct.id, direct.project_id, None, brief.to_owned());
                if let Some(Dialog::Task(task)) = &mut app.dialog {
                    task.direct_action = Some(key);
                }
            }
            Action::Release => {
                crate::releases::open_context_from_direct(app, direct, brief);
            }
        }
    }
    if action == Action::Release {
        let path = format!("/v1/directs/{}/defer-release", direct.id);
        let blocked = design::offline(app.online)
            .or(design::incompatible(!app.snapshot.as_ref().is_some_and(|s| server_supports(s, DEFER_RELEASE_CAPABILITY))))
            .or(design::pending(pending(app, &path)));
        let link = design::disabled_tooltip(ui.add_enabled(blocked.is_none(), egui::Link::new(crate::tr!("Ich release später"))), blocked);
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("test-defer-release"), link.rect));
        if link.clicked() {
            if let Some(command_id) = direct.current_command_id {
                app.write(crate::tr!("Release auf später verschieben"), "POST", path,
                    json!(DeferDirectRelease { request_id: RequestId::new(), command_id }));
            }
        }
    }
}

fn open_follow_up(app: &mut App, direct: CommandId, project: ProjectId, source: Option<CommandId>, prompt: String) {
    let mut dialog = Dialog::task(app.server.clone(), project, None);
    if let Dialog::Task(task) = &mut dialog {
        task.direct_conversion = Some((direct, source, false));
        task.draft.prompt = prompt;
    }
    app.dialog = Some(dialog);
}

pub(crate) fn follow_up_menu(ui: &mut egui::Ui, app: &mut App, index: usize, direct: &Direct) {
    if !accepts_actions(direct) { return; }
    let brief = app.tabs[index].archives.iter().flat_map(|(&command, entries)|
        entries.iter().map(move |entry| (command, entry)))
        .flat_map(|(command, entry)| crate::conversation::reply_actions(command, entry,
            &crate::conversation::parts(&entry.message)).offers.into_iter().map(move |(key, brief)| (entry, key, brief)))
        .filter(|(_, key, _)| !direct.follow_ups.contains_key(key)
            && !app.settings.executed_direct_actions.contains(&(app.server.clone(), direct.id, key.clone())))
        .max_by_key(|(entry, _, _)| (entry.captured_unix_ms, entry.sequence))
        .map(|(_, message, brief)| ((app.server.clone(), direct.id, message), brief.to_owned()));
    if let Some((key, brief)) = brief {
        if design::button(ui, egui::Button::new(Action::FollowUp.label()), design::offline(app.online)).clicked() {
            open_follow_up(app, direct.id, direct.project_id, None, brief);
            if let Some(Dialog::Task(task)) = &mut app.dialog { task.direct_action = Some(key); }
            ui.close();
        }
    }
    if design::button(ui, egui::Button::new(Action::Release.label()), crate::releases::blocked(app)).clicked() {
        crate::releases::open_new_from_direct(app, direct);
        ui.close();
    }
}

pub(crate) fn show_initial_choices(ui: &mut egui::Ui, app: &mut App, index: usize, direct: &Direct) {
    const GAP: f32 = 8.0;
    let viewport = ui.max_rect();
    let width = viewport.width().min(600.0);
    let padding = ui.spacing().button_padding;
    let mcp_width = ui.painter().layout_no_wrap("MCPs".into(),
        egui::TextStyle::Button.resolve(ui.style()), MUTED).size().x + 2.0 * padding.x;
    let control_height = ui.text_style_height(&egui::TextStyle::Button).max(ui.spacing().icon_width)
        + 2.0 * padding.y;
    // Both dropdowns keep room for their value and caret. Stack the controls
    // when the transcript is too narrow for the full row.
    let stacked = width < 3.0 * 132.0 + mcp_width + 3.0 * GAP;
    let height = control_height.max(ui.spacing().interact_size.y);
    let hint_height = ui.text_style_height(&egui::TextStyle::Body);
    let controls_height = if stacked { 4.0 * height + 3.0 * GAP } else { height };
    let top = (viewport.center().y - (hint_height + GAP + controls_height) / 2.0).max(viewport.top());
    let rect = |x, y, w, h| egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
    let left = viewport.center().x - width / 2.0;
    let mut hint = ui.new_child(egui::UiBuilder::new().id_salt("direct-start-hint")
        .max_rect(rect(left, top, width, hint_height))
        .layout(egui::Layout::top_down(egui::Align::Center)));
    hint.add(egui::Label::new(egui::RichText::new(crate::tr!("Starte mit prompten ...")).color(MUTED)).truncate());

    let row_top = top + hint_height + GAP;
    let dropdown_width = if stacked { width.min(220.0) } else { (width - mcp_width - 3.0 * GAP) / 3.0 };
    let slots = if stacked {
        [dropdown_width, dropdown_width, dropdown_width, mcp_width.min(width)].map(|w| (viewport.center().x - w / 2.0, w))
    } else {
        [(left, dropdown_width), (left + dropdown_width + GAP, dropdown_width),
            (left + 2.0 * (dropdown_width + GAP),dropdown_width), (left + width - mcp_width, mcp_width)]
    };
    let controls = std::array::from_fn(|i| {
        let (x, w) = slots[i];
        let y = row_top + if stacked { i as f32 * (height + GAP) } else { 0.0 };
        let mut cell = ui.new_child(egui::UiBuilder::new().id_salt(("direct-start-control", i))
            .max_rect(rect(x, y, w, height)).layout(egui::Layout::top_down(egui::Align::Min)));
        cell.spacing_mut().interact_size.y = height;
        cell
    });
    initial_choices(Some(controls), app, index, direct);
}

fn initial_choices(controls: Option<[egui::Ui; 4]>, app: &mut App, index: usize, direct: &Direct) -> Option<DirectSelection> {
        if direct.selection.is_some() || direct.state == DirectState::Archived { return None; }
        let s = app.snapshot.clone()?;
        let project = s.projects.iter().find(|p| p.id == direct.project_id)?;
        let factory_engineer = direct.release_agent
            && server_supports(&s,factory_protocol::releases::FACTORY_ENGINEER_CAPABILITY);
        let runners = s.runners.iter().filter(|r| r.connection == ConnectionState::Online
            && matches!(r.opencode, OpenCodeStatus::Ready { .. })
            && (!direct.release_agent || app.releases.overviews.get(&project.id)
                .is_some_and(|o| o.runners.iter().any(|candidate| candidate.id == r.id && candidate.agent_ready)))
            && r.capabilities.iter().any(|cap| cap == CAPABILITY)).collect::<Vec<_>>();
        let default = if factory_engineer {Some(FACTORY_EXECUTOR_ID.parse().expect("Factory actor"))}
            else {project.setup.as_ref().map(|setup| setup.runner_id).filter(|id| runners.iter().any(|r| r.id == *id))
                .or_else(|| runners.first().map(|r| r.id))};
        let mut options = std::mem::take(&mut app.tabs[index].direct_options);
        let selected = if factory_engineer {default} else {options.runner.or(default)};
        if let Some([mut runner_ui, mut model_ui, mut reasoning_ui, mut mcps_ui]) = controls {
            let blocked = design::offline(app.online).or(design::pending(pending(app, &format!("/v1/directs/{}/prompt", direct.id))));
            let runner_name = runners.iter().find(|r| Some(r.id) == selected)
                .map_or(crate::tr!("Kein verfügbarer Runner"), |r| r.name.as_str());
            let runner_width = runner_ui.available_width();
            if factory_engineer {
                runner_ui.label("Factory");
            } else { runner_ui.add_enabled_ui(blocked.is_none(), |ui| {
                let runner = design::row_dropdown(ui, ("direct-runner", direct.id),
                    runner_name, runner_width, runners.len(), |ui| {
                        for runner in &runners {
                            if design::navigation_row(ui, &runner.name, selected == Some(runner.id), None)
                                .on_hover_text(&runner.name).clicked() {
                                options.runner = Some(runner.id);
                                ui.close();
                            }
                        }
                    });
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-direct-runner"), (runner.id, runner.rect)));
                design::disabled_tooltip(runner, blocked);
            }); }
            let model_width = model_ui.available_width();
            let catalog = app.models.ready_catalog();
            if crate::model_settings::choice_with_width(&mut model_ui, ("direct-model", direct.id),
                &catalog, &mut options.model, "Default", blocked, model_width) {
                crate::model_settings::normalize_reasoning(&catalog,options.model.as_ref()
                    .or_else(||crate::model_settings::effective_implementer(app,direct.project_id)),&mut options.reasoning);
            }
            crate::model_settings::reasoning_choice(&mut reasoning_ui,("direct-reasoning",direct.id),&catalog,
                options.model.as_ref().or_else(||crate::model_settings::effective_implementer(app,direct.project_id)),
                &mut options.reasoning,blocked);
            let mcps_size = mcps_ui.available_size();
            mcps_ui.add_enabled_ui(blocked.is_none(), |ui| {
                let mcps = egui::containers::menu::MenuButton::from_button(egui::Button::new("MCPs").min_size(mcps_size).truncate())
                    .config(egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside))
                    .ui(ui, |ui| {
                        crate::mcp_settings::task_choices(ui, app, direct.project_id, &mut options.mcps);
                    }).0.on_hover_cursor(egui::CursorIcon::PointingHand);
                design::disabled_tooltip(mcps, blocked);
            });
        }
         crate::mcp_settings::reconcile_selection(app, direct.project_id, &mut options.mcps);
         let selection = selected.filter(|id| factory_engineer || runners.iter().any(|r| r.id == *id))
            .map(|runner_id| DirectSelection { runner_id, model: options.model.clone(),
                reasoning:options.reasoning.clone(),optional_mcps: options.mcps.clone() });
        app.tabs[index].direct_options = options;
        selection
}

pub(crate) fn durable_prompt_queue(s: &Snapshot, direct: &Direct) -> bool {
    direct.state != DirectState::Archived && server_supports(s, if direct.release_agent {
        factory_protocol::releases::ENGINEER_PROMPT_QUEUE_CAPABILITY
    } else { PROMPT_QUEUE_CAPABILITY })
}

fn lifecycle_pending(app: &App, direct: &Direct) -> bool {
    let path = format!("/v1/directs/{}",direct.id);
    pending(app,&path) || pending(app,&format!("{path}/archive")) || pending(app,&format!("{path}/prompt"))
        || direct.root_command_id.is_some_and(|root| pending(app,&format!("/v1/commands/{root}/queued-prompt")))
}

fn lifecycle_blocker(app: &App, s: &Snapshot, direct: &Direct, capability: &str) -> Option<&'static str> {
    // Scoped reads need not contain the current command. Lifecycle writes are
    // checked transactionally by the server; a missing cached row is not work.
    design::offline(app.online).or(design::incompatible(!server_supports(s,capability)))
        .or(design::pending(lifecycle_pending(app,direct)))
}

pub(crate) fn delete_blocker(app: &App, s: &Snapshot, direct: &Direct) -> Option<&'static str> {
    lifecycle_blocker(app, s, direct, DELETE_CAPABILITY)
}

pub(crate) fn archive_blocker(app: &App, s: &Snapshot, direct: &Direct) -> Option<&'static str> {
    (direct.state == DirectState::Archived).then_some(crate::tr!("Archiviert"))
        .or_else(|| lifecycle_blocker(app, s, direct, ARCHIVE_CAPABILITY))
}

pub(crate) fn confirm_archive(app: &mut App, direct: &Direct) {
    confirm_archive_id(app, direct.id);
}

pub(crate) fn confirm_archive_id(app: &mut App, id: CommandId) {
    app.dialog = Some(Dialog::form(crate::tr!("Chat archivieren"),
        crate::tr!("Diesen Chat archivieren? Verlauf und Arbeitsdateien bleiben erhalten. Die Session ist danach schreibgeschützt."),
        "POST",format!("/v1/directs/{id}/archive"),json!(SetDirectArchived {request_id:RequestId::new(), archived:true})));
}

pub(crate) fn confirm_delete(app: &mut App, direct: &Direct) {
    app.dialog = Some(Dialog::form(crate::tr!("Chat löschen"),
        crate::tr!("Diesen Chat löschen? Der OpenCode-Verlauf und die Arbeitsdateien bleiben erhalten."),
        "DELETE",format!("/v1/directs/{}",direct.id),json!(DeleteDirect {request_id:RequestId::new(), only_if_empty:false})));
}

#[derive(Clone, Copy)]
pub(crate) enum OptionKind { Model, Mcps }

impl OptionKind {
    pub(crate) fn title(self) -> &'static str { match self {
        Self::Model => crate::tr!("Modell ändern"), Self::Mcps => crate::tr!("MCPs ändern"),
    } }
}

pub(crate) struct OptionsDialog {
    pub(crate) kind: OptionKind,
    project: ProjectId,
    initial: Option<CommandId>,
    root: CommandId,
    read: Option<u64>,
    write: Option<u64>,
    mcp_check: Option<u64>,
    loaded: bool,
    mcp_editable: bool,
    model: Option<ModelSelection>,
    reasoning: Reasoning,
    mcps: Option<Vec<String>>,
    error: Option<String>,
}

impl OptionsDialog {
    pub(crate) fn open(app: &mut App, index: usize, initial: Option<&Direct>, kind: OptionKind) -> Self {
        let tab = &app.tabs[index];
        let mut dialog = Self { kind, project:tab.project, initial:initial.map(|d|d.id),
             root:initial.map_or(tab.root,|d|d.root_command_id.unwrap_or(tab.root)), read:None, write:None, mcp_check:None,
            loaded:initial.is_some(),mcp_editable:true,model:tab.direct_options.model.clone(),
            reasoning:tab.direct_options.reasoning.clone(),mcps:tab.direct_options.mcps.clone(),error:None };
        if initial.is_none() {
            if let Some(root) = tab.direct_id.and_then(|id|app.snapshot.as_ref()?.directs.iter().find(|d|d.id==id)?.root_command_id) {
                dialog.root = root;
            }
            app.read(kind.title(),dialog.path());
            if let Some(Dialog::Read {request,..})=app.dialog.take() { dialog.read = Some(request); }
        }
        dialog
    }

    fn path(&self) -> String { format!("/v1/commands/{}/session-options",self.root) }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, app: &mut App, height: f32) -> bool {
        let mut checked = false;
        if let Some(result) = self.mcp_check.and_then(|id| app.responses.remove(&id)) {
            self.mcp_check = None;
            match result.ok().and_then(|v| serde_json::from_value::<factory_protocol::mcp::ProjectLocalMcps>(v).ok()) {
                Some(grants) => {
                    crate::mcp_settings::receive_project(app, self.project, grants);
                    checked = true;
                }
                None => self.error = Some(crate::tr!("MCP-Einstellungen konnten nicht geladen werden.").into()),
            }
        }
        if let Some(result) = self.read.and_then(|id|app.responses.get(&id)) {
            self.read = None;
            match result.as_ref().ok().and_then(|value|serde_json::from_value::<SessionOptions>(value.clone()).ok()) {
                Some(options) => {
                    self.loaded = true;
                    self.mcp_editable = options.mcp_editable;
                    self.model = Some(options.model);
                    self.reasoning = options.reasoning;
                    self.mcps = Some(options.optional_mcps);
                }
                None => self.error = Some(result.as_ref().err().map(|error| error.message.clone())
                    .unwrap_or_else(|| crate::tr!("Diese Session kann keine neuen Einstellungen annehmen.").into())),
            }
        }
        if let Some(result) = self.write.and_then(|id|app.responses.get(&id)) {
            if result.is_ok() { return true; }
            self.error = result.as_ref().err().map(|error| error.message.clone());
            self.write = None;
        }
        let blocked = design::offline(app.online).or(design::pending(self.write.is_some() || self.mcp_check.is_some() || pending(app,&self.path())));
        egui::ScrollArea::vertical().max_height((height-66.0).max(0.0)).show(ui, |ui| {
            if self.read.is_some() {crate::skeleton::show(ui, crate::skeleton::Kind::Form);}
            if let Some(error) = &self.error {ui.colored_label(RED,error);}
            if !self.loaded { return; }
            if self.initial.is_none() {ui.label(crate::tr!("Gilt ab dem nächsten OpenCode-Turn."));}
            match self.kind {
                OptionKind::Model => {
                    let before = self.model.clone();
                    design::settings_field(ui,crate::tr!("Modell"),|ui| {
                    if self.initial.is_some() {
                        crate::model_settings::choice(ui,"session-model",&app.models.ready_catalog(),&mut self.model,"Default",blocked);
                    } else if let Some(current) = self.model.clone() {
                        let catalog = app.models.ready_catalog();
                        let label = crate::model_settings::label(&catalog,&current);
                        crate::model_settings::choice(ui,"session-model",&catalog,&mut self.model,&label,blocked);
                        if self.model.is_none() { self.model = Some(current); }
                    }
                    });
                    let catalog = app.models.ready_catalog();
                    let selected = self.model.as_ref().or_else(||crate::model_settings::effective_implementer(app,self.project));
                    if before != self.model {
                        crate::model_settings::normalize_reasoning(&catalog,selected,&mut self.reasoning);
                    }
                    design::settings_field(ui,crate::tr!("Reasoning"),|ui| {
                        crate::model_settings::reasoning_choice(ui,"session-reasoning",&catalog,selected,&mut self.reasoning,blocked);
                    });
                },
                OptionKind::Mcps if self.mcp_editable => {
                    ui.add_enabled_ui(blocked.is_none(), |ui|crate::mcp_settings::task_choices(ui,app,self.project,&mut self.mcps));
                }
                OptionKind::Mcps => {ui.label(crate::tr!("Diese Session erlaubt keine MCP-Tools."));}
            }
        });
        if !self.loaded || matches!(self.kind, OptionKind::Mcps) && !self.mcp_editable {return false;}
        let bottom = ui.cursor().top() + design::SETTINGS_FOOTER_HEIGHT;
        let save = design::settings_footer(ui,bottom,|ui| design::button(ui,egui::Button::new(crate::tr!("Speichern")),blocked).clicked());
        if !save && !checked {return false;}
        if !checked && self.initial.is_none() && matches!(self.kind, OptionKind::Mcps) {
            self.mcp_check = Some(crate::model_settings::ephemeral(app, "GET",
                format!("/v1/projects/{}/mcp/local", self.project), Value::Null));
            return false;
        }
        crate::mcp_settings::reconcile_selection(app, self.project, &mut self.mcps);
        if let Some(id) = self.initial {
            if let Some(tab) = app.tabs.iter_mut().find(|t|t.direct_id == Some(id)) {
                match self.kind {
                    OptionKind::Model => {
                        tab.direct_options.model = self.model.clone();
                        tab.direct_options.reasoning = self.reasoning.clone();
                    },
                    OptionKind::Mcps => tab.direct_options.mcps = self.mcps.clone(),
                }
            }
            return true;
        }
        let change = match self.kind {
            OptionKind::Model => self.model.clone().map(|model|SessionOptionChange::Selection {model,reasoning:self.reasoning.clone()}),
            OptionKind::Mcps => self.mcps.clone().map(SessionOptionChange::OptionalMcps),
        };
        if let Some(change) = change {
            self.write = Some(app.write(self.kind.title(),"PUT",self.path(),json!(SetSessionOptions {request_id:RequestId::new(),change})));
        }
        false
    }
}

pub(crate) fn tab_controls(ui: &mut egui::Ui, app: &mut App, index: usize, direct: &Direct, prompt_blocked: bool,
    footer: &mut crate::dialogs::SessionPromptFooter) -> Option<u64> {
    app.snapshot.as_ref()?;
    if prompt_blocked || direct.state == DirectState::Archived { return None; }
    let selection = initial_choices(None, app, index, direct);
    let blocked = (direct.selection.is_none() && selection.is_none())
        .then_some(crate::tr!("Wähle einen verfügbaren Runner aus."));
    if direct.selection.is_none() {
        footer.details = app.session_execution_details(None, selection.as_ref(), direct.project_id);
    }
    let mut composer = app.session_prompts.remove(&direct.id)
        .unwrap_or_else(|| TaskDialog::session(app, direct.project_id, direct.id));
    let submitted = ui.push_id(direct.id, |ui| composer.show_prompt_in_session(ui, app, Some((blocked, selection)), None, None, footer)).inner;
    app.session_prompts.insert(direct.id, composer);
    submitted
}

pub(crate) fn intent_approval(ui: &mut egui::Ui, app: &mut App, question: &Question, intent: &DirectIntent) {
    let path = format!("/v1/questions/{}/answer", question.id);
    let supported = app.snapshot.as_ref().is_some_and(|s| server_supports(s, CAPABILITY));
    let blocked = design::offline(app.online).or(design::incompatible(!supported))
        .or(design::pending(pending(app, &path)));
    ui.group(|ui| {
        ui.label(egui::RichText::new(&intent.title).strong());
        crate::conversation::markdown(ui, app, &intent.prompt);
        ui.horizontal_wrapped(|ui| {
            let approve = if intent.enqueue { crate::tr!("Aufgabe einreihen") } else { crate::tr!("Entwurf speichern") };
            for (decision, label) in [("once", approve), ("reject", crate::tr!("Ablehnen"))] {
                let action = design::button(ui, egui::Button::new(label), blocked)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                #[cfg(test)]
                if decision == "once" {
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-chat-intent-confirm"), action.rect));
                }
                if action.clicked() {
                    app.write(label, "POST", path.clone(), json!(AnswerQuestion {
                        request_id: RequestId::new(), legacy_revision: None, answer: json!({"decision":decision}),
                    }));
                }
            }
        });
    });
}

pub(crate) fn saved_intent_link(ui: &mut egui::Ui, app: &mut App, ticket: TicketId, draft: bool) {
    let label = if draft { crate::tr!("Entwurf gespeichert. Öffnen") }
        else { crate::tr!("Intent gespeichert und eingereiht. Öffnen") };
    let action = ui.link(label);
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-chat-intent-open"), action.rect));
    if action.clicked() {
        if draft && app.snapshot.as_ref().is_some_and(|s| s.tickets.iter().any(|t| t.id == ticket)) {
            app.edit_task(ticket);
        } else {
            app.view_intent_run(ticket, None);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/directs/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/directs/deferred_release.rs"]
mod deferred_release_tests;
