use crate::{app::{App, AMBER, BLUE, GREEN, MUTED, PURPLE, RED}, design, dialogs::{Dialog,TaskDialog}, model::*};
use factory_core::*;
use factory_protocol::desktop_reads::{self, DirectsAttention, NavigationCounts};
use factory_protocol::{directs::*, models::ModelSelection, AnswerQuestion, Snapshot};
use serde_json::{json, Value};

#[derive(Default)]
pub(crate) struct Options {
    runner: Option<RunnerId>,
    pub(crate) model: Option<ModelSelection>,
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
    direct.reference.as_ref().map_or_else(|| title.to_owned(), |reference| format!("{reference} · {title}"))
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
        DirectsAttention::NeedsInput => Some(design::RowIndicator::Status(egui_phosphor::regular::QUESTION, PURPLE, crate::tr!("Eingabe nötig"))),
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

pub(crate) fn status(s: &Snapshot, direct: &Direct, online: bool, sending: bool, ended: bool) -> design::SessionTabStatus {
    let active = |label: &'static str| activity(label, BLUE, true);
    let input = || {
        let approval = s.questions.iter().any(|q| Some(q.command_id) == direct.current_command_id
            && matches!(q.state, QuestionState::Pending | QuestionState::Rejected)
            && q.external.kind == QuestionKind::Permission && !q.is_factory_handoff());
        activity(if approval { crate::tr!("Freigabe erforderlich") } else { crate::tr!("Deine Antwort erforderlich") }, PURPLE, false)
    };
    let failed = || activity(crate::tr!("Fehlgeschlagen"), RED, false);
    let wait = || activity(crate::tr!("Warte auf Runner-Verbindung …"), AMBER, false);
    if !online { return activity(crate::tr!("Keine Verbindung zur Factory."), AMBER, false); }
    if direct.state == DirectState::Archived { return activity(crate::tr!("Archiviert"), MUTED, false); }
    if sending { return active(crate::tr!("Wird gesendet …")); }
    if direct.decision_pending { return input(); }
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
    let idle = || activity(crate::tr!("Bereit"), GREEN, false);
    let Some(id) = direct.current_command_id else { return idle(); };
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
            Self::Release => crate::tr!("Release anlegen"),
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

pub(crate) fn action_link(ui: &mut egui::Ui, app: &mut App, direct: &Direct, message: &str, action: Action, brief: &str) {
    let key = (app.server.clone(), direct.id, message.to_owned());
    if app.settings.executed_direct_actions.contains(&key) {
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
                app.settings.executed_direct_actions.insert(key);
                app.backend.persist(app.settings.clone());
                crate::releases::open_new_from_direct(app, direct);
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
    let brief = app.tabs[index].archives.values().flatten()
        .filter_map(|entry| crate::conversation::direct_action(&entry.message).map(|(_, action, brief)| (entry, action, brief)))
        .filter(|(_, action, _)| *action == Action::FollowUp)
        .max_by_key(|(entry, _, _)| (entry.captured_unix_ms, entry.sequence))
        .map(|(_, _, brief)| brief.to_owned());
    if let Some(brief) = brief {
        if design::button(ui, egui::Button::new(Action::FollowUp.label()), design::offline(app.online)).clicked() {
            open_follow_up(app, direct.id, direct.project_id, None, brief);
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
    let width = viewport.width().min(420.0);
    let padding = ui.spacing().button_padding;
    let mcp_width = ui.painter().layout_no_wrap("MCPs".into(),
        egui::TextStyle::Button.resolve(ui.style()), MUTED).size().x + 2.0 * padding.x;
    let control_height = ui.text_style_height(&egui::TextStyle::Button).max(ui.spacing().icon_width)
        + 2.0 * padding.y;
    // Both dropdowns keep room for their value and caret. Stack the controls
    // when the transcript is too narrow for the full row.
    let stacked = width < 2.0 * 132.0 + mcp_width + 2.0 * GAP;
    let height = control_height.max(ui.spacing().interact_size.y);
    let hint_height = ui.text_style_height(&egui::TextStyle::Body);
    let controls_height = if stacked { 3.0 * height + 2.0 * GAP } else { height };
    let top = (viewport.center().y - (hint_height + GAP + controls_height) / 2.0).max(viewport.top());
    let rect = |x, y, w, h| egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
    let left = viewport.center().x - width / 2.0;
    let mut hint = ui.new_child(egui::UiBuilder::new().id_salt("direct-start-hint")
        .max_rect(rect(left, top, width, hint_height))
        .layout(egui::Layout::top_down(egui::Align::Center)));
    hint.add(egui::Label::new(egui::RichText::new(crate::tr!("Starte mit prompten ...")).color(MUTED)).truncate());

    let row_top = top + hint_height + GAP;
    let dropdown_width = if stacked { width.min(220.0) } else { (width - mcp_width - 2.0 * GAP) / 2.0 };
    let slots = if stacked {
        [dropdown_width, dropdown_width, mcp_width.min(width)].map(|w| (viewport.center().x - w / 2.0, w))
    } else {
        [(left, dropdown_width), (left + dropdown_width + GAP, dropdown_width), (left + width - mcp_width, mcp_width)]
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

fn initial_choices(controls: Option<[egui::Ui; 3]>, app: &mut App, index: usize, direct: &Direct) -> Option<DirectSelection> {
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
        if let Some([mut runner_ui, mut model_ui, mut mcps_ui]) = controls {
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
            crate::model_settings::choice_with_width(&mut model_ui, ("direct-model", direct.id),
                &app.models.ready_catalog(), &mut options.model, "Default", blocked, model_width);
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
            .map(|runner_id| DirectSelection { runner_id, model: options.model.clone(), optional_mcps: options.mcps.clone() });
        app.tabs[index].direct_options = options;
        selection
}

pub(crate) fn busy(s: &Snapshot, direct: &Direct) -> bool {
    direct.current_command_id.is_some_and(|id| s.commands.iter().find(|c| c.id == id)
        .is_none_or(|c| matches!(c.state, CommandState::Pending | CommandState::Accepted)))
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
    mcps: Option<Vec<String>>,
    error: Option<String>,
}

impl OptionsDialog {
    pub(crate) fn open(app: &mut App, index: usize, initial: Option<&Direct>, kind: OptionKind) -> Self {
        let tab = &app.tabs[index];
        let mut dialog = Self { kind, project:tab.project, initial:initial.map(|d|d.id),
             root:initial.map_or(tab.root,|d|d.root_command_id.unwrap_or(tab.root)), read:None, write:None, mcp_check:None,
            loaded:initial.is_some(),mcp_editable:true,model:tab.direct_options.model.clone(),mcps:tab.direct_options.mcps.clone(),error:None };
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
                OptionKind::Model => design::settings_field(ui,crate::tr!("Modell"),|ui| {
                    if self.initial.is_some() {
                        crate::model_settings::choice(ui,"session-model",&app.models.ready_catalog(),&mut self.model,"Default",blocked);
                    } else if let Some(current) = self.model.clone() {
                        let catalog = app.models.ready_catalog();
                        let label = crate::model_settings::label(&catalog,&current);
                        crate::model_settings::choice(ui,"session-model",&catalog,&mut self.model,&label,blocked);
                        if self.model.is_none() { self.model = Some(current); }
                    }
                }),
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
                    OptionKind::Model => tab.direct_options.model = self.model.clone(),
                    OptionKind::Mcps => tab.direct_options.mcps = self.mcps.clone(),
                }
            }
            return true;
        }
        let change = match self.kind {
            OptionKind::Model => self.model.clone().map(SessionOptionChange::Model),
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
    let s = app.snapshot.clone()?;
    if prompt_blocked || direct.state == DirectState::Archived { return None; }
    let busy = busy(&s,direct);
    let selection = initial_choices(None, app, index, direct);
    let blocked = design::pending(lifecycle_pending(app, direct))
        .or((busy && !durable_prompt_queue(&s, direct)
            && !direct.root_command_id.is_some_and(|root| app.native_prompt_queue(root)))
            .then_some(crate::tr!("In dieser Session läuft noch ein Auftrag.")))
        .or((direct.selection.is_none() && selection.is_none()).then_some(crate::tr!("Wähle einen verfügbaren Runner aus.")));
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
mod tests {
    use super::*;

    #[test]
    fn session_options_initial_read_uses_form_skeleton_and_failure_removes_it() {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut dialog = OptionsDialog {
            kind: OptionKind::Model, project: app.settings.project.unwrap(), initial: None,
            root: CommandId::new(), read: Some(900), write: None, mcp_check: None,
            loaded: false, mcp_editable: true, model: None, mcps: None, error: None,
        };
        let mut draw = |app: &mut App| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 720.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| { dialog.show(ui, app, 600.0); });
        });
        let fields = |output: &egui::FullOutput| output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect) if rect.rect.height() == 32.0)).count();
        assert!(fields(&draw(&mut app)) >= 3);
        app.responses.insert(900, Err(crate::backend::Failure {
            message: "HTTP 503".into(), uncertain: false,
        }));
        assert_eq!(fields(&draw(&mut app)), 0);
    }

    fn unused_chat(app: &mut App) -> Direct {
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(EMPTY_DELETE_CAPABILITY.into());
        let direct: Direct = serde_json::from_value(json!({
            "id":CommandId::new(), "project_id":snapshot.projects[0].id,
            "state":"open", "created_unix_ms":1, "stream_id":null, "selection":null,
            "root_command_id":null, "current_command_id":null, "preparation_failed":false
        })).unwrap();
        snapshot.directs.push(direct.clone());
        app.open_direct(&direct);
        direct
    }

    #[test]
    fn unused_chat_is_deleted_once_when_leaving_or_closing_its_tab() {
        for close in [false, true] {
            let mut app = crate::tests::fixture();
            let direct = unused_chat(&mut app);
            leave_unused_chat(&mut app);
            assert!(app.settings.pending.is_empty(), "opening a chat must not delete it");
            if close { app.tabs.clear(); }
            app.active_tab = 0;
            leave_unused_chat(&mut app);
            leave_unused_chat(&mut app);
            assert_eq!(app.settings.pending.len(), 1);
            let request = &app.settings.pending[0];
            assert_eq!(request.method, "DELETE");
            assert_eq!(request.path, format!("/v1/directs/{}", direct.id));
            assert_eq!(request.body["only_if_empty"], true);
        }
    }

    #[test]
    fn leaving_chat_preserves_drafts_pending_prompts_and_concurrent_work() {
        for protection in ["draft", "saved draft", "image", "file", "pending", "work"] {
            let mut app = crate::tests::fixture();
            let direct = unused_chat(&mut app);
            let mut composer = TaskDialog::session(&app, direct.project_id, direct.id);
            if protection == "draft" || protection == "saved draft" {
                composer.draft.prompt = " ".into();
            }
            if protection == "image" {
                composer.draft.images.push(PromptImage {name:"picture.png".into(), mime:"image/png".into(), data:"".into()});
            }
            if protection == "file" {
                composer.draft.files.push(PromptFile {name:"input.txt".into(), mime:"text/plain".into(), data:"".into()});
            }
            if protection == "saved draft" {
                composer.persist(&mut app);
            } else {
                app.session_prompts.insert(direct.id, composer);
            }
            leave_unused_chat(&mut app);
            if protection == "pending" {
                app.write("prompt", "POST", format!("/v1/directs/{}/prompt", direct.id),
                    json!({"request_id":RequestId::new(), "prompt":"hello"}));
            }
            if protection == "work" {
                std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.iter_mut()
                    .find(|d| d.id == direct.id).unwrap().current_command_id = Some(CommandId::new());
            }
            app.active_tab = 0;
            leave_unused_chat(&mut app);
            assert!(app.settings.pending.iter().all(|r| r.method != "DELETE"), "{protection}");
        }
    }

    #[test]
    fn guarded_delete_receipt_keeps_chat_that_received_work() {
        let mut app = crate::tests::fixture();
        let mut direct = unused_chat(&mut app);
        leave_unused_chat(&mut app);
        app.active_tab = 0;
        leave_unused_chat(&mut app);
        let request = app.settings.pending[0].id;
        direct.current_command_id = Some(CommandId::new());
        app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
        app.receive();
        assert!(app.snapshot.as_ref().unwrap().directs.iter().any(|d| d.id == direct.id));
        assert!(app.tabs.iter().any(|t| t.direct_id == Some(direct.id)));
        assert!(app.settings.pending.is_empty());
    }

    #[test]
    fn deleting_active_unused_chat_does_not_schedule_another_delete() {
        for guarded in [false, true] {
            let mut app = crate::tests::fixture();
            let direct = unused_chat(&mut app);
            leave_unused_chat(&mut app);
            let request = app.write("delete", "DELETE", format!("/v1/directs/{}", direct.id),
                json!(DeleteDirect { request_id: RequestId::new(), only_if_empty: guarded }));
            app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
            app.receive();
            leave_unused_chat(&mut app);
            leave_current_chat(&mut app);
            assert!(app.settings.pending.is_empty(), "deleted chat must not be deleted again");
            assert!(!app.tabs.iter().any(|tab| tab.direct_id == Some(direct.id)));
        }
    }

    #[test]
    fn leaving_unused_chat_with_pending_delete_does_not_duplicate_request() {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        leave_unused_chat(&mut app);
        app.write("delete", "DELETE", format!("/v1/directs/{}", direct.id),
            json!(DeleteDirect { request_id: RequestId::new(), only_if_empty: false }));
        app.active_tab = 0;
        leave_unused_chat(&mut app);
        assert_eq!(app.settings.pending.len(), 1);
    }

    #[test]
    fn scoped_read_omitting_active_chat_does_not_count_as_navigation() {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        leave_unused_chat(&mut app);
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.clear();
        leave_unused_chat(&mut app);
        assert!(app.settings.pending.is_empty());
        app.active_tab = 0;
        leave_unused_chat(&mut app);
        assert_eq!(app.settings.pending[0].path, format!("/v1/directs/{}", direct.id));
    }

    #[test]
    fn closing_window_discards_untouched_chat_but_preserves_draft() {
        for draft in [false, true] {
            let mut app = crate::tests::fixture();
            let direct = unused_chat(&mut app);
            if draft {
                let mut composer = TaskDialog::session(&app, direct.project_id, direct.id);
                composer.draft.prompt = "continue later".into();
                app.session_prompts.insert(direct.id, composer);
            }
            leave_current_chat(&mut app);
            assert_eq!(app.settings.pending.iter().any(|r| r.method == "DELETE"), !draft);
        }
    }

    #[test]
    fn failed_seeded_chat_creation_keeps_retry_context_only_for_delivery_retries() {
        for uncertain in [false, true] {
            let mut app = crate::tests::fixture();
            let project = app.settings.project.unwrap();
            create_with_prompt(&mut app, project, "Fix\nlog".into());
            let request = app.chat_creation.unwrap().0;
            app.backend.emit_for_test(crate::backend::Event::Request(request,
                Err(crate::backend::Failure { message: "connection failed".into(), uncertain })));
            app.receive();
            assert_eq!(app.settings.pending_chat_prompts.contains_key(&request), uncertain);
            assert_eq!(app.settings.pending.iter().any(|r| r.id == request), uncertain);
        }
    }

    #[test]
    fn seeded_chat_survives_navigation_and_restores_editable_prompt_without_sending() {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        app.tabs.clear();
        app.active_tab = 0;
        create_with_prompt(&mut app, direct.project_id, "Fix the cause\n\ncomplete log".into());
        let request = app.chat_creation.unwrap().0;
        let saved: crate::persistence::Settings =
            serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
        assert_eq!(saved.pending_chat_prompts[&request], "Fix the cause\n\ncomplete log");
        app.set_page(Page::Tasks);
        app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
        app.receive();
        assert!(app.settings.pending_chat_prompts.is_empty());
        let composer = TaskDialog::session(&app, direct.project_id, direct.id);
        assert_eq!(composer.draft.prompt, "Fix the cause\n\ncomplete log");
        assert!(!app.settings.pending.iter().any(|r| r.method == "DELETE" || r.path.ends_with("/prompt")));
    }

    #[test]
    fn creation_confirmed_after_navigation_is_discarded_instead_of_reopened() {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        app.tabs.clear();
        app.active_tab = 0;
        app.set_page(Page::Sessions);
        create(&mut app, direct.project_id);
        let request = app.chat_creation.unwrap().0;
        app.set_page(Page::Tasks);
        app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
        app.receive();
        assert!(app.tabs.is_empty());
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(app.settings.pending[0].body["only_if_empty"], true);
    }

    #[test]
    fn chat_intent_and_draft_confirmations_only_submit_the_requested_save() {
        for enqueue in [false, true] {
            let mut app = crate::tests::fixture();
            app.online = true;
            let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.push(CAPABILITY.into());
            let mut question = snapshot.questions[0].clone();
            question.external.kind = QuestionKind::Permission;
            question.external.payload = json!({"action":INTENT_APPROVAL,
                "metadata":{"direct_intent":{"title":"Suche","prompt":"Nach Datum sortieren","enqueue":enqueue}}});
            let intent = DirectIntent::from_permission(&question.external).unwrap();
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0))),
                events, ..Default::default()
            }, |ctx| { egui::CentralPanel::default().show(ctx, |ui| intent_approval(ui, app, &question, &intent)); });
            let output = draw(&mut app, vec![]);
            let mut text = vec![];
            for shape in &output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
            assert!(text.iter().any(|s| s.contains(if enqueue { "Intent einreihen" } else { "Entwurf speichern" })), "{text:?}");
            assert!(text.iter().all(|s| !s.contains("gespeichert")));
            assert!(app.settings.pending.is_empty());
            let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-chat-intent-confirm")).unwrap());
            let _ = draw(&mut app, crate::tests::click_events(rect.center()));
            assert_eq!(app.settings.pending.len(), 1);
            assert_eq!(app.settings.pending[0].path, format!("/v1/questions/{}/answer", question.id));
            assert_eq!(app.settings.pending[0].body["answer"], json!({"decision":"once"}));
        }
    }

    #[test]
    fn saved_chat_intents_and_drafts_have_visible_open_actions() {
        for draft in [false, true] {
            let mut app = crate::tests::fixture();
            app.online = true;
            let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.retain(|c| c != factory_protocol::desktop_reads::CAPABILITY);
            let ticket = &mut snapshot.tickets[0];
            ticket.draft = draft;
            ticket.status = if draft { TicketState::Draft } else { TicketState::Backlog };
            let id = ticket.id;
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui|
                    saved_intent_link(ui, app, id, draft));
            });
            let output = draw(&mut app, vec![]);
            let mut text = vec![];
            for shape in &output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
            let expected = if draft { "Entwurf gespeichert. Öffnen" } else { "Intent gespeichert und eingereiht. Öffnen" };
            assert!(text.iter().any(|s| s.contains(expected)), "{text:?}");
            let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-chat-intent-open")).unwrap());
            let _ = draw(&mut app, crate::tests::click_events(rect.center()));
            if draft {
                assert!(matches!(app.dialog, Some(Dialog::TaskEditing { id: opened, .. }) if opened == id));
            } else {
                assert!(app.tabs.iter().any(|tab| tab.intent == Some(id)));
            }
        }
    }

    #[test]
    fn engineer_starts_on_factory_with_all_runners_offline_and_no_checkout_binding() {
        let mut app=crate::tests::fixture();
        let snapshot=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(factory_protocol::releases::FACTORY_ENGINEER_CAPABILITY.into());
        for runner in &mut snapshot.runners {runner.connection=ConnectionState::Unreachable;}
        snapshot.projects[0].runner_bindings.clear();
        let direct=Direct { queue_wait: None, decision_pending: false,
            reference:None,release_agent:true,id:CommandId::new(),project_id:snapshot.projects[0].id,
            state:DirectState::Open,created_unix_ms:1,stream_id:None,selection:None,
            root_command_id:None,current_command_id:None,preparation_failed:false,
        };
        snapshot.directs.push(direct.clone());
        app.open_direct(&direct);
        let index=app.active_tab-1;
        app.tabs[index].direct_options.runner=Some(RunnerId::new());
        let selection=initial_choices(None,&mut app,index,&direct).unwrap();
        assert_eq!(selection.runner_id.to_string(),FACTORY_EXECUTOR_ID);
        assert!(app.snapshot.as_ref().unwrap().projects[0].runner_bindings.is_empty());
    }

    #[test]
    fn new_chat_can_select_a_server_runner_without_checkout_binding() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        let project_id = snapshot.projects[0].id;
        let source = snapshot.runners[0].id;
        snapshot.runners[0].connection = ConnectionState::Online;
        snapshot.runners[0].opencode = OpenCodeStatus::Ready { version: "2.4.1".into() };
        snapshot.runners[0].capabilities.push(CAPABILITY.into());
        let mut server = snapshot.runners[0].clone();
        server.id = RunnerId::new();
        server.name = "Hetzner".into();
        server.location = RunnerLocation::Server;
        let server_id = server.id;
        snapshot.runners.push(server);
        snapshot.projects[0].runner_bindings = [(source, ProjectLocation {
            repository_path: "/laptop/project".into(), service_registration: String::new(),
        })].into();
        let direct = Direct { queue_wait: None, decision_pending: false,
            reference: None, release_agent: false,
            id: CommandId::new(), project_id, state: DirectState::Open,
            created_unix_ms: 1, stream_id: None, selection: None,
            root_command_id: None, current_command_id: None, preparation_failed: false,
        };
        snapshot.directs.push(direct.clone());
        app.open_direct(&direct);
        let index = app.active_tab - 1;
        app.tabs[index].direct_options.runner = Some(server_id);
        let selected = initial_choices(None, &mut app, index, &direct).expect("unbound server is selectable");
        assert_eq!(selected.runner_id, server_id);
        assert!(!app.snapshot.as_ref().unwrap().projects[0].runner_bindings.contains_key(&server_id));

        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).runners.last_mut().unwrap().connection = ConnectionState::Unreachable;
        assert!(initial_choices(None, &mut app, index, &direct).is_none());
        let runner = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).runners.last_mut().unwrap();
        runner.connection = ConnectionState::Online;
        runner.opencode = OpenCodeStatus::Unavailable;
        assert!(initial_choices(None, &mut app, index, &direct).is_none());
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).runners.last_mut().unwrap().opencode =
            OpenCodeStatus::Ready { version: "2.4.1".into() };
        assert!(initial_choices(None, &mut app, index, &Direct { release_agent: true, ..direct }).is_none(),
            "Engineer still requires a ready target checkout");
    }

    #[test]
    fn failed_native_turn_is_not_input_needed_and_missing_scoped_commands_do_not_lock_deletion() {
        let mut app = crate::tests::fixture();
        app.online = true;
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot.server_capabilities.extend([DELETE_CAPABILITY.into(), ARCHIVE_CAPABILITY.into()]);
        let command = &mut snapshot.commands[0];
        command.agent_spec.as_mut().unwrap().role = ROLE.into();
        command.state = CommandState::Accepted;
        command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let command_id = command.id;
        let direct = Direct { queue_wait: None, decision_pending: false,
            reference: None, release_agent: false,
            id: CommandId::new(), project_id: snapshot.projects[0].id, state: DirectState::Open,
            created_unix_ms: 1, stream_id: Some(command.stream_id),
            selection: Some(DirectSelection { runner_id: command.runner_id, model: None, optional_mcps: None }),
            root_command_id: Some(command_id), current_command_id: Some(command_id), preparation_failed: false,
        };
        snapshot.directs.push(direct.clone());
        app.open_direct(&direct);
        let index = app.active_tab - 1;
        let entry = |sequence, message| std::sync::Arc::new(factory_core::ArchivedMessage {
            sequence, sample_revision: 1, captured_unix_ms: sequence, message,
        });
        app.tabs[index].archives.insert(command_id, vec![
            entry(1, json!({"type":"user"})),
            entry(2, json!({"type":"idle","outcome":"failed","error":{"message":"Expected JSON value"}})),
        ]);
        assert!(app.top_tab_status(index).working,"Loading an archived failure cannot change live activity");
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state=CommandState::Failed;
        let failed = app.top_tab_status(index);
        assert_eq!(failed.label.as_deref(), Some(crate::tr!("Fehlgeschlagen")));
        assert_eq!(failed.color, RED);
        assert!(!failed.working);
        app.tabs[index].archives.get_mut(&command_id).unwrap().push(entry(3, json!({"type":"user"})));
        assert!(!app.top_tab_status(index).working, "Loading a user message cannot restart a failed execution");
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state=CommandState::Accepted;
        assert!(app.top_tab_status(index).working);

        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.clear();
        let snapshot = app.snapshot.as_deref().unwrap();
        assert!(delete_blocker(&app, snapshot, &direct).is_none());
        assert!(archive_blocker(&app, snapshot, &direct).is_none());
        confirm_delete(&mut app, &direct);
        assert!(matches!(app.dialog, Some(Dialog::Form(ref form)) if form.method == "DELETE"));
    }

    #[test]
    fn chat_attention_and_connection_waits_are_not_normal_prompt_activity() {
        let mut app = crate::tests::fixture();
        let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.commands[0].state = CommandState::Accepted;
        s.commands[0].result = None;
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let command = &s.commands[0];
        let direct = Direct { queue_wait: None, decision_pending: false, reference: None, release_agent: false,
            id: CommandId::new(), project_id: s.projects[0].id, state: DirectState::Open, created_unix_ms: 1,
            stream_id: Some(command.stream_id), selection: None, root_command_id: Some(command.id),
            current_command_id: Some(command.id), preparation_failed: false };
        let runner = command.runner_id;
        s.session_states.insert(command.id, factory_protocol::interactive::InteractiveState::Working);
        s.runners.iter_mut().find(|r| r.id == runner).unwrap().connection = ConnectionState::Unreachable;
        let waiting = status(s, &direct, true, false, false);
        assert_eq!((waiting.label.as_deref(), waiting.color, waiting.working),
            (Some(crate::tr!("Warte auf Runner-Verbindung …")), AMBER, false));
        let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
        question.command_id = s.commands[0].id;
        question.state = QuestionState::Pending;
        question.external.kind = QuestionKind::Permission;
        question.external.payload = serde_json::json!({});
        s.questions.push(question);
        s.session_states.insert(s.commands[0].id, factory_protocol::interactive::InteractiveState::NeedsInput);
        let approval = status(s, &direct, true, false, false);
        assert_eq!((approval.label.as_deref(), approval.color, approval.working),
            (Some(crate::tr!("Freigabe erforderlich")), PURPLE, false));
        s.questions[0].external.kind = QuestionKind::Form;
        assert_eq!(status(s, &direct, true, false, false).label.as_deref(),
            Some(crate::tr!("Deine Antwort erforderlich")));
    }

    #[test]
    fn completed_answer_preserves_server_decision_until_handled() {
        let mut app = crate::tests::fixture();
        let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.commands[0].state = CommandState::Succeeded;
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        let command = &s.commands[0];
        let mut direct = Direct {
            queue_wait: None, decision_pending: true, reference: None, release_agent: false,
            id: CommandId::new(), project_id: s.projects[0].id, state: DirectState::Open,
            created_unix_ms: 1, stream_id: Some(command.stream_id), selection: None,
            root_command_id: Some(command.id), current_command_id: Some(command.id), preparation_failed: false,
        };
        assert_eq!(status(s, &direct, true, false, true).label.as_deref(), Some(crate::tr!("Deine Antwort erforderlich")));
        assert!(!status(s, &direct, true, false, true).working);
        direct.decision_pending = false;
        assert_eq!(status(s, &direct, true, false, true).label.as_deref(), Some(crate::tr!("Bereit")));
    }

    #[test]
    fn follow_up_link_can_be_reopened_after_closing_without_confirmation() {
        let mut app = crate::tests::fixture();
        let direct = Direct {
            queue_wait: None, decision_pending: true, reference: None, release_agent: false,
            id: CommandId::new(), project_id: app.settings.project.unwrap(), state: DirectState::Open,
            created_unix_ms: 1, stream_id: None, selection: None,
            root_command_id: None, current_command_id: None, preparation_failed: false,
        };
        let key = (app.server.clone(), direct.id, "answer".to_owned());
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let mut draw = |events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui|
                    action_link(ui, &mut app, &direct, "answer", Action::FollowUp, "Brief"));
            });
            let frame = draw(vec![]);
            let pos = frame.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == Action::FollowUp.label() =>
                    Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            }).expect("available follow-up link");
            let click = |pressed| egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
            };
            draw(vec![egui::Event::PointerMoved(pos), click(true)]);
            draw(vec![click(false)]);
            assert!(matches!(app.dialog, Some(Dialog::Task(ref task)) if task.direct_action.as_ref() == Some(&key)));
            assert!(!app.settings.executed_direct_actions.contains(&key));
            assert!(app.settings.pending.is_empty());
            assert!(app.settings.pending_direct_actions.is_empty());
            app.dialog = None;
            app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
        }
    }

    #[test]
    fn executed_action_stays_disabled_after_settings_reload() {
        let mut app = crate::tests::fixture();
        let direct = Direct {
            queue_wait: None, decision_pending: true, reference: None, release_agent: false,
            id: CommandId::new(), project_id: app.settings.project.unwrap(), state: DirectState::Open,
            created_unix_ms: 1, stream_id: None, selection: None,
            root_command_id: None, current_command_id: None, preparation_failed: false,
        };
        let key = (app.server.clone(), direct.id, "answer".to_owned());
        app.settings.executed_direct_actions.insert(key.clone());
        app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
        assert!(app.settings.executed_direct_actions.contains(&key));
        let ctx = egui::Context::default();
        let mut draw = |events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui|
                action_link(ui, &mut app, &direct, "answer", Action::FollowUp, "Brief"));
        });
        let frame = draw(vec![]);
        let pos = frame.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains(crate::tr!("[ausgeführt]")) =>
                Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        }).expect("executed action label");
        let click = |pressed| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        draw(vec![egui::Event::PointerMoved(pos), click(true)]);
        let clicked = draw(vec![click(false)]);
        assert!(app.dialog.is_none());
        assert!(!clicked.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
    }

    #[test]
    fn a_completed_direct_answer_can_open_an_editable_follow_up_without_a_request() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let direct = CommandId::new();
        let brief = "Suche verbessern\n\nErgebnisliste nach Datum sortieren.";
        let link = "[Folge-Intent erstellen](yoloforge://direct/follow-up)";
        let reply = |role: &str, finish: &str, body: &str| json!({
            "type":role, "finish":finish, "content":[{"type":"text", "text":body}]
        });
        let text = format!("{brief}\n\n{link}");
        let value = reply("assistant", "stop", &text);
        let (_, action, prefill) = crate::conversation::direct_action(&value).unwrap();
        assert_eq!(action, Action::FollowUp);
        assert_eq!(prefill, brief);
        assert!(crate::conversation::direct_action(&reply("user", "stop", &text)).is_none());
        assert!(crate::conversation::direct_action(&reply("assistant", "tool-calls", &text)).is_none());
        assert!(suggestion(&format!("```md\n{brief}\n\n{link}")).is_none());
        assert!(suggestion(&format!("{brief}\n{link}")).is_none());
        assert_eq!(suggestion("Bereit.\n\n[Release anlegen](yoloforge://direct/release)"), Some((Action::Release, "Bereit.")));
        open_follow_up(&mut app, direct, project, None, prefill.into());
        assert!(matches!(app.dialog, Some(Dialog::Task(ref task)) if task.draft.prompt == brief
            && task.draft.project == project && task.direct_conversion == Some((direct, None, false))
            && task.draft.include_project_knowledge));
        assert!(app.in_flight.is_empty());
        assert!(app.settings.pending.is_empty());
    }

    #[test]
    fn legacy_directs_indicator_prioritizes_input_in_the_selected_project() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        let command = &mut s.commands[0];
        command.agent_spec.as_mut().unwrap().role = ROLE.into();
        command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let manual = Direct { queue_wait: None, decision_pending: false,
            reference: None,
            release_agent: false,
            id: CommandId::new(), project_id: project, state: DirectState::Open,
            created_unix_ms: 1, stream_id: Some(command.stream_id), selection: None,
            root_command_id: Some(command.id), current_command_id: Some(command.id), preparation_failed: false,
        };
        s.directs.extend([
            manual.clone(),
            Direct { id: CommandId::new(), state: DirectState::Archived, current_command_id: None, ..manual.clone() },
            Direct { id: CommandId::new(), project_id: ProjectId::new(), current_command_id: None, ..manual.clone() },
            Direct { id: CommandId::new(), release_agent: true, current_command_id: None, ..manual.clone() },
        ]);
        let indicator = |s: &Snapshot| navigation_indicator(s, project, true, None);
        assert!(matches!(indicator(s), Some(design::RowIndicator::Activity(BLUE, _))));
        assert!(navigation_badges(s, project, true, None).is_empty());
        s.directs.push(Direct { id: CommandId::new(), current_command_id: None, ..manual });
        assert!(matches!(indicator(s), Some(design::RowIndicator::Activity(BLUE, _))),
            "An idle chat must not mask another chat's work");
        s.directs.pop();
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
        assert!(matches!(indicator(s), Some(design::RowIndicator::Status(_, PURPLE, _))));
        let mut other = s.commands[0].clone();
        other.id = CommandId::new();
        other.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        s.directs.push(Direct { id: CommandId::new(), current_command_id: Some(other.id), ..s.directs[0].clone() });
        s.commands.push(other);
        assert!(matches!(indicator(s), Some(design::RowIndicator::Activity(PURPLE, _))));
        s.directs.pop();
        s.commands.pop();
        s.commands[0].state = CommandState::Succeeded;
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        assert!(indicator(s).is_none());
        assert_eq!(navigation_badges(s, project, true, None), vec![(1, MUTED)]);
        assert!(navigation_indicator(s, project, false, None).is_none());
        s.directs.clear();
        assert!(navigation_badges(s, project, true, None).is_empty());
    }

    #[test]
    fn indexed_chat_badge_uses_project_total_and_hides_zero_or_missing_totals() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.push(desktop_reads::CAPABILITY.into());
        let mut counts = NavigationCounts {
            project_id: project, directs_attention: Some(DirectsAttention::Idle),
            directs_open: Some(42), ..Default::default()
        };
        assert_eq!(navigation_badges(s, project, true, Some(&counts)), vec![(42, MUTED)]);
        assert!(navigation_badges(s, ProjectId::new(), true, Some(&counts)).is_empty());
        for attention in [DirectsAttention::Working, DirectsAttention::NeedsInput, DirectsAttention::WorkingNeedsInput] {
            counts.directs_attention = Some(attention);
            assert!(navigation_badges(s, project, true, Some(&counts)).is_empty());
        }
        counts.directs_attention = Some(DirectsAttention::Idle);
        for total in [Some(0), None] {
            counts.directs_open = total;
            assert!(navigation_badges(s, project, true, Some(&counts)).is_empty());
        }
    }

    #[test]
    fn directs_list_excludes_intent_work_and_plus_opens_the_confirmed_direct() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        let worker = snapshot.commands[0].session_root();
        snapshot.server_capabilities.push(CAPABILITY.into());
        let manual = Direct { queue_wait: None, decision_pending: false,
            reference: None,
            release_agent: false,
            id: CommandId::new(), project_id: project, state: DirectState::Open,
            created_unix_ms: 1, stream_id: None, selection: None,
            root_command_id: None, current_command_id: None, preparation_failed: false,
        };
        let archived = Direct { id: CommandId::new(), state: DirectState::Archived, ..manual.clone() };
        snapshot.directs.extend([manual.clone(), archived.clone(),
            Direct { id: CommandId::new(), project_id: ProjectId::new(), ..manual.clone() }]);
        app.set_page(Page::Sessions);
        crate::i18n::set_language(crate::i18n::Language::German);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0))),
            events,
            ..Default::default()
        }, |ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); });
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let mut text = Vec::new();
        for shape in draw(&mut app, vec![]).shapes {
            crate::tests::shape_text(&shape.shape, &mut text);
        }
        assert!(text.iter().any(|line| line == "+ Chat"), "{text:?}");
        assert!(text.iter().any(|line| line == "Chats durchsuchen..."), "{text:?}");
        let rect = |name, id| ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((name, id))));
        assert!(rect("test-session-row-open", worker).is_none());
        assert!(rect("test-manual-session-card", manual.id).is_some());
        assert!(rect("test-manual-session-card", archived.id).is_none());
        let add = || ctx.data_mut(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-session-add-manual"))).unwrap();
        assert!(add().1);
        let _ = draw(&mut app, crate::tests::click_events(add().0.center()));
        let request = app.settings.pending.iter().find(|r| r.path == "/v1/directs").unwrap();
        assert_eq!(request.body["project_id"], json!(project));
        let request_id = request.id;
        let _ = draw(&mut app, vec![]);
        assert!(!add().1);
        // Scoped reads can omit the current command. Both lifecycle buttons
        // must still reach their confirmation and the server-side guard.
        let created = Direct { id: CommandId::new(), current_command_id: Some(CommandId::new()), ..manual };
        app.backend.emit_for_test(crate::backend::Event::Request(request_id, Ok(json!(created))));
        app.receive();
        assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(created.id));
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let trash_center = || ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-trash"))).unwrap().center();
        let archive_button = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-direct-archive"))).unwrap();
        assert_ne!(trash_center(), archive_button().0.center());
        assert!(!archive_button().1);
        let label = crate::tr!("Chat löschen");
        let reason = crate::tr!("Funktion deaktiviert: Serverversion inkompatibel");
        let text = crate::tests::hover_frame_text(&ctx, trash_center(), |events| draw(&mut app, events));
        assert_eq!(text.iter().filter(|line| line.as_str() == reason).count(), 1, "{text:?}");
        assert!(!text.iter().any(|line| line == label), "{text:?}");
        let _ = draw(&mut app, crate::tests::click_events(trash_center()));
        assert!(app.dialog.is_none());

        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.extend([DELETE_CAPABILITY.into(), ARCHIVE_CAPABILITY.into()]);
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        assert!(archive_button().1);
        let _ = draw(&mut app, crate::tests::click_events(archive_button().0.center()));
        let path = format!("/v1/directs/{}/archive", created.id);
        assert!(matches!(app.dialog,Some(Dialog::Form(ref form)) if form.path == path));
        assert!(!app.settings.pending.iter().any(|r| r.path == path));
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let confirm = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-archive-confirm"))).unwrap();
        let _ = draw(&mut app, crate::tests::click_events(confirm.center()));
        let request = app.settings.pending.iter().find(|r| r.path == path).unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.body["archived"], json!(true));
        let request_id = request.id;
        let created = Direct { state: DirectState::Archived, ..created };
        app.backend.emit_for_test(crate::backend::Event::Request(request_id, Ok(json!(created))));
        app.receive();
        assert_eq!(app.snapshot.as_ref().unwrap().directs.iter().find(|d| d.id == created.id).unwrap().state, DirectState::Archived);
        assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(created.id));
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let text = crate::tests::hover_frame_text(&ctx, trash_center(), |events| draw(&mut app, events));
        assert_eq!(text.iter().filter(|line| line.as_str() == label).count(), 1, "{text:?}");
        assert!(!text.iter().any(|line| line == reason), "{text:?}");
        let _ = draw(&mut app, crate::tests::click_events(trash_center()));
        assert!(matches!(app.dialog,Some(Dialog::Form(ref form)) if form.method == "DELETE"));
        assert!(!app.settings.pending.iter().any(|r| r.method == "DELETE"));
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let confirm = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-delete-confirm"))).unwrap();
        let _ = draw(&mut app, crate::tests::click_events(confirm.center()));
        let deletion = app.settings.pending.iter().find(|r| r.method == "DELETE").unwrap();
        assert_eq!(deletion.path, format!("/v1/directs/{}", created.id));
        let first_key = deletion.body["request_id"].clone();
        let deletion = deletion.id;
        let reason = "Warte, bis der laufende OpenCode-Turn beendet ist.";
        app.backend.emit_for_test(crate::backend::Event::Request(deletion, Err(crate::backend::Failure {
            message: reason.into(), uncertain: false,
        })));
        app.receive();
        assert!(app.notices.iter().any(|notice| notice.0 == reason && notice.2 == crate::app::ToastKind::Error));
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        assert!(matches!(app.dialog, Some(Dialog::Form(ref form)) if form.request.is_none()));
        let confirm = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-delete-confirm"))).unwrap();
        let _ = draw(&mut app, crate::tests::click_events(confirm.center()));
        let retry = app.settings.pending.iter().find(|r| r.method == "DELETE").unwrap();
        assert_ne!(retry.body["request_id"], first_key);
        let deletion = retry.id;
        app.backend.emit_for_test(crate::backend::Event::Request(deletion, Ok(json!(created))));
        app.receive();
        assert!(app.tabs.iter().all(|tab| tab.direct_id != Some(created.id)));
        assert!(app.snapshot.as_ref().unwrap().directs.iter().all(|direct| direct.id != created.id));
        app.sessions_closed = true;
        let _ = draw(&mut app, vec![]);
        assert!(rect("test-manual-session-card", archived.id).is_some());
    }

    #[test]
    fn navigation_plus_buttons_use_primary_fill_and_hover_above_the_row() {
        use crate::design::{primary_action_fill, primary_action_hover_fill, HOVER_FILL};

        let mut app = crate::tests::fixture();
        app.online = true;
        app.set_page(Page::Tasks);
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(CAPABILITY.into());
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = draw(&mut app, vec![]);
        let idle = draw(&mut app, vec![]);
        // The sidebar scrollbar can still change the row width between frames.
        // Match each output against the geometry recorded while drawing it.
        let geometry = || ctx.data(|d| (
            d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", Page::Sessions))).unwrap(),
            d.get_temp::<egui::Rect>(egui::Id::new(("test-navigation-action", crate::tr!("+ Chat")))).unwrap(),
        ));
        let has_fill = |output: &egui::FullOutput, rect: egui::Rect, fill| {
            output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                if r.fill == fill && r.rect.center().distance(rect.center()) < 1.0))
        };

        let (row, plus) = geometry();
        let intent_plus = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-navigation-action", crate::tr!("+ Intent"))))).unwrap();
        assert!(row.contains_rect(plus));
        assert!(has_fill(&idle, plus, primary_action_fill()));
        assert!(has_fill(&idle, intent_plus, primary_action_fill()));
        assert!(!has_fill(&idle, row, HOVER_FILL));
        assert!(!has_fill(&idle, plus, primary_action_hover_fill()));
        let row_hover = draw(&mut app, vec![egui::Event::PointerMoved(row.center())]);
        let (row, plus) = geometry();
        assert!(has_fill(&row_hover, row, HOVER_FILL));
        assert!(has_fill(&row_hover, plus, primary_action_fill()));
        let plus_hover = draw(&mut app, vec![egui::Event::PointerMoved(plus.center())]);
        let (row, plus) = geometry();
        assert!(has_fill(&plus_hover, row, HOVER_FILL));
        let hover = primary_action_hover_fill();
        let idle = primary_action_fill();
        assert!(has_fill(&plus_hover, plus, hover));
        assert!(hover.r() > idle.r() && hover.g() > idle.g() && hover.b() > idle.b());
    }

    #[test]
    fn manual_session_create_explains_missing_server_support() {
        let mut app = crate::tests::fixture();
        app.online = true;
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 700.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        app.set_page(Page::Sessions);
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let create = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-session-add-manual"))).unwrap().0.center();
        crate::tests::assert_server_compatibility_tooltip(&ctx, create, |events| draw(&mut app, events));
        let _ = draw(&mut app, crate::tests::click_events(create));
        assert!(app.settings.pending.is_empty());

        let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.push(CAPABILITY.into());
        s.protocol_version += 1;
        assert!(!server_supports(s, CAPABILITY));
        s.protocol_version = factory_protocol::PROTOCOL_VERSION;
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let _ = draw(&mut app, crate::tests::click_events(create));
        assert_eq!(app.settings.pending.len(), 1);
    }

    #[test]
    fn queue_wait_outranks_native_idle_and_exposes_retry_details() {
        let app=crate::tests::fixture();
        let s=app.snapshot.as_deref().unwrap();
        let command=&s.commands[0];
        let mut direct=Direct {
            queue_wait:None,decision_pending:false,reference:None,release_agent:true,
            id:CommandId::new(),project_id:s.projects[0].id,state:DirectState::Open,created_unix_ms:1,
            stream_id:Some(command.stream_id),selection:None,root_command_id:Some(command.id),
            current_command_id:Some(command.id),preparation_failed:false,
        };
        for (wait,label,color) in [
            (DirectQueueWait::Publication,crate::tr!("Wartet auf Git-Übernahme").to_owned(),AMBER),
            (DirectQueueWait::Admission,crate::tr!("Antwort wird vorbereitet …").to_owned(),BLUE),
            (DirectQueueWait::CurrentTurn,crate::tr!("Antwort wird vorbereitet …").to_owned(),BLUE),
            (DirectQueueWait::Paused,crate::tr!("Projekt pausiert").to_owned(),AMBER),
            (DirectQueueWait::Retry("Git fetch failed".into()),
                crate::tr!("Automatischer Wiederholungsversuch: {reason}",reason="Git fetch failed"),RED),
        ] {
            direct.queue_wait=Some(wait);
            for ended in [false,true] {
                let result=status(s,&direct,true,false,ended);
                assert_eq!(result.label.as_deref(),Some(label.as_str()));
                assert_eq!(result.color,color);
                assert_eq!(result.working, color == BLUE);
            }
        }
        direct.state=DirectState::Archived;
        assert_eq!(status(s,&direct,true,false,true).label.as_deref(),Some(crate::tr!("Archiviert")));
    }

    #[test]
    fn shared_server_state_outranks_native_idle_for_every_interactive_role() {
        use factory_protocol::interactive::InteractiveState as I;
        let mut app=crate::tests::fixture();
        let s=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.commands[0].state=CommandState::Accepted;
        s.commands[0].result=None;
        let command=&s.commands[0];
        let direct=Direct {
            queue_wait:None,decision_pending:false,reference:None,release_agent:true,
            id:CommandId::new(),project_id:s.projects[0].id,state:DirectState::Open,created_unix_ms:1,
            stream_id:Some(command.stream_id),selection:None,root_command_id:Some(command.id),
            current_command_id:Some(command.id),preparation_failed:false,
        };
        let id=command.id;
        let fixtures:Vec<serde_json::Value>=serde_json::from_str(
            include_str!("../../../shared/interactive-session-states.json")).unwrap();
        for language in [crate::i18n::Language::German,crate::i18n::Language::English] {
        crate::i18n::set_language(language);
        for role in [ROLE, factory_protocol::releases::AGENT_ROLE, "implementer"] {
            s.commands[0].agent_spec.as_mut().unwrap().role=role.into();
            for fixture in &fixtures {
                let state:I=serde_json::from_value(fixture["state"].clone()).unwrap();
                s.session_states.insert(id,state.clone());
                let active=status(s,&direct,true,false,false);
                let native_idle=status(s,&direct,true,false,true);
                assert_eq!(active.label,native_idle.label);
                assert_eq!(active.working,native_idle.working);
                assert_ne!(active.label.as_deref(),Some(crate::tr!("Leerlauf")));
                assert_eq!(state==I::NeedsInput,active.label.as_deref()==Some(crate::tr!("Deine Antwort erforderlich")));
                let language=if crate::tr!("Leerlauf")=="Idle" {"en"} else {"de"};
                assert_eq!(active.label.as_deref(),fixture[language].as_str());
                assert_eq!(active.working,fixture["working"].as_bool().unwrap());
                if let Some(color)=fixture["color"].as_str() {
                    assert_eq!(active.color, match color {
                        "amber"=>AMBER,"purple"=>PURPLE,"red"=>RED,"green"=>GREEN,"blue"=>BLUE,
                        _=>panic!("Unexpected fixture color"),
                    });
                }
            }
        }
        }
        crate::i18n::set_language(crate::i18n::Language::German);
    }

    #[test]
    fn direct_intent_is_visible_in_its_tab_and_linked_from_the_inbox() {
        let mut app = crate::tests::fixture();
        app.online = true;
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        let command = &mut snapshot.commands[0];
        command.agent_spec.as_mut().unwrap().role = ROLE.into();
        command.state = CommandState::Accepted;
        let direct = Direct { queue_wait: None, decision_pending: false,
            reference: None,
            release_agent: false,
            id: CommandId::new(), project_id: snapshot.projects[0].id, state: DirectState::Open,
            created_unix_ms: 1, stream_id: Some(command.stream_id),
            selection: Some(DirectSelection { runner_id: command.runner_id, model: None, optional_mcps: None }),
            root_command_id: Some(command.id), current_command_id: Some(command.id), preparation_failed: false,
        };
        let question = &mut snapshot.questions[0];
        question.command_id = command.id;
        question.session_id = command.session_id();
        question.state = QuestionState::Pending;
        question.external.kind = QuestionKind::Permission;
        question.external.payload = json!({
            "action": INTENT_APPROVAL,
            "metadata":{"direct_intent":{"title":"Neuer Entwurf","prompt":"**Wichtiger Inhalt**","enqueue":true}}
        });
        snapshot.questions.truncate(1);
        snapshot.directs.push(direct.clone());
        assert_eq!(question_task_groups(snapshot, direct.project_id, false).len(), 1);
        // The proposed Intent is not an assignment to this manual session.
        snapshot.tickets[0].execution_command = None;
        snapshot.streams[0].ticket_ids.clear();
        app.open_direct(&direct);
        let index = app.active_tab - 1;
        assert_eq!(app.tabs[index].title, crate::tr!("Chat"));
        let title = "Suche verbessern";
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.session_titles.insert(agent_session_id(direct.root_command_id.unwrap()), title.into());
        assert_eq!(card_title(snapshot, &direct), title);
        assert_eq!(app.tabs[index].display_title(Some(snapshot)), title);
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 700.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in &output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        for expected in [title, "Neuer Entwurf", "Wichtiger Inhalt", "Intent einreihen"] {
            assert!(text.iter().any(|line| line.contains(expected)), "{expected:?}: {text:?}");
        }
        assert!(!text.iter().any(|line| line.contains(crate::tr!("OpenCode · Manuelle Session"))));
        assert!(!text.iter().any(|line| line.contains("erweiterte Freigabe")));
        assert!(app.settings.pending.is_empty());
    }
}
