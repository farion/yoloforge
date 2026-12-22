use crate::{app::{AMBER, App, BLUE, GREEN, MUTED, PURPLE, RED}, backend::Failure, conversation, design};
use egui_phosphor::regular as icons;
use factory_core::{CommandId, ProjectId, RequestId, TicketId};
use factory_protocol::{project_agents::{AgentSession, DeleteSessions, DirectAssignment, ProjectAgents}, TaskHistoryPage};
use std::{collections::BTreeMap, time::{Duration, Instant}};

type Role = (&'static str, &'static str, &'static str, fn() -> &'static str);
const ROLES: &[Role] = &[
    ("orchestrator", "Orchestrator", icons::FUNNEL_SIMPLE, || crate::tr!("Ordnet Intents ein und wählt den nächsten Schritt.")),
    ("implementer", "Implementer", icons::PENCIL_SIMPLE, || crate::tr!("Setzt die Änderungen eines Intents um.")),
    ("reviewer", "Reviewer", icons::SHIELD_CHECK, || crate::tr!("Prüft das Ergebnis eines Intents.")),
    ("merger", "Integrator", icons::PLUGS_CONNECTED, || crate::tr!("Integriert geprüfte Änderungen.")),
    ("memorizer", "Memorizer", icons::TRAY, || crate::tr!("Speichert wiederverwendbare Erkenntnisse.")),
    ("supervisor", "Supervisor", icons::PULSE, || crate::tr!("Prüft laufende Arbeit auf Blockaden.")),
    ("direct", "Chats", icons::TERMINAL_WINDOW, || crate::tr!("Zeigt die arbeitenden Chats dieses Projekts.")),
];

#[derive(Default)]
pub(crate) struct View {
    // Inactive projects retain their data and in-flight reads. Navigation and
    // session tabs may render different projects in the same frame.
    cached: BTreeMap<ProjectId, View>,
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

pub(crate) struct Log {
    ticket: TicketId,
    role: &'static str,
    pub(crate) page: Option<TaskHistoryPage>,
    pub(crate) pending: Option<u64>,
    pub(crate) error: Option<String>,
    refresh: Instant,
}

impl Log {
    fn begin_request(&mut self, pending: u64) {
        self.pending = Some(pending);
        self.error = None;
    }
}

fn read(app: &mut App, path: String) -> u64 {
    let id = app.next_request;
    app.next_request += 1;
    app.backend.request(id, "GET".into(), path, serde_json::Value::Null);
    id
}

fn refresh(app: &mut App, ui: &egui::Ui, project: ProjectId) {
    if app.agents.server != app.server {
        app.agents = View { project: Some(project), server: app.server.clone(), ..Default::default() };
    } else if app.agents.project != Some(project) {
        let mut cached = std::mem::take(&mut app.agents.cached);
        let next = cached.remove(&project).unwrap_or_else(|| View {
            project: Some(project), server: app.server.clone(), ..Default::default()
        });
        let previous = std::mem::replace(&mut app.agents, next);
        if let Some(previous_project) = previous.project {
            cached.insert(previous_project, previous);
        }
        app.agents.cached = cached;
    }
    if app.online && app.agents.pending.is_none() {
        if app.agents.refresh.is_none_or(|t| t <= Instant::now()) {
            app.agents.pending = Some(read(app, format!("/v1/projects/{project}/agents")));
        }
        ui.ctx().request_repaint_after(Duration::from_secs(5));
    }
}

pub(crate) const NAVIGATION_ROLES: [&str; 4] = ["merger", "orchestrator", "memorizer", "supervisor"];

pub(crate) fn navigation_actions(app: &mut App, ui: &mut egui::Ui, blocked: Option<&str>) {
    let working = navigation_working(app, ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // Child actions start at the parent navigation label, not its icon.
        ui.add_space(design::NAVIGATION_CHILD_INSET);
        let width = (ui.available_width() - ui.spacing().item_spacing.x
            * (NAVIGATION_ROLES.len() - 1) as f32) / NAVIGATION_ROLES.len() as f32;
        for (index, role) in NAVIGATION_ROLES.into_iter().enumerate() {
            let (_, name, icon, _) = ROLES.iter().find(|r| r.0 == role).unwrap();
            if design::agent_navigation_button(ui, width, icon, name, working[index],
                app.factory_flow.animations_enabled(), blocked).clicked() {
                if let Some(project) = app.settings.project { open_role(app, project, role); }
            }
        }
    });
}

pub(crate) fn navigation_working(app: &mut App, ui: &egui::Ui) -> [bool; 4] {
    let Some(project) = app.settings.project else { return [false; 4]; };
    refresh(app, ui, project);
    NAVIGATION_ROLES.map(|role| navigation_role_working(app, project, role))
}

pub(crate) fn navigation_role_working(app: &App, project: ProjectId, role: &str) -> bool {
    app.online && app.agents.project == Some(project) && app.agents.server == app.server
        && app.agents.data.as_ref().is_some_and(|data|
        data.sessions.iter().any(|session| session.role == role
            && matches!(session.state.as_str(), "accepted" | "finalizing")))
}

pub(crate) fn response(app: &mut App, id: u64, result: &Result<serde_json::Value, Failure>) -> bool {
    let matches = |view: &View| view.pending == Some(id)
        || view.log.as_ref().is_some_and(|log| log.pending == Some(id));
    let view = if matches(&app.agents) {
        &mut app.agents
    } else if let Some(view) = app.agents.cached.values_mut().find(|view| matches(view)) {
        view
    } else {
        return false;
    };
    if view.pending == Some(id) {
        view.pending = None;
        view.refresh = Some(Instant::now() + Duration::from_secs(5));
        match result.as_ref().map_err(|e| e.message.clone()).and_then(|v| serde_json::from_value(v.clone()).map_err(|e| e.to_string())) {
            Ok(data) => {
                let data: ProjectAgents = data;
                let errors: Vec<_> = data.cleanup.iter().filter_map(|(role, cleanup)| {
                    let error = cleanup.error.as_ref()?;
                    let previous = view.data.as_ref()?;
                    (previous.cleanup.get(role)
                        .and_then(|old|old.error.as_ref()) != Some(error)).then(||error.clone())
                }).collect();
                let project = view.project;
                view.data = Some(data); view.error = None;
                for error in errors {
                    app.project_notice(crate::app::ToastKind::Error, project, error);
                }
            }
            Err(error) => view.error = Some(error),
        }
        return true;
    }
    if let Some(log) = view.log.as_mut().filter(|log| log.pending == Some(id)) {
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
        Some("waiting_input") => (crate::tr!("Wartet auf Eingabe"), PURPLE),
        Some("finalizing") => (crate::tr!("Wird abgeschlossen"), BLUE),
        Some("pending") => (crate::tr!("Wartet auf Start"), AMBER),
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

fn direct_status(view: &View, online: bool) -> (String, egui::Color32, bool) {
    if !online { return (crate::tr!("Offline").into(), MUTED, false); }
    if view.error.is_some() { return (loading_status(view, online).into(), RED, false); }
    match &view.data {
        Some(data) => match &data.working_directs {
            Some(directs) => (crate::tr!("{} in Arbeit", directs.len()), if directs.is_empty() { MUTED } else { BLUE }, !directs.is_empty()),
            None => (crate::tr!("Chat-Aktivität nicht verfügbar.").into(), MUTED, false),
        },
        None => (loading_status(view, online).into(), MUTED, false),
    }
}

fn direct_title(direct: &DirectAssignment) -> String {
    let title = direct.title.as_deref().unwrap_or_else(|| crate::tr!("Chat"));
    direct.reference.as_ref().map_or_else(|| title.to_owned(), |reference| format!("{reference} · {title}"))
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
    let steerable = factory_core::factory_agent_name(key).is_none();
    let assignments = view.data.as_ref().and_then(|data| match key {
        "implementer" => Some(&data.implementer),
        "reviewer" => Some(&data.reviewer),
        _ => None,
    });
    let (state, color, working) = match &view.data {
        _ if key == "direct" => direct_status(view, online),
        Some(data) => {
            if let Some(assignments) = assignments {
                let count = assignments.len();
                (crate::tr!("{} aktiv · im Rahmen eines Intents", count), if count > 0 { BLUE } else { MUTED },
                    assignments.iter().any(|assignment| assignment.working))
            } else {
                let (state, color) = status(data, key);
                let working = data.sessions.iter().any(|session| session.role == key
                    && matches!(session.state.as_str(), "accepted" | "finalizing"));
                (state.into(), color, working)
            }
        }
        None => (loading_status(view, online).into(), if view.error.is_some() { RED } else { MUTED }, false),
    };
    let description = description();
    let direct_idle = key == "direct" && online && view.error.is_none()
        && view.data.as_ref().and_then(|d| d.working_directs.as_ref()).is_some_and(Vec::is_empty);
    let border = if direct_idle || assignments.is_some_and(|assignments| assignments.is_empty()) { design::IDLE_AGENT_BORDER }
        else if color == MUTED { design::SEPARATOR_COLOR }
        else { color };
    let response = ui.allocate_ui_with_layout(egui::vec2(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(width);
        design::intent_list_card(ui, border, true, |ui| {
            let header_size = egui::vec2(ui.available_width(), 24.0);
            ui.allocate_ui_with_layout(header_size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                let text_color = ui.visuals().strong_text_color();
                let icon_color = if online && working && ui.is_rect_visible(rect) {
                    crate::connection_info::pulse_color(ui.ctx(), BLUE)
                } else { text_color };
                let glyph = ui.painter().layout_no_wrap(icon.into(), egui::FontId::proportional(18.0), icon_color);
                ui.painter().galley(rect.center() - glyph.mesh_bounds.center().to_vec2(), glyph, icon_color);
                let title = |ui: &mut egui::Ui| ui.add(egui::Label::new(egui::RichText::new(name).size(design::LIST_CARD_TITLE_SIZE + 2.0).strong())
                    .truncate().selectable(false).show_tooltip_when_elided(false)).on_hover_text(name);
                if steerable {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (rect, marker) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                        let glyph = ui.painter().layout_no_wrap(icons::KEYBOARD.into(), egui::FontId::proportional(18.0), text_color);
                        ui.painter().galley(rect.center() - glyph.mesh_bounds.center().to_vec2(), glyph, text_color);
                        marker.on_hover_text(crate::tr!("Nimmt Prompts an"));
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), title);
                    });
                } else {
                    title(ui);
                }
            });
            design::IntentCardPill::status(ui, "", &state, color, None, ui.available_width()).show(ui);
            ui.add(egui::Label::new(egui::RichText::new(description).size(design::LIST_CARD_DETAIL_SIZE).color(MUTED))
                .wrap().selectable(false));
            if let Some(error) = view.data.as_ref().and_then(|data| data.cleanup.get(key))
                .and_then(|cleanup| cleanup.error.as_ref()) {
                ui.add(egui::Label::new(egui::RichText::new(error).color(RED)).wrap());
            }
        })
    }).inner;
    let mut label = if steerable { format!("{name} · {}", crate::tr!("Nimmt Prompts an")) } else { name.into() };
    if key == "direct" { label.push_str(&format!(" · {state}")); }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label.as_str()));
    response
}

#[test]
fn cleanup_errors_are_deduplicated_error_toasts() {
    let mut app = crate::tests::fixture();
    set_test_data(&mut app, ProjectAgents::default());
    let mut data = ProjectAgents::default();
    data.cleanup.insert("merger".into(), factory_protocol::project_agents::CleanupStatus {
        pending: 1, error: Some("HTTP 503: OpenCode nicht erreichbar".into()),
    });
    let before = app.notices.len();
    for id in [21, 22] {
        app.agents.pending = Some(id);
        assert!(response(&mut app, id, &Ok(serde_json::to_value(&data).unwrap())));
    }
    assert_eq!(app.notices.len(), before + 1);
    assert!(matches!(app.notices.last().unwrap().2, crate::app::ToastKind::Error));
    assert_eq!(app.notices.last().unwrap().0, "HTTP 503: OpenCode nicht erreichbar");
}

#[test]
fn existing_cleanup_errors_are_visible_without_startup_or_reload_toasts() {
    let mut app = crate::tests::fixture();
    let mut data = ProjectAgents::default();
    data.cleanup.insert("merger".into(), factory_protocol::project_agents::CleanupStatus {
        pending: 1, error: Some("Session ses_old: OpenCode HTTP 503; Zugriff prüfen".into()),
    });
    let before = app.notices.len();
    for restart in 0..2 {
        app.agents.data = None;
        for id in [31 + restart * 2, 32 + restart * 2] {
            app.agents.pending = Some(id);
            assert!(response(&mut app, id, &Ok(serde_json::to_value(&data).unwrap())));
        }
        assert_eq!(app.notices.len(), before);
        assert_eq!(app.agents.data.as_ref().unwrap().cleanup["merger"].error,
            data.cleanup["merger"].error);
    }
}

#[test]
fn agent_card_wraps_description_and_keeps_cleanup_errors_visible() {
    use factory_protocol::project_agents::CleanupStatus;

    let ctx = egui::Context::default();
    let role = ROLES[0];
    let mut view = View { data: Some(ProjectAgents::default()), ..Default::default() };
    let render = |view: &View, width| {
        let mut card = egui::Rect::NOTHING;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                card = show_card(ui, width, role, view, true).rect;
            });
        });
        let last_line = view.data.as_ref().and_then(|data| data.cleanup.get(role.0))
            .and_then(|cleanup| cleanup.error.as_deref()).unwrap_or_else(|| (role.3)());
        let text_bottom = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == last_line => {
                Some(text.pos.y + text.galley.rect.bottom())
            }
            _ => None,
        }).expect("last text block is visible");
        assert!((card.bottom() - text_bottom - f32::from(design::FLOW_CARD_INSET)).abs() <= 1.0);
        card.height()
    };

    let wide = render(&view, 420.0);
    let narrow = render(&view, 210.0);
    // Allow only the new pill row and the list card's 4 pt row spacing above it.
    assert!(wide < 80.0 + design::FLOW_PILL_HEIGHT + 4.0 && narrow > wide);

    view.data.as_mut().unwrap().cleanup.insert(role.0.into(), CleanupStatus {
        pending: 2,
        error: Some("HTTP 503".into()),
    });
    assert!(render(&view, 210.0) > narrow);
}

#[test]
fn agent_card_pill_sits_below_the_title_and_icon_only_pulses_for_work() {
    use factory_protocol::project_agents::Assignment;

    let ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    let mut view = View { data: Some(ProjectAgents {
        implementer: vec![Assignment { id: TicketId::new(), title: "Intent".into(), key: String::new(), working: true }],
        ..Default::default()
    }), ..Default::default() };
    let render = |view: &View, width, time, expect_elision| {
        let mut card = egui::Rect::NOTHING;
        let frame = ctx.run(egui::RawInput { time: Some(time), ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                card = show_card(ui, width, ROLES[1], view, true).rect;
            });
        });
        let text = |name| frame.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == name => Some(text),
            _ => None,
        }).unwrap();
        let icon = text(icons::PENCIL_SIMPLE);
        let title = text("Implementer");
        let keyboard = text(icons::KEYBOARD);
        let pill = frame.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill == crate::design::pill_fill(BLUE) => Some(rect.rect),
            _ => None,
        }).unwrap();
        let icon_center = icon.pos + icon.galley.mesh_bounds.center().to_vec2();
        let inset = f32::from(design::FLOW_CARD_INSET);
        assert!((pill.left() - (card.left() + inset)).abs() < 1.0);
        assert!(pill.right() <= card.right() - inset + 1.0);
        assert!((icon_center.y - (title.pos.y + title.galley.rect.center().y)).abs() < 1.0);
        assert!(icon.visual_bounding_rect().right() <= title.pos.x);
        assert!(title.pos.x + title.galley.rect.right() <= keyboard.visual_bounding_rect().left());
        assert!(keyboard.visual_bounding_rect().right() <= card.right() - inset + 1.0);
        assert_eq!(title.galley.rows.len(), 1);
        assert_eq!(title.galley.elided, expect_elision, "card width: {width}");
        if expect_elision {
            assert_eq!(title.galley.rows[0].glyphs.last().unwrap().chr, '…');
        }
        assert!(pill.top() >= title.pos.y + title.galley.rect.bottom());
        assert!(text(ROLES[1].3()).pos.y >= pill.bottom());
        assert!(title.galley.job.sections[0].format.font_id.size > design::LIST_CARD_TITLE_SIZE);
        assert!(!frame.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.fill == design::SELECTED_FILL && rect.rect.contains(icon_center))));
        icon.galley.job.sections[0].format.color
    };

    assert_eq!(render(&view, 390.0, 0.0, false), BLUE);
    // On a narrow card the keyboard keeps its slot and the title is elided.
    assert_eq!(render(&view, 148.0, 0.7, true), BLUE.gamma_multiply(0.44));
    ctx.style_mut(|style| style.animation_time = 0.0);
    assert_eq!(render(&view, 258.0, 0.9, false), BLUE);
    ctx.style_mut(|style| style.animation_time = 0.1);
    view.data.as_mut().unwrap().implementer[0].working = false;
    let text_color = ctx.style().visuals.strong_text_color();
    assert_eq!(render(&view, 390.0, 1.4, false), text_color);
    assert_eq!(render(&view, 390.0, 2.1, false), text_color);
}

pub(crate) fn columns(width: f32) -> usize {
    if width >= 700.0 { 3 } else if width >= 420.0 { 2 } else { 1 }
}

#[test]
fn navigation_and_session_projects_keep_independent_reads_and_skeletons() {
    let mut app = crate::tests::fixture();
    let first = app.settings.project.unwrap();
    let second = ProjectId::new();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, project| {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| refresh(app, ui, project));
        });
    };
    let request = app.next_request;
    for _ in 0..6 {
        draw(&mut app, first);
        draw(&mut app, second);
    }
    assert_eq!(app.next_request, request + 2, "one read per project, not per frame");
    let data = serde_json::to_value(ProjectAgents::default()).unwrap();
    assert!(response(&mut app, request, &Ok(data.clone())), "inactive response is retained");
    assert!(response(&mut app, request + 1, &Ok(data)));
    for _ in 0..6 {
        for project in [first, second] {
            draw(&mut app, project);
            assert!(app.agents.data.is_some(), "returning to a loaded project needs no skeleton");
            assert!(app.agents.pending.is_none());
            assert_eq!(app.agents.project, Some(project));
        }
    }
    assert_eq!(app.next_request, request + 2, "switching scopes must not restart polling");
    draw(&mut app, first);
    app.agents.refresh = Some(Instant::now());
    draw(&mut app, first);
    draw(&mut app, second);
    assert!(response(&mut app, request + 2, &Err(Failure {
        message: "HTTP 503".into(), uncertain: false,
    })));
    draw(&mut app, first);
    assert!(app.agents.data.is_some(), "background failure preserves the loaded cards");
    assert_eq!(app.agents.error.as_deref(), Some("HTTP 503"));
    app.server.push_str("/other");
    draw(&mut app, first);
    assert!(app.agents.cached.is_empty(), "never reuse another server's project data");
    assert!(app.agents.data.is_none());
    assert!(!response(&mut app, request + 1, &Ok(serde_json::Value::Null)));
}

#[test]
fn agent_loading_is_initial_only_and_background_refresh_keeps_the_cards() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 720.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show(app, ui));
        })
    };
    let request = app.next_request;
    let output = draw(&mut app);
    assert_eq!(app.next_request, request + 1);
    assert_eq!(output.shapes.iter().filter(|s| matches!(&s.shape,
        egui::Shape::Rect(r) if r.rect.height() == 96.0)).count(), 8);
    draw(&mut app);
    assert_eq!(app.next_request, request + 1, "initial read is not duplicated");
    let data = serde_json::to_value(ProjectAgents::default()).unwrap();
    assert!(response(&mut app, request, &Ok(data)));
    for frame in 0..6 {
        if frame == 3 { app.agents.refresh = Some(Instant::now()); }
        let output = draw(&mut app);
        assert!(output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text() == "Orchestrator")));
    }
    assert_eq!(app.next_request, request + 2, "one background read, not one per frame");
    response(&mut app, request + 1, &Err(Failure { message: "HTTP 503".into(), uncertain: false }));
    let output = draw(&mut app);
    assert!(output.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text() == "Orchestrator")));
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let Some(project) = app.settings.project else { return; };
    refresh(app, ui, project);
    if let Some(error) = &app.agents.error { ui.label(error); }
    if app.online && app.agents.data.is_none() && app.agents.error.is_none() {
        crate::skeleton::show(ui, crate::skeleton::Kind::Agents);
        return;
    }
    let mut open = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        let columns = columns(ui.available_width());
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
    if let Some(role) = open { open_role(app, project, role); }
    if app.agents.dialog == Some("direct") {
        show_direct_assignments(app, ui.ctx(), project);
    } else if let Some(role) = app.agents.dialog {
        let mut selected = None;
        let modal = egui::Modal::new(egui::Id::new("project-agent-assignments")).show(ui.ctx(), |ui| {
            ui.heading(ROLES.iter().find(|r| r.0 == role).unwrap().1);
            let assignments = app.agents.data.as_ref().and_then(|d| match role {
                "implementer" => Some(&d.implementer), "reviewer" => Some(&d.reviewer), _ => None,
            });
            match assignments {
                Some(list) if !list.is_empty() => {
                    ui.set_width(360.0_f32.min(design::dialog_content_size(ui.ctx().content_rect().size()).x));
                    egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                        for intent in list {
                            let label = if intent.key.is_empty() { intent.title.clone() }
                                else { format!("{}: {}", intent.key, intent.title) };
                            if design::picker_row(ui, &label, false).clicked() { selected = Some(intent.id); }
                        }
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

fn open_role(app: &mut App, project: ProjectId, role: &'static str) {
    if role == "direct" { app.agents.dialog = Some(role); }
    else if role == "merger" { crate::project_merger_view::open(app, project); }
    else if let Some(session) = app.agents.data.as_ref()
        .and_then(|d| d.sessions.iter().find(|s| s.role == role)).cloned() {
        open_session(app, project, role, &session);
    } else {
        app.set_page(crate::model::Page::ProjectActivity);
        app.agents.dialog = Some(role);
    }
}

fn show_direct_assignments(app: &mut App, ctx: &egui::Context, project: ProjectId) {
    let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
    let mut selected = None;
    let modal = egui::Modal::new(egui::Id::new("project-agent-directs")).frame(frame).show(ctx, |ui| {
        let size = design::dialog_content_size(ctx.content_rect().size());
        ui.set_width(size.x.min(440.0));
        let close = design::dialog_header(ui, crate::tr!("Chats")).clicked();
        let directs = app.agents.data.as_ref().and_then(|data| data.working_directs.as_deref());
        match directs.filter(|_| app.online && app.agents.error.is_none()) {
            Some([]) => { ui.label(crate::tr!("Keine Chats in Arbeit.")); }
            Some(list) => {
                egui::ScrollArea::vertical().max_height((size.y - ui.min_rect().height()).max(24.0).min(380.0)).show(ui, |ui| {
                    for direct in list {
                        let label = direct_title(direct);
                        let row = ui.push_id(direct.id, |ui| design::picker_row(ui, &label, false)).inner;
                        #[cfg(test)]
                        ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-working-direct", direct.id)), row.rect));
                        if row.clicked() { selected = Some((direct.id, direct.root, label)); }
                    }
                });
            }
            None => { ui.label(direct_status(&app.agents, app.online).0); }
        }
        close
    });
    if modal.should_close() || modal.inner || selected.is_some() { app.agents.dialog = None; }
    if let Some((id, root, title)) = selected { app.open_direct_tab(project, id, root, title); }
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
}

fn role_sessions<'a>(app: &'a App, role: &'static str) -> impl Iterator<Item = &'a AgentSession> {
    app.agents.data.iter().flat_map(|data| &data.sessions).filter(move |s| s.role == role)
}

pub(crate) fn refresh_sessions_after_cleanup(app: &mut App) {
    app.agents.refresh = None;
}

pub(crate) fn session_actions(app: &mut App, ui: &egui::Ui, index: usize) -> Option<&'static str> {
    let role = session_role(app, index)?;
    refresh(app, ui, app.tabs[index].project);
    Some(role)
}

pub(crate) fn cleanup_title(role: &str) -> &'static str {
    if role == "merger" { crate::tr!("Integrator-Verlauf leeren") }
    else { crate::tr!("Alte Sessions löschen") }
}

pub(crate) fn cleanup_error<'a>(app: &'a App, project: ProjectId, role: &str) -> Option<&'a str> {
    app.agents.data.as_ref().filter(|_| app.agents.project == Some(project))
        .and_then(|data| data.cleanup.get(role)).and_then(|cleanup| cleanup.error.as_deref())
}

pub(crate) fn show_session_actions(app: &mut App, ui: &egui::Ui, index: usize, role: &'static str,
    choose: Option<egui::Response>, delete: egui::Response) {
    let (project, root) = (app.tabs[index].project, app.tabs[index].root);
    #[cfg(test)]
    ui.data_mut(|d| {
        if let Some(choose)=&choose { d.insert_temp(egui::Id::new("test-agent-session-choose"), choose.rect); }
        d.insert_temp(egui::Id::new("test-agent-session-delete"), (delete.rect, delete.enabled()));
    });
    let selected = choose.and_then(|choose| egui::Popup::menu(&choose).show(|ui| {
        for session in role_sessions(app, role) {
            if ui.selectable_label(session.root == root, crate::model::timestamp(session.created_unix_ms)).clicked() {
                ui.close();
                return Some(session.clone());
            }
        }
        None
    }).and_then(|menu| menu.inner));
    if delete.clicked() { app.agents.confirm_cleanup = true; }
    if app.agents.confirm_cleanup {
        let modal = egui::Modal::new(egui::Id::new("project-agent-session-cleanup")).show(ui.ctx(), |ui| {
            ui.heading(cleanup_title(role));
            if role == "merger" {
                ui.label(crate::tr!("Beendete Integrator-Sessions und der Projektverlauf werden geleert. Laufende Arbeit ist geschützt. Intent-, Prüf- und Git-Protokolle bleiben erhalten."));
            } else {
                ui.label(crate::tr!("Ältere beendete OpenCode-Sessions dieser Rolle werden dauerhaft gelöscht. Die aktuelle Session, laufende Arbeit und Intent-Logs bleiben erhalten."));
            }
            ui.horizontal(|ui| {
                let cancel = ui.button(crate::tr!("Abbrechen"));
                let confirm = ui.button(crate::tr!("Löschen"));
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-agent-session-confirm-cleanup"), confirm.rect));
                (cancel.clicked(), confirm.clicked())
            }).inner
        });
        if modal.should_close() || modal.inner.0 || modal.inner.1 { app.agents.confirm_cleanup = false; }
        if modal.inner.1 {
            app.write(cleanup_title(role), "POST", format!("/v1/projects/{project}/agents/{role}/cleanup"),
                serde_json::json!(DeleteSessions { request_id: RequestId::new() }));
            app.agents.refresh = None;
        }
    }
    if let Some(session) = selected { open_session(app, project, role, &session); }
}

pub(crate) fn log_role(app: &App, index: usize) -> Option<&'static str> {
    let tab = &app.tabs[index];
    tab.intent?;
    if let Some(phase) = tab.phase_log { return (phase == "orchestrator").then_some(phase); }
    if tab.awaiting_session { return Some("orchestrator"); }
    let run = tab.selected_execution.unwrap_or(tab.root);
    let stage = tab.phase_commands.get(&run).or_else(|| app.snapshot.as_ref()?.commands.iter().find(|c| c.id == run))
        .map(crate::model::intent_run_stage);
    (stage == Some("Orchestrator")).then_some("orchestrator")
}

pub(crate) fn intent_log(app: &mut App, ui: &mut egui::Ui, index: usize) -> bool {
    let Some((ticket, role)) = app.tabs[index].intent.zip(log_role(app, index)) else { return false; };
    refresh_intent_log(app, ui, ticket, role);
    let log = app.agents.log.as_ref().unwrap();
    if let Some(before) = show_log(ui, log, app.online) {
        request_log(app, ticket, role, Some(before));
    }
    true
}

pub(crate) fn refresh_intent_log(app: &mut App, ui: &egui::Ui, ticket: TicketId, role: &'static str) {
    if app.agents.log.as_ref().is_none_or(|log| log.ticket != ticket || log.role != role) {
        app.agents.log = Some(Log { ticket, role, page: None, pending: None, error: None, refresh: Instant::now() });
    }
    let log = app.agents.log.as_ref().unwrap();
    if app.online && log.pending.is_none() && log.refresh <= Instant::now()
        && log.page.as_ref().is_none_or(|p| p.entries.len() <= 100) {
        request_log(app, ticket, role, None);
    }
    ui.ctx().request_repaint_after(Duration::from_secs(5));
}

#[cfg(test)]
pub(crate) fn integrator_log(app: &App, ticket: TicketId) -> Option<&Log> {
    app.agents.log.as_ref().filter(|log| log.ticket == ticket && log.role == "integrator")
}

pub(crate) fn request_log(app: &mut App, ticket: TicketId, role: &str, before: Option<u64>) {
    let query = before.map(|id| format!("?before={id}")).unwrap_or_default();
    let pending = read(app, format!("/v1/tasks/{ticket}/agent-log/{role}{query}"));
    app.agents.log.as_mut().unwrap().begin_request(pending);
}

fn show_log(ui: &mut egui::Ui, log: &Log, online: bool) -> Option<u64> {
    let mut older = None;
    conversation::session_surface(ui, ui.available_height(), |ui| {
        if online && log.page.is_none() && log.error.is_none() && log.pending.is_some() {
            conversation::loading_spinner(ui, ui.max_rect());
            return;
        }
        egui::ScrollArea::vertical().id_salt((log.ticket, log.role)).auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource { drag: false, ..Default::default() })
            .show_viewport(ui, |ui, viewport| {
                let visible = viewport.translate(ui.max_rect().min.to_vec2()).intersect(ui.clip_rect());
                conversation::transcript_surface(ui, visible, None, |ui| {
                    ui.set_width(ui.available_width());
                    if let Some(error) = &log.error {
                        conversation::transcript_text(ui, |ui| ui.colored_label(RED, error));
                    }
                    if let Some(page) = &log.page {
                        if let Some(next) = page.next_before {
                            if conversation::older_history_control(
                                ui, false, design::offline(online).or_else(|| design::pending(log.pending.is_some()))) {
                                older = Some(next);
                            }
                        }
                        if page.entries.is_empty() {
                            conversation::transcript_text(ui, |ui| ui.colored_label(MUTED, crate::tr!("Noch keine Einträge.")));
                        }
                        for entry in page.entries.iter().rev() {
                            conversation::intent_log_step(ui, entry);
                            let height = conversation::line_height(ui);
                            ui.add_space(height);
                        }
                    } else if !online && log.error.is_none() {
                        conversation::transcript_text(ui, |ui| ui.colored_label(MUTED, crate::tr!("Offline")));
                    }
                });
            });
    });
    older
}

#[test]
fn orchestrator_log_uses_collapsible_factory_rows_and_centers_only_initial_loading() {
    use factory_protocol::{TaskHistoryEntry, TaskHistoryLevel};

    for width in [360.0, 840.0] {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        ctx.style_mut(|style| style.animation_time = 0.0);
        let spinner = egui::Id::new("test-transcript-spinner");
        let mut log = Log { ticket: TicketId::new(), role: "orchestrator", page: None, pending: None,
            error: Some("Previous request timed out".into()), refresh: Instant::now() };
        log.begin_request(1);
        assert_eq!(log.pending, Some(1));
        assert!(log.error.is_none(), "a retry must show loading instead of the previous failure");
        let render = |log: &Log, events| {
            let mut bounds = egui::Rect::NOTHING;
            ctx.data_mut(|d| d.remove::<(egui::Rect, egui::Rect)>(spinner));
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 420.0))),
                events,
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add_space(65.0); // header and phase tabs
                    bounds = ui.available_rect_before_wrap();
                    show_log(ui, log, true);
                });
            });
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.fill == egui::Color32::BLACK && rect.rect == bounds)));
            (output, bounds)
        };
        let (_, bounds) = render(&log, vec![]);
        let (visible, indicator) = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(spinner)).unwrap();
        assert_eq!(visible, bounds);
        assert_eq!(indicator.center(), bounds.center());

        let message = "Titel erzeugt: Build reparieren";
        let details = "Titel: Build reparieren\nRunner: Büro-Runner";
        log.page = Some(TaskHistoryPage { entries: vec![TaskHistoryEntry {
            sequence: 1, created_unix_ms: 0, message: message.into(), level: TaskHistoryLevel::Info,
            command_id: None, factory_order: None, log: Some(details.into()),
        }], next_before: Some(1) });
        // Retrying a failed refresh must keep the visible entries and clear
        // the obsolete error, without replacing the log with a spinner.
        log.error = Some("Refresh timed out".into());
        log.begin_request(2);
        assert!(log.error.is_none());
        assert_eq!(log.page.as_ref().unwrap().entries.len(), 1);
        let (output, bounds) = render(&log, vec![]);
        assert!(ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(spinner)).is_none());
        let title = format!("{} · {message}", crate::model::timestamp(0));
        let collapsed_title = format!("+ {title}");
        let text = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == collapsed_title => Some(text),
            _ => None,
        }).expect("collapsed row shows timestamp and message inline");
        assert!(text.pos.x >= bounds.left() + f32::from(conversation::SURFACE_INSET.left));
        assert!(text.galley.job.sections.iter().all(|section|
            section.format.font_id == egui::FontId::monospace(conversation::CLI_FONT_SIZE)));
        let block = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-factory-step-block"))).unwrap();
        assert!(block.width() >= bounds.width() - 24.0);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(background) if background.fill == egui::Color32::from_rgb(33, 36, 42)
                && background.rect == block)));
        let shows_details = |output: &egui::FullOutput| output.shapes.iter().any(|shape|
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == details));
        assert!(!shows_details(&output));
        let pos = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-factory-step-header"))).unwrap().center();
        for expected in [true, false] {
            for pressed in [true, false] {
                render(&log, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
                }]);
            }
            let output = render(&log, vec![]).0;
            assert_eq!(shows_details(&output), expected);
            let heading = format!("{} {title}", if expected { "-" } else { "+" });
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == heading)));
        }
        // A log line without extra detail doesn't offer a disclosure control.
        let header_id = egui::Id::new("test-factory-step-header");
        for repeated_log in [None, Some(message.into())] {
            log.page.as_mut().unwrap().entries[0].log = repeated_log;
            ctx.data_mut(|d| d.remove::<egui::Rect>(header_id));
            let (output, _) = render(&log, vec![]);
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == title)));
            assert!(ctx.data(|d| d.get_temp::<egui::Rect>(header_id)).is_none());
        }
    }
}
