use crate::{app::{AMBER, App, BLUE, GREEN, MUTED, PURPLE, RED}, backend::Failure, design};
use egui_phosphor::regular as icons;
use factory_core::{CommandId, ProjectId, RequestId, TicketId};
use factory_protocol::{project_agents::{AgentSession, DeleteSessions, ProjectAgents}, TaskHistoryPage};
use std::{collections::BTreeMap, time::{Duration, Instant}};

type Role = (&'static str, &'static str, &'static str, fn() -> &'static str);
const ROLES: &[Role] = &[
    ("orchestrator", "Orchestrator", icons::FUNNEL_SIMPLE, || crate::tr!("Ordnet Intents ein und wählt den nächsten Schritt.")),
    ("implementer", "Implementer", icons::PENCIL_SIMPLE, || crate::tr!("Setzt die Änderungen eines Intents um.")),
    ("reviewer", "Reviewer", icons::SHIELD_CHECK, || crate::tr!("Prüft das Ergebnis eines Intents.")),
    ("merger", "Integrator", icons::PLUGS_CONNECTED, || crate::tr!("Integriert geprüfte Änderungen.")),
    ("memorizer", "Memorizer", icons::TRAY, || crate::tr!("Speichert wiederverwendbare Erkenntnisse.")),
    ("supervisor", "Supervisor", icons::PULSE, || crate::tr!("Prüft laufende Arbeit auf Blockaden.")),
    ("engineer", "Engineer", icons::GEAR, || crate::tr!("Betreut Projektprüfungen und Releases.")),
];

#[derive(Default)]
pub(crate) struct View {
    project: Option<ProjectId>,
    server: String,
    data: Option<ProjectAgents>,
    error: Option<String>,
    pending: Option<u64>,
    refresh: Option<Instant>,
    dialog: Option<&'static str>,
    confirm_cleanup: bool,
    sessions: BTreeMap<CommandId, &'static str>,
    log: Option<Log>,
}

#[cfg(test)]
pub(crate) fn set_test_data(app: &mut App, data: ProjectAgents) {
    app.agents = View { project: app.settings.project, server: app.server.clone(), data: Some(data),
        refresh: Some(Instant::now() + Duration::from_secs(60)), ..Default::default() };
}

struct Log {
    ticket: TicketId,
    role: &'static str,
    page: Option<TaskHistoryPage>,
    pending: Option<u64>,
    error: Option<String>,
    refresh: Instant,
}

fn read(app: &mut App, path: String) -> u64 {
    let id = app.next_request;
    app.next_request += 1;
    app.backend.request(id, "GET".into(), path, serde_json::Value::Null);
    id
}

fn refresh(app: &mut App, ui: &egui::Ui, project: ProjectId) {
    if app.agents.server != app.server || app.agents.project != Some(project) {
        app.agents = View { project: Some(project), server: app.server.clone(), ..Default::default() };
    }
    if app.online && app.agents.pending.is_none() {
        if app.agents.refresh.is_none_or(|t| t <= Instant::now()) {
            app.agents.pending = Some(read(app, format!("/v1/projects/{project}/agents")));
        }
        ui.ctx().request_repaint_after(Duration::from_secs(5));
    }
}

pub(crate) fn response(app: &mut App, id: u64, result: &Result<serde_json::Value, Failure>) -> bool {
    if app.agents.pending == Some(id) {
        app.agents.pending = None;
        app.agents.refresh = Some(Instant::now() + Duration::from_secs(5));
        match result.as_ref().map_err(|e| e.message.clone()).and_then(|v| serde_json::from_value(v.clone()).map_err(|e| e.to_string())) {
            Ok(data) => { app.agents.data = Some(data); app.agents.error = None; }
            Err(error) => app.agents.error = Some(error),
        }
        return true;
    }
    if let Some(log) = app.agents.log.as_mut().filter(|log| log.pending == Some(id)) {
        log.pending = None;
        log.refresh = Instant::now() + Duration::from_secs(5);
        match result.as_ref().map_err(|e| e.message.clone()).and_then(|v| serde_json::from_value::<TaskHistoryPage>(v.clone()).map_err(|e| e.to_string())) {
            Ok(mut page) => {
                if let Some(prior) = &mut log.page {
                    if page.entries.first().zip(prior.entries.last()).is_some_and(|(new, old)| new.sequence < old.sequence) {
                        prior.entries.append(&mut page.entries);
                        page.entries = std::mem::take(&mut prior.entries);
                    }
                }
                log.page = Some(page);
                log.error = None;
            }
            Err(error) => log.error = Some(error),
        }
        return true;
    }
    false
}

fn status(data: &ProjectAgents, role: &str) -> (&'static str, egui::Color32) {
    match data.sessions.iter().find(|s| s.role == role).map(|s| s.state.as_str()) {
        Some("accepted") => (crate::tr!("In Arbeit"), BLUE),
        Some("waiting_input") => (crate::tr!("Wartet auf Eingabe"), AMBER),
        Some("finalizing") => (crate::tr!("Wird abgeschlossen"), BLUE),
        Some("pending") => (crate::tr!("Wartet auf Start"), PURPLE),
        Some("failed") => (crate::tr!("Letzter Lauf fehlgeschlagen"), RED),
        Some(_) => (crate::tr!("Bereit"), GREEN),
        None => (crate::tr!("Noch keine Session"), MUTED),
    }
}

fn loading_status(view: &View, online: bool) -> &'static str {
    if view.error.is_some() { crate::tr!("Agenten konnten nicht geladen werden.") }
    else if !online { crate::tr!("Offline") }
    else { crate::tr!("Wird geladen …") }
}

#[test]
fn agents_dashboard_distinguishes_loading_from_a_failed_request() {
    let mut view = View::default();
    assert_eq!(loading_status(&view, true), crate::tr!("Wird geladen …"));
    assert_eq!(loading_status(&view, false), crate::tr!("Offline"));
    view.error = Some("HTTP 404".into());
    assert_eq!(loading_status(&view, true), crate::tr!("Agenten konnten nicht geladen werden."));
}

fn show_card(ui: &mut egui::Ui, width: f32, role: Role, view: &View, online: bool) -> egui::Response {
    let (key, name, icon, description) = role;
    let (state, color) = match &view.data {
        Some(data) => {
            let count = match key {
                "implementer" => Some(data.implementer.len()),
                "reviewer" => Some(data.reviewer.len()),
                _ => None,
            };
            if let Some(count) = count {
                (crate::tr!("{} aktiv · im Rahmen eines Intents", count), if count > 0 { BLUE } else { MUTED })
            } else {
                let (state, color) = status(data, key);
                (state.into(), color)
            }
        }
        None => (loading_status(view, online).into(), if view.error.is_some() { RED } else { MUTED }),
    };
    let description = description();
    let cleanup = view.data.as_ref().and_then(|data| data.cleanup.get(key));
    let border = if color == MUTED { design::SEPARATOR_COLOR } else { color };
    let response = ui.allocate_ui_with_layout(egui::vec2(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(width);
        design::intent_list_card(ui, border, true, |ui| {
            ui.set_min_height(84.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 6, design::SELECTED_FILL);
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon,
                    egui::FontId::proportional(18.0), design::FLOW_ACTION_TEXT);
                ui.add(egui::Label::new(egui::RichText::new(name).size(design::LIST_CARD_TITLE_SIZE).strong())
                    .truncate().selectable(false).show_tooltip_when_elided(false)).on_hover_text(name);
            });
            design::IntentCardPill::status(ui, "", &state, color, None, ui.available_width()).show(ui);
            ui.add(egui::Label::new(egui::RichText::new(description).size(design::LIST_CARD_DETAIL_SIZE).color(MUTED))
                .wrap().selectable(false));
            if let Some(cleanup) = cleanup {
                ui.add(egui::Label::new(egui::RichText::new(crate::tr!("{} Sessions warten auf Löschung", cleanup.pending))
                    .size(design::FLOW_CARD_META_SIZE).color(MUTED)).wrap().selectable(false));
                if let Some(error) = &cleanup.error {
                    ui.add(egui::Label::new(egui::RichText::new(error).size(design::LIST_CARD_DETAIL_SIZE).color(RED))
                        .wrap().selectable(false));
                }
            }
        })
    }).inner;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), name));
    response
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let Some(project) = app.settings.project else { return; };
    refresh(app, ui, project);
    if let Some(error) = &app.agents.error { ui.label(error); }
    let mut open = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        let columns = if ui.available_width() >= 700.0 { 3 } else if ui.available_width() >= 420.0 { 2 } else { 1 };
        let gap = design::FLOW_COLUMN_GAP;
        let width = ((ui.available_width() - gap * (columns - 1) as f32) / columns as f32).max(1.0);
        for row in ROLES.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &role in row {
                    let card = show_card(ui, width, role, &app.agents, app.online);
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new(("test-agent-card", role.0)), card.rect));
                    if card.clicked() { open = Some(role.0); }
                }
            });
            ui.add_space(8.0);
        }
    });
    if let Some(role) = open {
        let session = app.agents.data.as_ref().and_then(|d| d.sessions.iter().find(|s| s.role == role)).cloned();
        if let Some(session) = session { open_session(app, project, role, &session); }
        else if role == "merger" { crate::project_merger_view::open(app, project); }
        else if role == "engineer" { crate::releases::open_engineer(app, project); }
        else { app.agents.dialog = Some(role); }
    }
    if let Some(role) = app.agents.dialog {
        let mut selected = None;
        let modal = egui::Modal::new(egui::Id::new("project-agent-assignments")).show(ui.ctx(), |ui| {
            ui.heading(ROLES.iter().find(|r| r.0 == role).unwrap().1);
            let assignments = app.agents.data.as_ref().and_then(|d| match role {
                "implementer" => Some(&d.implementer), "reviewer" => Some(&d.reviewer), _ => None,
            });
            match assignments {
                Some(list) if !list.is_empty() => {
                    egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                        for intent in list { if ui.button(&intent.title).clicked() { selected = Some(intent.id); } }
                    });
                }
                Some(_) => { ui.label(crate::tr!("Keine aktiven Intents.")); }
                None => { ui.label(app.agents.data.as_ref().map(|d| status(d, role).0).unwrap_or_else(|| loading_status(&app.agents, app.online))); }
            }
        });
        if modal.should_close() || selected.is_some() { app.agents.dialog = None; }
        if let Some(id) = selected { app.view_intent(id); }
    }
}

fn open_session(app: &mut App, project: ProjectId, role: &'static str, session: &AgentSession) {
    if role == "merger" && app.agents.data.as_ref().and_then(|d| d.sessions.iter().find(|s| s.role == role))
        .is_some_and(|latest| latest.root == session.root) {
        crate::project_merger_view::open(app, project);
        return;
    }
    let name = ROLES.iter().find(|r| r.0 == role).unwrap().1;
    let direct = app.snapshot.as_ref().and_then(|s| s.directs.iter().find(|d| d.project_id == project && d.release_agent && d.root_command_id == Some(session.root))).cloned();
    if let Some(direct) = direct {
        app.open_direct(&direct);
    } else if let Some(index) = app.tabs.iter().position(|tab| tab.root == session.root && tab.intent.is_none()) {
        app.active_tab = index + 1;
    } else {
        app.push_session_tab(project, session.root, name.into(), None);
    }
    app.agents.sessions.insert(session.root, role);
    if app.session_context_loading.insert(session.root) { app.backend.session_context(session.root, None); }
}

fn session_role(app: &App, index: usize) -> Option<&'static str> {
    let tab = &app.tabs[index];
    app.agents.sessions.get(&tab.root).copied().or_else(|| tab.merger.then_some("merger"))
        .or_else(|| {
            let id = tab.direct_id?;
            app.snapshot.as_ref()?.directs.iter().any(|d| d.id == id && d.release_agent).then_some("engineer")
        })
}

fn role_sessions<'a>(app: &'a App, role: &'static str) -> impl Iterator<Item = &'a AgentSession> {
    app.agents.data.iter().flat_map(|data| &data.sessions).filter(move |s| s.role == role)
}

pub(crate) fn session_actions(app: &mut App, ui: &egui::Ui, index: usize) -> Option<(&'static str, bool)> {
    let role = session_role(app, index)?;
    refresh(app, ui, app.tabs[index].project);
    let mut sessions = role_sessions(app, role);
    let can_cleanup = app.online && sessions.next().is_some_and(|s| matches!(s.state.as_str(), "failed" | "succeeded"))
        && sessions.next().is_some();
    Some((role, can_cleanup))
}

pub(crate) fn show_session_actions(app: &mut App, ui: &egui::Ui, index: usize, role: &'static str,
    choose: egui::Response, delete: egui::Response) {
    let (project, root) = (app.tabs[index].project, app.tabs[index].root);
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(egui::Id::new("test-agent-session-choose"), choose.rect);
        d.insert_temp(egui::Id::new("test-agent-session-delete"), (delete.rect, delete.enabled()));
    });
    let selected = egui::Popup::menu(&choose).show(|ui| {
        for session in role_sessions(app, role) {
            if ui.selectable_label(session.root == root, crate::model::timestamp(session.created_unix_ms)).clicked() {
                ui.close();
                return Some(session.clone());
            }
        }
        None
    }).and_then(|menu| menu.inner);
    if delete.clicked() { app.agents.confirm_cleanup = true; }
    if app.agents.confirm_cleanup {
        let modal = egui::Modal::new(egui::Id::new("project-agent-session-cleanup")).show(ui.ctx(), |ui| {
            ui.heading(crate::tr!("Alte Sessions löschen"));
            ui.label(crate::tr!("Beendete OpenCode-Sessions dieser Rolle werden dauerhaft gelöscht. Laufende Arbeit und Intent-Logs bleiben erhalten."));
            ui.horizontal(|ui| (ui.button(crate::tr!("Abbrechen")).clicked(), ui.button(crate::tr!("Löschen")).clicked())).inner
        });
        if modal.should_close() || modal.inner.0 || modal.inner.1 { app.agents.confirm_cleanup = false; }
        if modal.inner.1 {
            app.write(crate::tr!("Alte Sessions löschen"), "POST", format!("/v1/projects/{project}/agents/{role}/cleanup"),
                serde_json::json!(DeleteSessions { request_id: RequestId::new() }));
            app.agents.refresh = None;
        }
    }
    if let Some(session) = selected { open_session(app, project, role, &session); }
}

pub(crate) fn session_cleanup_status(app: &App, ui: &mut egui::Ui, index: usize) {
    let Some(role) = session_role(app, index) else { return; };
    if let Some(cleanup) = app.agents.data.as_ref().and_then(|data| data.cleanup.get(role)) {
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::tr!("{} Sessions warten auf Löschung", cleanup.pending));
            if let Some(error) = &cleanup.error { ui.label(error); }
        });
    }
}

pub(crate) fn log_role(app: &App, index: usize) -> Option<&'static str> {
    let tab = &app.tabs[index];
    tab.intent?;
    if tab.phase_log.is_some() { return tab.phase_log; }
    let run = tab.selected_execution.unwrap_or(tab.root);
    let stage = tab.phase_commands.get(&run).or_else(|| app.snapshot.as_ref()?.commands.iter().find(|c| c.id == run))
        .map(crate::model::intent_run_stage);
    (stage == Some("Orchestrator")).then_some("orchestrator")
}

pub(crate) fn intent_log(app: &mut App, ui: &mut egui::Ui, index: usize) -> bool {
    let Some((ticket, role)) = app.tabs[index].intent.zip(log_role(app, index)) else { return false; };
    if app.agents.log.as_ref().is_none_or(|log| log.ticket != ticket || log.role != role) {
        app.agents.log = Some(Log { ticket, role, page: None, pending: None, error: None, refresh: Instant::now() });
    }
    let log = app.agents.log.as_ref().unwrap();
    let mut request = (log.pending.is_none() && log.refresh <= Instant::now() && log.page.as_ref().is_none_or(|p| p.entries.len() <= 100)).then_some(None);
    if let Some(error) = &log.error { ui.label(error); }
    egui::ScrollArea::vertical().id_salt((ticket, role)).show(ui, |ui| {
        if role == "integrator" {
            if let Some(integration) = app.intent_integrations.get(&ticket) {
                crate::project_merger_view::show_intent_integration(ui, integration);
            }
        }
        if let Some(page) = &log.page {
            if let Some(next) = page.next_before {
                if ui.add_enabled(log.pending.is_none(), egui::Button::new(crate::tr!("Ältere Einträge laden"))).clicked() { request = Some(Some(next)); }
            }
            if page.entries.is_empty() { ui.label(crate::tr!("Noch keine Einträge.")); }
            for entry in page.entries.iter().rev() {
                ui.small(crate::model::timestamp(entry.created_unix_ms));
                ui.label(&entry.message);
            }
        } else if log.pending.is_some() { ui.spinner(); }
    });
    if let Some(before) = request.filter(|_| app.online) {
        let query = before.map(|id| format!("?before={id}")).unwrap_or_default();
        let pending = read(app, format!("/v1/tasks/{ticket}/agent-log/{role}{query}"));
        app.agents.log.as_mut().unwrap().pending = Some(pending);
    }
    ui.ctx().request_repaint_after(Duration::from_secs(5));
    true
}
