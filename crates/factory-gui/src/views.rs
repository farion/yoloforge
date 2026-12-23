use crate::{
    app::{badge, App, AMBER, BLUE, GREEN, MUTED, RED},
    conversation, design,
    dialogs::{json_read, Dialog},
    model::*,
};
use egui::{self, emath::GuiRounding, Color32, RichText};
use factory_core::*;
use factory_protocol::*;
use serde_json::json;
use std::collections::BTreeMap;

const HEADER_PADDING: i8 = 10;
const HEADER_ROW_GAP: f32 = 2.0;
const HEADER_HEIGHT: f32 = HEADER_PADDING as f32 + design::ICON_BUTTON_SIZE
    + HEADER_ROW_GAP + design::SECTION_TAB_HEIGHT;
const SIDEBAR_WIDTH: f32 = 300.0;
const PAGE_HEADER_PADDING: i8 = 12;
const HEADER_LOGO_HEIGHT: f32 =
    (design::SECTION_TAB_HEIGHT + 2.0 * HEADER_PADDING as f32) * 4.0 / 3.0
    - 2.0 * HEADER_PADDING as f32;

fn page_header_row<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), design::ICON_BUTTON_SIZE),
        egui::Layout::left_to_right(egui::Align::Center),
        content,
    ).inner
}

struct SessionPromptState {
    show_composer: bool,
    send_blocked: Option<&'static str>,
    finishing_factory_turn: bool,
}

#[derive(Default)]
struct SessionListLayout {
    rows: Vec<CommandId>,
    list: egui_virtual_list::VirtualList,
}

pub(crate) enum IntentDeletion {
    Full,
    Inactive,
    Failed(CommandId),
}

pub(crate) fn intent_deletion(s: &Snapshot, t: &Ticket) -> Option<IntentDeletion> {
    if server_supports(s, DELETE_TASK_CAPABILITY) {
        return Some(IntentDeletion::Full);
    }
    let command = task_command(s, t);
    if server_supports(s, DELETE_INACTIVE_TASK_CAPABILITY) {
        return (t.execution_command.is_none() || command.is_some_and(|c|
            matches!(c.state, CommandState::Succeeded | CommandState::Failed)))
            .then_some(IntentDeletion::Inactive);
    }
    t.execution_command.filter(|_| server_supports(s, DELETE_FAILED_TASK_CAPABILITY)
        && matches!(t.status.lifecycle(), TicketState::InProgress | TicketState::RecoveryQueued)
        && command.is_some_and(|c| c.state == CommandState::Failed
            && matches!(c.kind, CommandKind::PrepareWorkspace | CommandKind::RunAgent | CommandKind::TargetGit)))
        .map(IntentDeletion::Failed)
}

impl IntentDeletion {
    pub(crate) fn confirmation(self, t: &Ticket) -> Dialog {
        let request_id = RequestId::new();
        let (suffix, body) = match self {
            Self::Full => ("/intent", json!(DeleteTask { request_id })),
            Self::Inactive => ("/inactive", json!(DeleteInactiveTask {
                request_id, expected_revision: t.revision, execution_command: t.execution_command,
            })),
            Self::Failed(failed_command) => ("", json!(DeleteFailedTask {
                request_id, expected_revision: t.revision, failed_command,
            })),
        };
        let name = task_intent_text(t);
        let help = if t.status == TicketState::Draft {
            crate::tr!("Entwurf „{}“ endgültig löschen?", name)
        } else if suffix == "/intent" {
            crate::tr!("Intent „{}“ löschen? Die Factory fordert bei einem laufenden Intent einen Stopp an. Geteilte Arbeit, OpenCode-Verlauf und Dateien bleiben erhalten.", name)
        } else {
            crate::tr!("Intent „{}“ löschen? Der OpenCode-Verlauf und Dateien bleiben erhalten.", name)
        };
        let mut dialog = Dialog::form(crate::tr!("Intent löschen"), &help, "DELETE", format!("/v1/tasks/{}{suffix}", t.id), body);
        if let Dialog::Form(form) = &mut dialog {
            form.draft_delete = (t.status == TicketState::Draft).then_some(t.id);
        }
        dialog
    }
}

pub(crate) fn intent_action_label(action: IntentAction) -> &'static str {
    match action {
        IntentAction::Requeue => crate::tr!("Neu einreihen"),
        IntentAction::Implement => crate::tr!("Jetzt implementieren"),
        IntentAction::Validate => crate::tr!("Jetzt validieren"),
        IntentAction::Merge => crate::tr!("Jetzt mergen"),
        IntentAction::Accept => crate::tr!("Intent abnehmen"),
    }
}

fn intent_list_metadata(ui: &mut egui::Ui, attachments: usize, created_unix_ms: u64,
    milestones: design::IntentMilestones, animate: bool,
) {
    let unit = if attachments == 1 { crate::tr!("Anhang") } else { crate::tr!("Anhänge") };
    let text = format!("{attachments} {unit} · {}", timestamp(created_unix_ms));
    design::intent_list_footer(ui, text, milestones, animate);
}

fn session_menu_item(ui: &mut egui::Ui, label: &str, blocked: Option<&str>) -> egui::Response {
    let button = egui::Button::selectable(false, label).min_size(egui::vec2(ui.available_width(), 24.0));
    let response = design::button(ui, button, blocked).on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() { ui.close(); }
    response
}

pub(crate) fn intent_action_blocker(snapshot: &Snapshot, ticket: &Ticket, action: IntentAction) -> Option<&'static str> {
    if !server_supports(snapshot, INTENT_STATE_CAPABILITY) {
        return Some(crate::tr!("Aktualisiere den Factory-Server für eindeutige Intent-Zustände."));
    }
    if !action.permitted_by(ticket.status) {
        return Some(crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."));
    }
    if ticket.status == TicketState::Draft { return Some(crate::tr!("Gib den Entwurf zuerst frei.")); }
    let lookup = |id| snapshot.commands.iter().find(|command| command.id == id);
    let execution = ticket.execution_command.and_then(lookup);
    if execution.is_some_and(|execution| snapshot.deferred_manual_turns.iter().any(|c|
        c.session_root() == execution.session_root() && c.state == CommandState::Pending)) {
        return Some(crate::tr!("Ein Chat-Prompt wartet bereits auf den laufenden Turn."));
    }
    let streams = [execution, ticket.requested_session.and_then(lookup)].map(|command| command.map(|c| c.stream_id));
    if snapshot.commands.iter().any(|c| matches!(c.state, CommandState::Pending | CommandState::Accepted)
        && (streams.contains(&Some(c.stream_id)) || Some(&c.id) == snapshot.intent_routing_commands.get(&ticket.id)
            || snapshot.streams.iter().any(|stream| stream.id == c.stream_id && stream.ticket_ids.contains(&ticket.id))
            || c.agent_spec.as_ref().is_some_and(|spec| spec.review_of == Some(ticket.id))))
        || (ticket.execution_command.is_some() && execution.is_none() && ticket.status.lifecycle() == TicketState::InProgress)
    {
        return Some(crate::tr!("Für den Intent läuft noch ein Auftrag oder er ist bereits eingeplant."));
    }
    if action != IntentAction::Requeue && snapshot.projects.iter().any(|p| p.id == ticket.project_id && p.paused) {
        return Some(crate::tr!("Setze zuerst das pausierte Projekt fort."));
    }
    if matches!(action, IntentAction::Validate | IntentAction::Merge) {
        let result = |c: &RunnerCommand| matches!(&c.result, Some(CommandOutput::Agent { agent })
            if publication_was_confirmed(&agent.summary));
        let source = execution.and_then(|c| {
            let source = publication_session_source(snapshot, c)?;
            if source.id != c.id && result(c) { return None; }
            Some(source)
        });
        let Some((source, report)) = source.and_then(|c| match &c.result {
            Some(CommandOutput::Agent { agent }) if c.state == CommandState::Succeeded && !c.requires_target_git()
                && c.agent_spec.as_ref().is_some_and(|spec| !spec.read_only)
                && agent.phase == AgentPhase::Succeeded && !agent.summary.trim().is_empty() => Some((c, agent.summary.as_str())),
            _ => None,
        }) else { return Some(crate::tr!("Kein abgeschlossener Arbeitsstand vorhanden. Starte zuerst die Implementierung.")); };
        if snapshot.commands.iter().rev().take_while(|c| c.id != source.id).any(|c|
            Some(c.id) != ticket.execution_command && c.stream_id == source.stream_id && c.kind == CommandKind::RunAgent
                && (retired_worktree_after_publication(c) || c.agent_spec.as_ref().is_none_or(|spec| spec.role != MERGER_ROLE)))
        {
            return Some(crate::tr!("Ein neuerer Lauf hat den Arbeitsstand abgelöst. Starte die Implementierung erneut."));
        }
        if snapshot.questions.iter().any(|q| q.command_id == source.id
            && matches!(q.state, QuestionState::Pending | QuestionState::AnswerQueued | QuestionState::Rejected)) {
            return Some(crate::tr!("Kläre zuerst die offenen Fragen oder reihe den Intent neu ein."));
        }
        if action == IntentAction::Merge && (report.lines().next() != Some(PUBLICATION_PREPARED_PREFIX)
            || report.lines().nth(1) == Some(NO_GIT_CHANGES_MARKER) || !implementer_needs_review_snapshot(source))
        {
            return Some(crate::tr!("Kein unveröffentlichter Git-Snapshot mit Änderungen vorhanden."));
        }
    }
    None
}

fn initial_prompt_row<'a>(
    command: CommandId, id: String, created: u64, text: &str,
    names: impl Iterator<Item = &'a str>,
) -> (CommandId, std::sync::Arc<ArchivedMessage>) {
    let parts = names.map(|name| json!({"type":"file","name":name})).collect::<Vec<_>>();
    (command, std::sync::Arc::new(ArchivedMessage {
        sequence: 0, sample_revision: 0, captured_unix_ms: created,
        message: json!({"id":id,"type":"user","text":text,"parts":parts}),
    }))
}

#[derive(Default)]
pub(crate) struct SubagentView {
    owner: Option<(String, CommandId)>,
    list: Option<factory_protocol::subagents::SubagentPage>,
    selected: Option<String>,
    page: Option<factory_protocol::subagents::SubagentWindow>,
    request: Option<(u64, bool, String)>,
    retry: Option<(bool, String)>,
    read_failed: bool,
    refresh_after: Option<std::time::Instant>,
    keyboard_row: usize,
}

#[cfg(test)]
mod subagent_retry_tests {
    use super::*;

    #[test]
    fn subagent_initial_read_uses_history_skeleton_and_completion_removes_it() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(factory_protocol::subagents::CAPABILITY.into());
        let command = snapshot.commands[0].id;
        let project = snapshot.projects[0].id;
        app.open_session(project, command);
        app.subagents = SubagentView {
            owner: Some((app.server.to_string(), command)),
            list: Some(factory_protocol::subagents::SubagentPage {
                count: 1, entries: vec![], next_after: None,
            }),
            selected: Some("child".into()),
            request: Some((900, true, format!("/v1/commands/{command}/subagents/child"))),
            ..Default::default()
        };
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 720.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(app.session_subagents(ui, 0, 600.0));
            });
        });
        let bars = |output: &egui::FullOutput| output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect) if rect.rect.height() == 10.0)).count();
        assert!(bars(&draw(&mut app)) > 4);
        app.responses.insert(900, Ok(json!({
            "entries": [], "next_after": 0, "latest_sequence": 0, "more_newer": false
        })));
        assert_eq!(bars(&draw(&mut app)), 0);
    }

    #[test]
    fn subagent_reads_retry_the_exact_page_without_toasts() {
        for child in [false, true] {
            let mut app = crate::tests::fixture();
            let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.push(factory_protocol::subagents::CAPABILITY.into());
            let command = snapshot.commands[0].id;
            let project = snapshot.projects[0].id;
            app.open_session(project, command);
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App| {
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        app.session_subagents(ui, 0, 400.0);
                    });
                });
            };
            let path = if child {
                format!("/v1/commands/{command}/subagents/child?before=42")
            } else {
                format!("/v1/commands/{command}/subagents?after=child")
            };
            app.subagents.owner = Some((app.server.to_string(), command));
            app.subagents.request = Some((900, child, path.clone()));
            app.responses.insert(900, Err(crate::backend::Failure { message: "timeout".into(), uncertain: true }));
            draw(&mut app);
            assert_eq!(app.subagents.retry, Some((child, path.clone())));
            assert!(app.subagents.request.is_none(), "Retries must wait, not run every frame");
            assert!(app.notices.is_empty(), "Background retries need no user action");
            app.subagents.refresh_after = Some(std::time::Instant::now());
            app.online = false;
            draw(&mut app);
            assert!(app.subagents.request.is_none(), "Wait for connectivity");
            app.online = true;
            draw(&mut app);
            let (id, actual_child, actual_path) = app.subagents.request.clone().unwrap();
            assert_eq!((actual_child, actual_path), (child, path.clone()));
            app.responses.insert(id, Err(crate::backend::Failure { message: "timeout again".into(), uncertain: true }));
            draw(&mut app);
            assert!(app.notices.is_empty(), "Do not notify on automatic retries");
            assert_eq!(app.subagents.retry, Some((child, path)));
            app.subagents.refresh_after = Some(std::time::Instant::now());
            draw(&mut app);
            let id = app.subagents.request.as_ref().unwrap().0;
            let page = if child {
                json!({"entries":[],"next_after":0,"latest_sequence":0,"more_newer":false})
            } else {
                json!({"count":0,"entries":[]})
            };
            app.responses.insert(id, Ok(page));
            draw(&mut app);
            assert!(!app.subagents.read_failed);
            assert!(app.subagents.retry.is_none(), "Successful reads end the retry cycle");
            assert!(app.notices.is_empty());
        }
    }
}

impl App {
    fn subagent_read(&mut self, view: &mut SubagentView, child: bool, path: String) {
        if view.request.is_some() || !self.online { return; }
        let id = self.next_request;
        self.next_request += 1;
        self.in_flight.insert(id);
        self.backend.request(id, "GET".into(), path.clone(), serde_json::Value::Null);
        view.request = Some((id, child, path));
    }

    fn session_subagents(&mut self, ui: &mut egui::Ui, index: usize, height: f32) -> bool {
        let tab = &self.tabs[index];
        let Some(command) = self.snapshot.as_ref().filter(|s| server_supports(s, factory_protocol::subagents::CAPABILITY))
            .and_then(|s| viewed_execution(s, tab.root, tab.selected_execution))
            .filter(|c| c.kind == CommandKind::RunAgent && c.state != CommandState::Pending).map(|c| c.id) else { return false; };
        let owner = (self.server.to_string(), command);
        let mut view = std::mem::take(&mut self.subagents);
        // Keep at most one page per read type, and never apply a response to a different command.
        if let Some((id, child, path)) = view.request.clone() {
            if let Some(result) = self.responses.remove(&id) {
                view.request = None;
                if view.owner.as_ref() == Some(&owner) {
                    let result = result.map_err(|error| error.message).and_then(|value| {
                        if child {
                            serde_json::from_value(value).map(|page| view.page = Some(page))
                        } else {
                            serde_json::from_value(value).map(|list| view.list = Some(list))
                        }.map_err(|error| error.to_string())
                    });
                    match result {
                        Ok(()) => { view.read_failed = false; view.retry = None; }
                        Err(error) => {
                            view.retry = Some((child, path));
                            view.refresh_after = Some(std::time::Instant::now() + std::time::Duration::from_secs(8));
                            self.action_errors.push((crate::overview::now_ms(), error));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            view.read_failed = true;
                        }
                    }
                }
            }
        }
        if view.owner.as_ref() != Some(&owner) {
            let request = view.request;
            view = SubagentView { owner: if request.is_none() { Some(owner.clone()) } else { None }, request, ..Default::default() };
        }
        let path = format!("/v1/commands/{command}/subagents");
        let now = std::time::Instant::now();
        if view.request.is_none() && self.online && view.refresh_after.is_none_or(|t| t <= now) {
            if let Some((child, path)) = view.retry.take() {
                self.subagent_read(&mut view, child, path);
            }
        }
        if view.request.is_none() && view.retry.is_none() && view.list.as_ref().is_none_or(|page| page.count == 0)
            && view.refresh_after.is_none_or(|t| t <= now) && self.online {
            view.refresh_after = Some(now + std::time::Duration::from_secs(8));
            self.subagent_read(&mut view, false, path.clone());
        }
        let mut handled = false;
        if let Some(list) = view.list.clone().filter(|p| p.count > 0) {
            handled = true;
            let selected = view.selected.clone();
            let mut next = None;
            let mut list_page = None;
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height.max(0.0)), egui::Layout::bottom_up(egui::Align::Max), |ui| {
                if selected.is_some() && ui.button("main").clicked() { next = Some(None); }
                ui.menu_button(egui::RichText::new(format!("+ {} Subagents", list.count)).color(MUTED), |ui| {
                    let row_count = 1 + list.entries.len() + usize::from(list.next_after.is_some());
                    view.keyboard_row = view.keyboard_row.min(row_count - 1);
                    let (down,up,enter)=ui.input_mut(|input| (
                        input.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown),
                        input.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp),
                        input.consume_key(egui::Modifiers::NONE,egui::Key::Enter),
                    ));
                    if down { view.keyboard_row = (view.keyboard_row + 1) % row_count; }
                    if up { view.keyboard_row = (view.keyboard_row + row_count - 1) % row_count; }
                    if ui.selectable_label(view.keyboard_row==0,"main").clicked() || (enter && view.keyboard_row==0) {
                        next = Some(None); ui.close();
                    }
                    for (row,child) in list.entries.into_iter().enumerate() {
                        if ui.selectable_label(view.keyboard_row==row+1, child.title).clicked() || (enter && view.keyboard_row==row+1) {
                            next = Some(Some(child.session_id)); ui.close();
                        }
                    }
                    if let Some(cursor) = list.next_after {
                        if ui.selectable_label(view.keyboard_row==row_count-1,crate::tr!("Weitere laden")).clicked()
                            || (enter && view.keyboard_row==row_count-1) {
                            list_page = Some(format!("{path}?after={cursor}")); view.keyboard_row=0;
                        }
                    }
                    if ui.button(crate::tr!("Aktualisieren")).clicked() { list_page = Some(path.clone()); }
                });
                let available = ui.available_height().max(0.0);
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), available), egui::Layout::top_down(egui::Align::Min), |ui| {
                    if let Some(child) = selected.as_deref() {
                        if let Some(page) = &view.page {
                            let mut older = None;
                            let mut latest = false;
                            let rows = conversation::transcript_rows(page.history.entries.iter().cloned()
                                .map(|entry| (command, std::sync::Arc::new(entry))).collect(), None, command, None);
                            egui::ScrollArea::vertical().id_salt((command, child)).show(ui, |ui| {
                                if page.history.more_newer && ui.button(crate::tr!("Neueste Einträge anzeigen")).clicked() { latest=true; }
                                if let Some(cursor) = page.history.next_before {
                                    if ui.button(crate::tr!("Ältere Einträge laden...")).clicked() { older = Some(cursor); }
                                }
                                for row in conversation::display_rows_with_execution(&rows, false, self.snapshot.as_deref()) {
                                    conversation::show_display_row(ui, self, &row, false, true);
                                }
                                for asset in &page.files {
                                    if design::button(ui,egui::Button::new(crate::tr!("Anhang speichern: {}",asset.file.name)),design::offline(self.online)).clicked() {
                                        self.backend.save_subagent_file(asset.root_command_id,asset.file.clone());
                                    }
                                }
                            });
                            conversation::show_tool_dialog(ui.ctx(), &rows, self.online);
                            if latest { self.subagent_read(&mut view, true, format!("{path}/{child}")); }
                            else if let Some(cursor) = older { self.subagent_read(&mut view, true, format!("{path}/{child}?before={cursor}")); }
                        } else if view.request.is_some() { crate::skeleton::show(ui, crate::skeleton::Kind::History); }
                        else if ui.button(crate::tr!("Erneut versuchen")).clicked() {
                            self.subagent_read(&mut view, true, format!("{path}/{child}"));
                        }
                    } else { self.session_body_contents(ui, index, available); }
                });
            });
            if let Some(url) = list_page { self.subagent_read(&mut view, false, url); }
            if let Some(selection) = next.filter(|_| view.request.is_none()) {
                view.retry = None;
                view.read_failed = false;
                view.page = None;
                view.selected = selection;
                if let Some(child) = view.selected.clone() {
                    self.subagent_read(&mut view, true, format!("{path}/{child}"));
                }
            }
        }
        self.subagents = view;
        handled
    }
    pub fn draw_shell(&mut self, ctx: &egui::Context) {
        self.session_attachment_target = None;
        self.question_attachment_target = None;
        crate::project_sync_view::poll_status(self, ctx);
        crate::ai_providers::poll(self, ctx);
        crate::tab_activity::poll(self, ctx);
        if !self.online {
            self.enter_offline_mode();
            if (!self.connecting || self.error.is_some())
                && !self.available_projects().iter().any(|p| Some(p.id) == self.settings.project) {
                let first = self.available_projects().first().map(|p| p.id);
                self.set_project(first);
            }
        }
        if let Some(snapshot) = &self.snapshot {
            self.factory_flow.observe(&self.server, snapshot, self.online, crate::overview::now_ms());
        }
        // Migrate the former settings page from saved desktop navigation.
        if self.settings.page == Page::Settings {
            self.settings.page = Page::Tasks;
            self.settings_dirty = true;
            self.dialog = Some(Dialog::FactorySettings);
        }
        let snapshot = self.snapshot.clone();
        let _global_header = egui::TopBottomPanel::top("global-header")
            .exact_height(HEADER_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(17, 20, 26))
                    .inner_margin(egui::Margin {
                        bottom: 0,
                        ..egui::Margin::same(HEADER_PADDING)
                    }),
            )
            .show(ctx, |ui| {
                self.header_logo_and_status(ui);
                let collapsed = self.settings.sidebar_collapsed;
                let side_width = if collapsed { 56.0 } else { SIDEBAR_WIDTH };
                let toggle_rect = egui::Rect::from_min_size(
                    egui::pos2(side_width - 6.0 - design::ICON_BUTTON_SIZE,
                        HEADER_HEIGHT - design::ICON_BUTTON_SIZE),
                    egui::Vec2::splat(design::ICON_BUTTON_SIZE));
                let mut toggle_ui = ui.new_child(egui::UiBuilder::new().id_salt("sidebar-toggle").max_rect(toggle_rect));
                let toggle = design::flat_icon_button(&mut toggle_ui,
                        if collapsed { egui_phosphor::regular::CARET_DOUBLE_RIGHT } else { egui_phosphor::regular::CARET_DOUBLE_LEFT },
                        if collapsed { crate::tr!("Menü ausklappen") } else { crate::tr!("Menü einklappen") }, None);
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-sidebar-toggle"), toggle.rect));
                if toggle.clicked() {
                    self.settings.sidebar_collapsed = !collapsed;
                    self.settings_dirty = true;
                }
                if !self.tabs.is_empty() {
                    ui.add_space(design::ICON_BUTTON_SIZE + HEADER_ROW_GAP);
                    ui.horizontal(|ui| {
                        ui.add_space(if self.settings.sidebar_collapsed { 56.0 } else { SIDEBAR_WIDTH });
                        self.header_tabs(ui);
                    });
                }
            });
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-global-header"), _global_header.response.rect));
        let _sidebar =
            egui::SidePanel::left("sidebar")
                .exact_width(if self.settings.sidebar_collapsed { 56.0 } else { SIDEBAR_WIDTH })
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(19, 22, 28))
                        .inner_margin(0),
                )
                .show(ctx, |ui| {
                    let collapsed = self.settings.sidebar_collapsed;
                    // Keep the content inset, but let scrolling and the scrollbar
                    // cover the entire panel. Moving the bar's outer gap inward
                    // preserves the width reserved for it and thus the menu layout.
                    let scroll = &mut ui.spacing_mut().scroll;
                    scroll.bar_inner_margin += scroll.bar_outer_margin;
                    scroll.bar_outer_margin = 0.0;
                    let viewport_height = ui.available_height() - if collapsed { 12.0 } else { 36.0 };
                    let _menu = egui::ScrollArea::vertical()
                        .id_salt(("sidebar-scroll", collapsed))
                        .scroll_bar_visibility(if collapsed {
                            egui::scroll_area::ScrollBarVisibility::AlwaysHidden
                        } else { egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded })
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::new().inner_margin(if collapsed { 6 } else { 18 }).show(ui, |ui| {
                            if collapsed { ui.spacing_mut().button_padding = egui::vec2(6.0, 6.0); }
                            ui.spacing_mut().item_spacing.y = design::MAIN_MENU_ITEM_GAP;
                            if !collapsed { ui.colored_label(MUTED, crate::tr!("PROJEKT")); }
                            let mut selected_project = self.settings.project;
                            if self.available_projects().is_empty() {
                                let width = ui.available_width();
                                let create = design::accent_button(ui, egui::Button::new(if collapsed { egui_phosphor::regular::FOLDER_PLUS } else { crate::tr!("Projekt anlegen") })
                                    .min_size(egui::vec2(width, 36.0)),
                                    design::offline(self.online).or(self.models.configuration_pending()
                                         .then_some(crate::tr!("Verbindung und OpenCode-Einrichtung werden geprüft …"))), BLUE.gamma_multiply(0.7))
                                     .on_hover_text(crate::tr!("Projekt anlegen"));
                                 create.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, create.enabled(), crate::tr!("Projekt anlegen")));
                                #[cfg(test)]
                                ui.ctx().data_mut(|data| {
                                    data.remove::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"));
                                    data.insert_temp(egui::Id::new("test-create-first-project"), (create.rect, create.enabled()));
                                });
                                if create.clicked() { self.begin_project_creation(); }
                            } else if collapsed {
                                let selector = crate::project_logo::rail_picker(ui, self.available_projects(), &mut selected_project,
                                    |project| self.project_overview_attention(snapshot.as_deref(), project),
                                    self.factory_flow.animations_enabled());
                                if selected_project != self.settings.project { self.select_project(selected_project); }
                                let menu = ui.add_enabled_ui(self.online, |ui| {
                                    let response = design::navigation_icon(ui, egui_phosphor::regular::DOTS_THREE_VERTICAL,
                                        crate::tr!("Projektmenü"), false, &[], None, "");
                                    design::rail_popup(&response).show(|ui| {
                                        egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 32.0).max(0.0))
                                            .show(ui, |ui| self.project_menu(ui));
                                    });
                                    response
                                }).inner;
                                menu.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, self.online, crate::tr!("Projektmenü")));
                                #[cfg(test)]
                                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-project-controls"), (selector.rect, menu.rect)));
                                design::disabled_tooltip(menu, design::offline(self.online)).on_hover_text(crate::tr!("Projektmenü"));
                            } else {
                            ui.horizontal(|ui| {
                                let width =
                                     (ui.available_width() - design::RAIL_BUTTON_SIZE.x - ui.spacing().item_spacing.x)
                                        .max(60.0);
                                let selector = crate::project_logo::project_picker(
                                     ui, width, self.available_projects(), &mut selected_project,
                                     |project| self.project_overview_attention(snapshot.as_deref(), project),
                                     self.factory_flow.animations_enabled(),
                                 );
                                 if selected_project != self.settings.project {
                                     self.select_project(selected_project);
                                }
                                let menu = ui
                                    .add_enabled_ui(self.online, |ui| {
                                        let response = design::navigation_icon(ui, egui_phosphor::regular::DOTS_THREE_VERTICAL,
                                            crate::tr!("Projektmenü"), false, &[], None, "");
                                        egui::Popup::menu(&response).show(|ui| self.project_menu(ui));
                                        response
                                    })
                                    .inner;
                                menu.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        self.online,
                                        crate::tr!("Projektmenü"),
                                    )
                                });
                                #[cfg(test)]
                                ui.ctx().data_mut(|data| {
                                    data.insert_temp(
                                        egui::Id::new("test-project-controls"),
                                        (selector.rect, menu.rect),
                                    )
                                });
                                design::disabled_tooltip(menu, design::offline(self.online))
                                    .on_hover_text(crate::tr!("Projektmenü"));
                            });
                            }
                              ui.add_space(8.0);
                             if collapsed {
                                 for page in [Page::Sessions, Page::Tasks] {
                                     let action_blocked = if page == Page::Sessions {
                                         snapshot.as_deref().and_then(|s| crate::directs::create_blocked(self, s))
                                     } else { None };
                                     let blocked = design::offline(self.online || page.available_offline())
                                         .or_else(|| design::no_project(self.project().is_none()))
                                         .or(action_blocked)
                                         .or(design::no_project(self.settings.project.is_none()));
                                     let label = if page == Page::Tasks { crate::tr!("+ Intent") } else { crate::tr!("+ Chat") };
                                     let icon = if page == Page::Sessions { egui_phosphor::regular::CHAT_CIRCLE } else { egui_phosphor::regular::LIST_CHECKS };
                                     let add = design::navigation_action_button(ui, icon, label, blocked, true);
                                     add.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, add.enabled(), label));
                                     #[cfg(test)]
                                     ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-rail-add", page)), (add.rect, add.enabled())));
                                     if add.on_hover_text(label).clicked() {
                                         if page == Page::Tasks { self.new_task(); }
                                         else if let Some(project) = self.settings.project { crate::directs::create(self, project); }
                                     }
                                 }
                             }
                             let selected_page = (self.active_tab == 0).then(|| self.page());
                            let reveal_selected = selected_page.is_some_and(|page| {
                                ui.ctx().data_mut(|data| {
                                    let id = egui::Id::new("sidebar-last-page");
                                    let changed = data.get_temp::<Page>(id) != Some(page);
                                    data.insert_temp(id, page);
                                    changed
                                })
                            });
                             let attention = self.settings.project.and_then(|project|
                                 self.project_overview_attention(snapshot.as_deref(), project));
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-overview-navigation-attention"), attention));
                              for page in [
                                  Page::Sessions, Page::Tasks, Page::Overview,
                                   Page::Releases, Page::Synchronization, Page::ProjectActivity,
                               ] {
                                  let release_running = page == Page::Releases && self.online
                                      && self.settings.project.is_some_and(|project| crate::releases::is_running(self, project));
                                     let (mut badges, hint) = if matches!(page, Page::Overview | Page::Sessions | Page::ProjectActivity)
                                       || !self.online && matches!(page, Page::Tasks | Page::ProjectActivity) {
                                       (Vec::new(), String::new())
                                  } else {
                                     snapshot.as_deref().zip(self.settings.project).map_or_else(
                                         || (Vec::new(), String::new()),
                                           |(s, project)| {
                                               if server_supports(s, factory_protocol::desktop_reads::CAPABILITY) {
                                                  // A paged snapshot cannot supply navigation totals.
                                                  self.navigation_counts.as_ref().filter(|n| n.project_id==project)
                                                      .map_or_else(|| (Vec::new(),if self.desktop_window.as_ref()
                                                          .is_none_or(|(query,_,_,_,_)|query.navigation_project!=Some(project)) {
                                                          crate::tr!("Wird bereits geladen.").into()
                                                      } else {crate::tr!("Für die Menüzähler ist ein Factory-Server-Update erforderlich.").into()}),
                                                          |n| indexed_navigation_badges(n,page))
                                              } else {
                                                  project_navigation_badges_with_archive(
                                                      s, project, page, &self.settings.archived_orchestrator_failures, &self.intent_archive_refs)
                                              }
                                          },
                                     )
                                 };
                                     if page == Page::Sessions {
                                         badges = snapshot.as_deref().zip(self.settings.project).map_or_else(Vec::new,
                                             |(s, project)| crate::directs::navigation_badges(
                                                 s, project, self.online, self.navigation_counts.as_ref()));
                                     }
                                     let blocked = design::offline(self.online || page.available_offline())
                                        .or_else(|| design::no_project(self.project().is_none()));
                                    let row = ui.add_enabled_ui(blocked.is_none(), |ui| {
                                        let selected = selected_page == Some(page) && self.project().is_some();
                                       if collapsed {
                                           let indicator = if page == Page::Overview { attention.map(crate::overview::FactoryAttention::rail_indicator) }
                                               else if page == Page::Sessions { snapshot.as_deref().zip(self.settings.project)
                                                   .and_then(|(s, project)| crate::directs::navigation_indicator(s, project, self.online, self.navigation_counts.as_ref())) }
                                               else if page == Page::Synchronization && blocked.is_none() {
                                                   Some(crate::project_sync_view::rail_indicator(self))
                                               } else if release_running {
                                                   Some(design::RowIndicator::Activity(BLUE, crate::tr!("Release läuft")))
                                               } else { None };
                                            design::navigation_icon(ui, page.icon(), page.title(), selected, &badges, indicator, &hint)
                                       } else if page == Page::Overview {
                                            crate::overview::navigation(ui, selected, attention, self.factory_flow.animations_enabled())
                                        } else if matches!(page, Page::Tasks | Page::Sessions) {
                                             let (indicator, label, action_blocked) = if page == Page::Tasks {
                                                  (None, crate::tr!("+ Intent"), None)
                                             } else {
                                                 let indicator = snapshot.as_deref().zip(self.settings.project)
                                                     .and_then(|(s, project)| crate::directs::navigation_indicator(
                                                         s, project, self.online, self.navigation_counts.as_ref()));
                                                  (indicator, crate::tr!("+ Chat"),
                                                     snapshot.as_deref().and_then(|s| crate::directs::create_blocked(self, s)))
                                             };
                                             let (row, rect) = design::navigation_row_with_trailing_action(
                                                 ui, page.icon(), page.title(), selected, &badges, indicator,
                                                 self.factory_flow.animations_enabled());
                                             let reason = blocked.or(action_blocked)
                                                 .or(design::no_project(self.settings.project.is_none()));
                                              let icon = if page == Page::Sessions { egui_phosphor::regular::CHAT_CIRCLE } else { egui_phosphor::regular::LIST_CHECKS };
                                              let add = ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui|
                                                   design::navigation_action_button(ui, icon, label, reason, false)).inner;
                                             if add.clicked() {
                                                 if page == Page::Tasks {
                                                     self.new_task();
                                                 } else if let Some(project) = self.settings.project {
                                                     crate::directs::create(self, project);
                                                 }
                                             }
                                             row
                                        } else if page == Page::ProjectActivity {
                                             let row = design::navigation_row_with_icon(ui,
                                                 Some(page.icon()), page.title(), selected, None);
                                            row
                                        } else if page == Page::Synchronization && blocked.is_none() {
                                           crate::project_sync_view::navigation(ui, self, selected)
                                       } else if release_running {
                                           design::navigation_row_with_activity(ui, page.icon(), page.title(), selected,
                                                 self.factory_flow.animations_enabled(), BLUE, crate::tr!("Release läuft"))
                                       } else {
                                           design::navigation_row_with_badges(ui, Some(page.icon()), page.title(), selected, &badges)
                                       }
                                   }).inner;
                                  let row = design::disabled_tooltip(row, blocked);
                                   let row = if hint.is_empty() || collapsed { row } else {
                                      design::InfoTooltip::new(page.title(), "")
                                          .section(crate::tr!("Status"), hint).show(row)
                                  };
                                  #[cfg(test)]
                                  ui.ctx().data_mut(|d| {
                                       d.insert_temp(egui::Id::new(("test-project-navigation", page)), row.rect);
                                       d.insert_temp(egui::Id::new(("test-project-navigation-enabled", page)), row.enabled());
                                      d.insert_temp(egui::Id::new(("test-project-navigation-badges", page)), badges.clone());
                                  });
                                if reveal_selected && selected_page == Some(page) {
                                    row.scroll_to_me(Some(egui::Align::Center));
                                }
                                if row.clicked() {
                                    self.set_page(page);
                                }
                            }
                            ui.add_space(16.0);
                            ui.separator();
                              ui.add_space(10.0);
                               if !collapsed { ui.colored_label(MUTED, "FACTORY"); }
                               for page in [
                                  Page::Infrastructure,
                                  Page::Diagnostics,
                              ] {
                                  let blocked = design::offline(self.online || page.available_offline());
                                  let row = ui.add_enabled_ui(blocked.is_none(), |ui| {
                                     if collapsed { design::navigation_icon(ui, page.icon(), page.title(), selected_page == Some(page), &[], None, "") }
                                     else { design::navigation_row_with_icon(ui, Some(page.icon()), page.title(), selected_page == Some(page), None) }
                                 }).inner;
                                 let row = design::disabled_tooltip(row, blocked);
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(
                                        egui::Id::new(("test-factory-navigation", page)),
                                        row.rect,
                                    )
                                });
                                if reveal_selected && selected_page == Some(page) {
                                    row.scroll_to_me(Some(egui::Align::Center));
                                }
                                if row.clicked() {
                                    self.set_page(page);
                                }
                            }
                              crate::ai_providers::menu(ui, self);
                              if collapsed {
                                  if design::navigation_icon(ui, Page::Settings.icon(), Page::Settings.title(), false, &[], None, "").clicked() {
                                      self.set_page(Page::Settings);
                                  }
                                  let about = design::navigation_icon(ui, egui_phosphor::regular::INFO, crate::tr!("About"), false, &[], None,
                                      concat!("YoloForge GUI ", env!("CARGO_PKG_VERSION")));
                                  #[cfg(test)]
                                  ui.data_mut(|d| d.insert_temp(egui::Id::new("test-sidebar-version"), about.rect));
                                  if about.clicked() { self.dialog = Some(Dialog::About); }
                                  return;
                              }
                             let version = egui::WidgetText::from(RichText::new(
                                concat!("YoloForge GUI ", env!("CARGO_PKG_VERSION")),
                             ).color(ui.visuals().hyperlink_color))
                             .into_galley(ui, None,
                                 ui.available_width() - design::ICON_BUTTON_SIZE - ui.spacing().item_spacing.x,
                                 egui::TextStyle::Body);
                            // Round the available space down so egui's layout rounding
                            // can't introduce overflow. With no spare room, scroll the
                             // footer together with the menu.
                             let used_height = ui.next_widget_position().y - ui.min_rect().top();
                             let footer_height = version.size().y.max(design::ICON_BUTTON_SIZE).round_ui();
                             let extra = (viewport_height - used_height - footer_height)
                                 .floor_ui();
                            if extra > 0.0 {
                                ui.add_space(extra);
                            }
                              ui.horizontal(|ui| {
                                  let blocked = design::offline(self.online || Page::Settings.available_offline());
                                  let settings = design::flat_icon_button(
                                      ui, Page::Settings.icon(), Page::Settings.title(), blocked);
                                  if settings.clicked() {
                                      self.set_page(Page::Settings);
                                  }
                                  let version = ui.link(version).on_hover_text(crate::tr!("About"));
                                  #[cfg(test)]
                                  ui.ctx().data_mut(|d| d.insert_temp(
                                      egui::Id::new("test-sidebar-version"), version.rect,
                                  ));
                                   if version.clicked() {
                                       self.dialog = Some(Dialog::About);
                                   }
                               });
                            });
                        });
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("test-sidebar-viewport"), _menu.inner_rect);
                        d.insert_temp(
                            egui::Id::new("test-sidebar-content-height"), _menu.content_size.y,
                        );
                    });
                });
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-sidebar-panel"), _sidebar.response.rect));
        let session_index = self.active_tab.checked_sub(1).filter(|&index| index < self.tabs.len());
        let _header = egui::TopBottomPanel::top("breadcrumb")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin {
                        bottom: 0,
                        ..egui::Margin::symmetric(22, PAGE_HEADER_PADDING)
                    }),
            )
            .show(ctx, |ui| {
                if let Some(index) = session_index {
                    self.session_header(ui, index);
                } else {
                    let page = self.page();
                    let project = (!page.global()).then(|| self.project()).flatten();
                    let name = project.map_or("Factory", |p| p.name.as_str());
                    let breadcrumb = if !page.global() && self.available_projects().is_empty() {
                        "Factory".to_owned()
                    } else { format!("{name}  ›  {}", page.title()) };
                    let breadcrumb = egui::Label::new(RichText::new(breadcrumb)
                        .size(design::PAGE_TITLE_FONT_SIZE)).truncate();
                    let chat_project = project.filter(|_| matches!(page, Page::Overview | Page::Releases)).map(|p| p.id);
                    page_header_row(ui, |ui| {
                        if let Some(project) = chat_project {
                              let open = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                 if page == Page::Overview {
                                     let _right = ui.available_rect_before_wrap().right();
                                     let activity = design::opencode_activity_toggle(
                                         ui, !self.settings.hide_overview_session_activity,
                                     );
                                     if activity.clicked() {
                                         self.settings.hide_overview_session_activity =
                                             !self.settings.hide_overview_session_activity;
                                         self.settings_dirty = true;
                                         self.factory_flow.reset_card_positions();
                                     }
                                     #[cfg(test)]
                                     ui.data_mut(|d| {
                                         d.insert_temp(egui::Id::new("test-flow-session-activity"), activity.rect);
                                         d.insert_temp(egui::Id::new("test-flow-right-edge"), _right);
                                     });
                                 }
                                 if page == Page::Releases {
                                     crate::releases::new_release_button(ui, self);
                                 }
                                  let open = design::button(ui, egui::Button::new(format!("{}  {}", egui_phosphor::regular::CHAT_CIRCLE, crate::tr!("Neuer Chat"))),
                                    design::offline(self.online));
                                 if page == Page::Overview {
                                     ui.label(crate::tr!("Fragen oder Probleme?"));
                                 }
                                 if page == Page::Releases {
                                     ui.label(crate::tr!("Release-Script ändern?"));
                                 }
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(breadcrumb));
                                open
                            }).inner;
                            #[cfg(test)]
                             ui.data_mut(|d| d.insert_temp(egui::Id::new("test-header-new-chat"), open.rect));
                            if open.clicked() {
                                 crate::directs::create(self, project);
                            }
                        } else if let Some(project) = self.settings.project.filter(|_| page == Page::Synchronization) {
                            crate::project_agents::refresh_navigation_role(self, ui, project);
                            let open = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let color = crate::project_agents::navigation_role_working(self, project, "merger")
                                    .then(|| if self.factory_flow.animations_enabled() {
                                        crate::connection_info::pulse_color(ui.ctx(), BLUE)
                                    } else { BLUE });
                                let open = design::status_icon_button(ui, egui_phosphor::regular::PLUGS_CONNECTED,
                                    crate::tr!("Integrator öffnen"), design::offline(self.online), color);
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(breadcrumb));
                                open
                            }).inner;
                            #[cfg(test)]
                            ui.data_mut(|d| d.insert_temp(egui::Id::new("test-header-integrator"), open.rect));
                            if open.clicked() {
                                if let Some(integration) = crate::project_sync_view::state(self, project)
                                    .and_then(|state| state.integration.check.as_ref()).map(|check| check.integration) {
                                    crate::project_merger_view::open_validation(self, project, integration);
                                } else {
                                    crate::project_merger_view::open(self, project);
                                }
                            }
                        } else {
                            ui.add(breadcrumb);
                        }
                    });
                    ui.expand_to_include_y(ui.min_rect().bottom() + f32::from(PAGE_HEADER_PADDING));
                }
            });
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-page-header"), _header.response.rect));
        let session_visible = self.active_tab != 0;
        {
            use factory_protocol::desktop_reads::{Bucket,ViewQuery};
            self.retain_indexed_contexts();
            let mut query=ViewQuery { project:self.settings.project,navigation_project:self.settings.project,
                independent_sync_status:self.snapshot.as_ref().is_some_and(|snapshot|
                    crate::model::server_supports(snapshot,factory_protocol::project_sync::STATUS_CAPABILITY)),
                overview_project:self.settings.project,..Default::default() };
            if let Some(tab)=self.active_tab.checked_sub(1).and_then(|i|self.tabs.get(i)) {
                if tab.merger && tab.awaiting_session {
                    query.view="metadata".into();
                } else {
                    query.view="intent".into();
                    query.intent=tab.intent;
                    if let Some(direct)=tab.direct_id {
                        query.direct=Some(direct);
                        query.project=Some(tab.project);
                    } else {
                        query.session=Some(tab.root);
                    }
                }
            } else {
                query.view=match self.page() {
                    Page::Tasks=>"tasks",
                    Page::Overview if query.project.is_some()=>"overview",
                    Page::Infrastructure=>"infrastructure",
                    Page::Sessions|Page::Orchestrator|Page::Reviewer|
                        Page::Supervisor|Page::Memorizer|Page::Merger=>"sessions",
                    _=>"metadata",
                }.into();
                if matches!(query.view.as_str(),"tasks"|"sessions") { query.q=self.query.clone(); }
                if query.view=="tasks" {
                    query.bucket=match self.task_filter { 1=>Bucket::Draft,2=>Bucket::Archive,_=>Bucket::Active };
                }
                if query.view=="sessions" {
                    query.closed=self.sessions_closed;
                    query.archived=self.settings.archived_orchestrator_failures.iter().copied().collect();
                    query.role=session_query_role(self.page()).into();
                }
            }
            self.backend.set_desktop_scope(query);
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(22, 25, 31))
                    .inner_margin(if (session_visible && self.online)
                        || (!session_visible && self.page() == Page::Overview) { 0 } else { 24 }),
            )
            .show(ctx, |ui| {
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-page-content"), ui.max_rect()));
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-view-loading"), false));
                if self.active_tab != 0 || !self.online || self.page() != Page::Overview || self.snapshot.is_none() {
                    self.factory_flow.reset_card_positions();
                }
                if self.active_tab == 0 {
                    crate::view_background::paint(ui, if self.available_projects().is_empty() && !self.page().global() {
                        Page::Overview
                    } else { self.page() });
                }
                if self.active_tab == 0 && self.snapshot.is_some() && !self.page().global() && self.available_projects().is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(egui::RichText::new(crate::tr!("Noch kein Projekt angelegt")).size(24.0).color(MUTED));
                    });
                    return;
                }
                if self.active_tab == 0 && self.page() == Page::Synchronization && self.settings.project.is_some() {
                    crate::project_sync_view::show(ui, self);
                    return;
                }
                if self.active_tab == 0 && self.page() == Page::Overview && !self.online && self.connecting && self.error.is_none() {
                    crate::overview::show_loading(ui);
                    return;
                }
                if self.connecting && self.error.is_none() && self.snapshot.is_none() && self.page()!=Page::Diagnostics {
                    use crate::skeleton::{self, Kind};
                    skeleton::show(ui, if session_visible { Kind::History } else { skeleton::for_page(self.page()) });
                    return;
                }
                if !self.online && self.page() != Page::Diagnostics {
                    crate::offline::show(ui, self);
                    return;
                }
                // The old snapshot remains useful for global navigation, but must
                // never be rendered as the newly selected project's content.
                if self.online && self.active_tab==0 && matches!(self.page(),Page::Overview|Page::Infrastructure)
                    && self.snapshot.as_ref().is_some_and(|s| crate::model::server_supports(
                        s, factory_protocol::desktop_reads::CAPABILITY)
                        && (self.backend.is_connected() || self.desktop_window.is_some()
                            || crate::model::server_supports(s, factory_protocol::desktop_reads::SCROLL_CAPABILITY)))
                    && self.desktop_window.as_ref().is_none_or(|(query, ..)|
                        !self.backend.desktop_scope_is_current(query))
                {
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-view-loading"), true));
                    if self.page()==Page::Overview {
                        crate::overview::show_loading(ui);
                        return;
                    }
                    use crate::skeleton::{self, Kind};
                    skeleton::show(ui, if session_visible { Kind::History } else { skeleton::for_page(self.page()) });
                    return;
                }
                if self.active_tab > 0 {
                    self.session_tab(ui);
                    return;
                }
                if self.page() == Page::Releases && self.settings.project.is_some() {
                    crate::releases::show(ui, self);
                    return;
                }
                if self.page() == Page::Infrastructure {
                    crate::infrastructure::show(ui, self);
                    return;
                }
                if self.snapshot.is_none() && self.page() != Page::Diagnostics {
                    ui.vertical_centered(|ui| {
                        ui.add_space(80.0);
                        ui.heading(crate::tr!("Deine Factory im Blick"));
                        ui.label(crate::tr!("Mit einem Server verbinden oder eine lokale Factory starten."));
                        if ui.button(crate::tr!("Verbindung einrichten …")).clicked() {
                            self.dialog = Some(Dialog::Onboarding);
                        }
                    });
                    return;
                }
                if !self.page().global() && self.settings.project.is_none() {
                    ui.heading(crate::tr!("Projekt auswählen"));
                    return;
                }
                match self.page() {
                      Page::Tasks => self.tasks(ui),
                     Page::Releases => {},
                     Page::Synchronization => {},
                    Page::ProjectActivity => crate::project_agents::show(self, ui),
                    Page::Sessions | Page::Orchestrator | Page::Reviewer | Page::Supervisor | Page::Memorizer | Page::Merger => {
                        self.session_list(ui, self.page())
                    }
                    Page::Diagnostics => self.diagnostics(ui),
                    Page::Settings => {}
                    Page::Overview => crate::overview::show(ui, self),
                    Page::Infrastructure => {}
                }
            });
    }
    pub(crate) fn handle_file_drop(&mut self, ctx: &egui::Context) {
        // Consume once, including when egui performs multiple layout passes.
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if self.image_preview.is_some() {
            return;
        }
        let paths = dropped
            .iter()
            .filter_map(|file| file.path.clone())
            .collect::<Vec<_>>();
        if dropped.len() > paths.len() {
            self.notice(crate::tr!("Ein Anhang enthält keinen lokalen Dateipfad. Bitte über „Dateien/Bilder hinzufügen“ auswählen."));
        }
        if !paths.is_empty() {
            if let Some(Dialog::Task(task)) = &self.dialog {
                if task.read_only {
                    self.notice(crate::tr!("Diese Aufgabenansicht ist schreibgeschützt. Zum Anhängen einen bearbeitbaren Auftrag öffnen."));
                } else if task.request.is_none() {
                    self.backend.load_attachments(task.id, paths);
                    self.project_notice(crate::app::ToastKind::Info, Some(task.draft.project), crate::tr!("Anhänge werden geladen …"));
                } else {
                    self.notice(
                        crate::tr!("Diese Aufgabe wurde bereits gesendet. Bitte einen neuen Entwurf öffnen."),
                    );
                }
            } else if let Some(target) = self.native_attachment_target() {
                self.backend.load_native_attachments(self.server.clone(), target, paths);
                let project = self.active_tab.checked_sub(1).and_then(|i| self.tabs.get(i)).map(|tab| tab.project);
                self.project_notice(crate::app::ToastKind::Info, project, crate::tr!("Anhänge werden geladen …"));
            } else {
                self.notice(crate::tr!("Zum Anhängen bitte einen bearbeitbaren Aufgaben- oder Session-Prompt öffnen."));
            }
        }
    }
    fn header_connection_status(&self) -> (String, Color32) {
        if self.online {
            (crate::tr!("Verbunden").into(), GREEN)
        } else if self.connecting {
            let endpoint = url::Url::parse(&self.server).ok();
            let host = endpoint.as_ref().and_then(url::Url::host_str).unwrap_or(&self.server);
            (crate::tr!("Verbinde ... {host}", host = host), BLUE)
        } else {
            (crate::tr!("Nicht verbunden").into(), MUTED)
        }
    }

    fn header_actions(&mut self, ui: &mut egui::Ui, budget: f32) {
        use crate::connection_info::{header_factory, header_personal, header_project, header_runners, HeaderItem};
        let project = header_project(self);
        let project_id = project.map(|project| project.id);
        let gap = ui.spacing().item_spacing.x;
        let local_width = if project.is_some() { HeaderItem::MIN_WIDTH } else { 0.0 };
        let local_gap = if project.is_some() { gap } else { 0.0 };
        let available = (budget - local_gap).max(HeaderItem::MIN_WIDTH + local_width);
        let (status, color) = self.header_connection_status();
        let factory = header_factory(ui, self, project_id, &status, color, (available - local_width).min(320.0));
        let personal = project.map(|project| header_personal(ui, self, project, (available - factory.width()).min(155.0)));
        let mut width = factory.width() + local_gap + personal.as_ref().map_or(0.0, HeaderItem::width);
        let runners = header_runners(ui, self, project_id);
        let runner_width = runners.iter().map(|(_, item)| item.width() + gap).sum::<f32>();
        let show_runners = width + runner_width <= budget;
        if show_runners { width += runner_width; }
        let rect = ui.available_rect_before_wrap();
        let left = rect.right() - width;
        let mut actions = ui.new_child(egui::UiBuilder::new()
            .id_salt("header-actions")
            .max_rect(egui::Rect::from_min_size(
                egui::pos2(left, rect.top()), egui::vec2(width, design::ICON_BUTTON_SIZE),
            ))
            .layout(egui::Layout::right_to_left(egui::Align::Center)));
        let local = personal.map(|personal| actions.push_id("local-copy", |ui| personal.show(ui)).inner);
        let mut runner_clicked = None;
        if show_runners {
            for (id, runner) in runners.iter().rev() {
                let response = actions.push_id(id, |ui| runner.show(ui)).inner;
                if response.clicked() { runner_clicked = Some(*id); }
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-header-runner", *id)), response.rect));
            }
        }
        let connection = actions.push_id("factory", |ui| factory.show(ui)).inner;
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("test-header-connect"), connection.rect);
            d.insert_temp(egui::Id::new("test-header-local-copy"), local.as_ref().map(|local| local.rect));
        });
        if connection.clicked() {
            self.dialog = Some(if self.connection_active() { Dialog::ConnectionInfo } else { Dialog::Onboarding });
        } else if let Some(id) = runner_clicked {
            if let Some((name, metadata)) = crate::connection_info::runner_identity(self, id) {
                crate::dialogs::RunnerEditor::open(self, id, name, metadata);
            }
        } else if let Some(project) = project_id.filter(|_| local.is_some_and(|local| local.clicked())) {
            self.dialog = Some(Dialog::local_copy(project));
        }
    }

    fn header_logo_and_status(&mut self, ui: &mut egui::Ui) {
        let (logo_size, logo_uri, logo_bytes) = if self.settings.sidebar_collapsed {
            (
                egui::Vec2::splat(36.0),
                "bytes://yolosquarelogo.png",
                include_bytes!("../../../assets/icons/yolosquarelogo.png").as_slice(),
            )
        } else {
            (
                egui::vec2(HEADER_LOGO_HEIGHT * (1540.0 / 558.0), HEADER_LOGO_HEIGHT).round_ui(),
                "bytes://yoloforgelogo.png",
                include_bytes!("../../../yoloforgelogo.png").as_slice(),
            )
        };
        // The logo sits over the sidebar, so it can extend beside the tabs
        // without making the action row taller than the buttons.
        let logo_rect = egui::Rect::from_min_size(ui.available_rect_before_wrap().min, logo_size);
        self.header_actions(ui, ui.available_width() - logo_size.x.ceil() - 8.0);
        let logo = ui.interact(logo_rect, ui.make_persistent_id("header-logo"), egui::Sense::click());
        egui::Image::from_bytes(logo_uri, logo_bytes).paint_at(ui, logo_rect);
        logo.widget_info(|| egui::WidgetInfo::labeled(
            egui::WidgetType::Button, true, crate::tr!("Zurück zur Factory"),
        ));
        if logo.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(crate::tr!("Zurück zur Factory")).clicked()
        {
            self.active_tab = 0;
        }
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("test-header-logo"), logo_rect);
            d.insert_temp(egui::Id::new("test-header-logo-uri"), logo_uri);
        });
    }

    fn header_tabs(&mut self, ui: &mut egui::Ui) {
        use egui_phosphor::regular::{CARET_LEFT, CARET_RIGHT};

        const TAB_WIDTH: f32 = 188.0;
        type TabKey = (ProjectId, Option<TicketId>, Option<CommandId>);
        let tab_key = |tab: &crate::app::SessionTab| -> TabKey { (tab.project, tab.intent,
            tab.direct_id.or_else(|| tab.intent.is_none().then_some(tab.root))) };
        let state_id = ui.id().with("session-tab-strip-state");
        let delta_id = state_id.with("pending-scroll");
        ui.add_enabled_ui(self.online, |ui| ui.with_layout(egui::Layout::left_to_right(egui::Align::Max), |ui| {
            let gap = ui.spacing().item_spacing.x;
            let remaining = ui.available_width();
            let content_width = (self.tabs.len() as f32 * (TAB_WIDTH + gap) - gap).max(0.0);
            let overflow = content_width > remaining;
            let viewport_width = (remaining - if overflow {
                2.0 * (design::ICON_BUTTON_SIZE + gap)
            } else { 0.0 }).max(1.0);
            let active_index = self.active_tab.checked_sub(1).filter(|&i| i < self.tabs.len());
            let active_key = active_index.map(|i| tab_key(&self.tabs[i]));
            let (previous_offset, previous_active, previous_width) = ui.ctx().data_mut(|d| {
                d.get_temp::<(f32, Option<TabKey>, f32)>(state_id).unwrap_or_default()
            });
            let reveal_active = active_key != previous_active || (viewport_width - previous_width).abs() > 1.0;
            // Pixel scrolling deliberately does not snap to tab boundaries. Partial
            // tabs at the edges make the strip's continuation visible.
            let step = (viewport_width * 0.65).max(40.0);
            let mut delta = ui.ctx().data_mut(|d| d.remove_temp::<f32>(delta_id)).unwrap_or(0.0);
            if overflow && design::icon_button(ui, CARET_LEFT, crate::tr!("Tabs nach links"), design::offline(self.online)
                .or((previous_offset <= 0.5).then_some(crate::tr!("Keine weiteren Tabs links.")))).clicked() {
                delta += step;
            }
            let mut close = None;
            let scroll = ui.allocate_ui_with_layout(
                egui::vec2(viewport_width, design::SECTION_TAB_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    // Use the normal vertical wheel as well as horizontal trackpad gestures.
                    ui.style_mut().always_scroll_the_only_direction = true;
                    egui::ScrollArea::horizontal()
                    .id_salt("session-tab-strip")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .auto_shrink([false, true])
                    .max_width(viewport_width)
                    .show(ui, |ui| {
                        if delta != 0.0 { ui.scroll_with_delta(egui::vec2(delta, 0.0)); }
                        ui.horizontal(|ui| {
                             for (index, tab) in self.tabs.iter().enumerate() {
                                 let status = self.top_tab_status(index);
                                 ui.push_id(tab_key(tab), |ui| {
                                     let title = tab.display_title(self.snapshot.as_deref());
                                     let (response, closed) = design::session_tab(
                                           ui, status, &title, self.active_tab == index + 1, TAB_WIDTH,
                                            design::offline(self.online), self.factory_flow.animations_enabled(),
                                    );
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d| d.insert_temp(
                                        egui::Id::new(("test-header-tab", index + 1)), (response.rect, self.active_tab == index + 1),
                                    ));
                                    if reveal_active && Some(index) == active_index {
                                        response.scroll_to_me(None);
                                    }
                                    if response.clicked() { self.active_tab = index + 1; }
                                    if closed { close = Some(index); }
                                });
                            }
                        });
                    })
                },
            ).inner;
            let max_offset = (scroll.content_size.x - scroll.inner_rect.width()).max(0.0);
            if overflow && design::icon_button(ui, CARET_RIGHT, crate::tr!("Tabs nach rechts"), design::offline(self.online)
                .or((scroll.state.offset.x >= max_offset - 0.5).then_some(crate::tr!("Keine weiteren Tabs rechts.")))).clicked() {
                // The right control is painted after the strip; apply its request
                // inside the scroll area on the next frame.
                ui.ctx().data_mut(|d| d.insert_temp(delta_id, -step));
                ui.ctx().request_repaint();
            }
            if let Some(index) = close {
                self.tabs.remove(index);
                if self.active_tab == index + 1 {
                    self.active_tab = 0;
                } else if self.active_tab > index + 1 {
                    self.active_tab -= 1;
                }
            }
            ui.ctx().data_mut(|d| d.insert_temp(state_id, (scroll.state.offset.x, active_key, viewport_width)));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(
                egui::Id::new("test-header-tab-scroll"),
                (scroll.inner_rect, scroll.content_size.x, scroll.state.offset.x),
            ));
        }));
    }

    pub(crate) fn top_tab_status(&self, index: usize) -> design::SessionTabStatus {
        if self.tabs[index].direct_id.is_some() {
            return self.direct_tab_status(index);
        }
        crate::tab_activity::status(self, index).unwrap_or_else(|| self.header_tab_status(index))
    }

    fn intent_header_status(&self, snapshot: &Snapshot, ticket: &Ticket, run: Option<&RunnerCommand>) -> design::SessionTabStatus {
        use design::RunTabStatus::*;
        let label = task_display_status(snapshot, ticket);
        let color = intent_wait_color(ticket.status, ticket.state_changed_unix_ms);
        if ticket.status.pill_status() != "working" {
            return design::SessionTabStatus { label: Some(label.into()), glyph: design::labeled_status_icon(label, color), color, working: false };
        }
        use factory_protocol::desktop_reads::TabSessionStatus;
        if !self.online { return crate::tab_activity::session_status(TabSessionStatus::Working, false); }
        if let Some(step) = implementation_startup_label(snapshot, ticket) {
            return crate::directs::activity(step, BLUE, true);
        }
        let phase = run.map_or(Idle, |run| self.run_tab_status(snapshot, ticket, run, &[run]));
        match phase {
            Working(color) => design::SessionTabStatus { label: Some(label.into()), glyph: design::status_icon(color), color, working: true },
            Glyph(glyph, color, label) => design::SessionTabStatus { label: Some(label.into()), glyph, color, working: false },
            Promptable | Idle => design::SessionTabStatus { label: Some(phase.label().into()),
                glyph: egui_phosphor::regular::MOON_STARS, color: MUTED, working: false },
        }
    }

    /// Directs (including the Project Engineer) show the same current-turn
    /// status in the tab and at the composer. The archive marker tracks prompt
    /// delivery, not whether the session is executing a turn.
    fn direct_tab_status(&self, index: usize) -> design::SessionTabStatus {
        use factory_protocol::desktop_reads::TabSessionStatus::*;
        use crate::directs::activity;
        let tab = &self.tabs[index];
        if !self.online { return activity(crate::tr!("Keine Verbindung zur Factory."), AMBER, false); }
        if self.tab_prompt_pending(index) { return activity(crate::tr!("Wird gesendet …"), BLUE, true); }
        if let Some(status)=crate::tab_activity::direct_status(self,index) {return status;}
        let Some((s, direct)) = self.snapshot.as_deref().and_then(|s|
            Some((s, s.directs.iter().find(|d| Some(d.id) == tab.direct_id)?))) else {
            return match crate::tab_activity::session(self, index) {
                Some(Queued) => activity(crate::tr!("Antwort wird vorbereitet …"), BLUE, true),
                Some(Working) => activity(crate::tr!("Antwort entsteht …"), BLUE, true),
                Some(Idle | Done) => activity(crate::tr!("Bereit"), GREEN, false),
                Some(NeedsAnswer) => activity(crate::tr!("Deine Antwort erforderlich"), crate::app::PURPLE, false),
                Some(other) => crate::tab_activity::session_status(other, self.online),
                None => activity(crate::tr!("Session wird geladen …"), MUTED, false),
            };
        };
        self.direct_current_activity(s, direct, Some(index))
    }

    pub(crate) fn direct_current_activity(&self, s: &Snapshot, direct: &factory_protocol::directs::Direct, index: Option<usize>) -> design::SessionTabStatus {
        self.direct_current_activity_status(s, direct, index)
    }

    fn direct_current_activity_status(&self, s: &Snapshot, direct: &factory_protocol::directs::Direct, index: Option<usize>) -> design::SessionTabStatus {
        let sending = index.is_some_and(|index| self.tab_prompt_pending(index));
        if self.online && !sending {
            if let Some(status)=index.and_then(|index|crate::tab_activity::direct_status(self,index)) {
                return status;
            }
        }
        // Legacy server fallback uses command/queue facts, never whichever
        // transcript happens to be loaded in the active view.
        let current=crate::directs::status(s,direct,self.online,sending,false);
        if self.online && !sending && current.color==GREEN
            && self.queued_session_prompts.iter().any(|((root,_),(_,execution,_))|
                (*root==direct.id || Some(*root)==direct.root_command_id)
                    && (execution.is_none() || *execution!=direct.current_command_id)) {
            return crate::directs::activity(crate::tr!("Antwort wird vorbereitet …"),BLUE,true);
        }
        current
    }

    fn header_tab_status(&self, index: usize) -> design::SessionTabStatus {
        use egui_phosphor::regular::{ARROW_RIGHT, CHECK, CLOCK, QUESTION, TERMINAL_WINDOW, WARNING};

        let tab = &self.tabs[index];
        let mut status = design::SessionTabStatus {
            label: None, glyph: TERMINAL_WINDOW, color: MUTED, working: false,
        };
        let Some(s) = self.snapshot.as_deref() else { return status; };
        if let Some(ticket) = tab.title_intent(s).filter(|_| tab.intent.is_some()) {
            return self.intent_header_status(s, ticket, crate::tab_activity::current_run(s, ticket));
        }
        let execution = viewed_execution(s, tab.root, tab.selected_execution);
        let execution_status = execution.map(|command| session_status(s, command));
        let label = tab.title_intent(s).map(|ticket| task_display_status(s, ticket)).or(execution_status);
        status.label = label.map(Into::into);
        status.color = tab.title_intent(s).map_or_else(
            || label.map_or(MUTED, pill_status_color), |ticket| intent_wait_color(ticket.status, ticket.state_changed_unix_ms));
        status.working = self.online && execution.is_some_and(|command| crate::overview::agent_running(s, command))
            && self.session_working(index, s.questions.iter().filter(|q| question_blocks_prompt(q) && tab.has_question(s, q)));
        if let Some(ticket) = tab.title_intent(s) {
            status.working &= ticket.status.pill_status() == "working";
            status.glyph = design::labeled_status_icon(label.unwrap_or_default(), status.color);
            return status;
        }
        let question = [crate::tr!("Braucht Antwort"), crate::tr!("Diskussion: Antwort benötigt")];
        status.glyph = if !status.working && (label.is_some_and(|s| question.contains(&s))
            || execution_status.is_some_and(|s| question.contains(&s))) {
            if !label.is_some_and(|s| question.contains(&s)) {
                status.label = execution_status.map(Into::into);
            }
            status.color = crate::app::PURPLE;
            QUESTION
        } else if label == Some(crate::tr!("Diskussion: Entscheidung benötigt")) {
            ARROW_RIGHT
        } else if status.color == RED || status.color == AMBER {
            WARNING
        } else if label.is_some_and(|s| [crate::tr!("Abgeschlossen"), crate::tr!("Fertig")].contains(&s)) {
            CHECK
        } else if execution.is_some_and(|c| c.state == CommandState::Pending) {
            CLOCK
        } else {
            TERMINAL_WINDOW
        };
        status
    }

    pub fn new_task(&mut self) {
        if let Some(project) = self.settings.project {
            self.new_task_in(project);
        }
    }

    fn new_task_in(&mut self, p: ProjectId) {
        if self.online && self.models.needs_setup() {
            self.dialog = Some(Dialog::ModelSetupRequired);
            return;
        }
        let mut dialog = Dialog::task(self.server.clone(), p, None);
        if let Some(draft) = self
            .settings
            .task_drafts
            .iter()
            .find(|d| d.server == self.server && d.project == p && d.ticket.is_none())
        {
            if let Dialog::Task(task) = &mut dialog {
                task.draft = draft.clone();
                task.draft.requested_session = None;
            }
        }
        self.dialog = Some(dialog);
    }
    fn project_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_width(ui.available_width().min(310.0));
        let create = design::navigation_row(ui, crate::tr!("Neues Projekt …"), false, None);
        if create.clicked() {
            self.begin_project_creation();
            ui.close();
        }
        let project = self.project().cloned();
        ui.add_enabled_ui(project.is_some(),|ui| {
        let blocked = design::no_project(project.is_none());
        let settings=design::disabled_tooltip(design::navigation_row(ui,crate::tr!("Projekteinstellungen …"),false,None), blocked);
        let local_copy = design::disabled_tooltip(
            design::navigation_row(ui, crate::tr!("Lokale Kopie"), false, None), blocked,
        );
        let pause_blocked = blocked.or(design::offline(self.online))
            .or(design::pending(project.as_ref().is_some_and(|p| self.project_pause_pending(p.id))));
        let pause=ui.add_enabled_ui(pause_blocked.is_none(), |ui|
            design::navigation_row(ui,if project.as_ref().is_some_and(|p|p.paused) {crate::tr!("Intent-Verarbeitung fortsetzen")} else {crate::tr!("Intent-Verarbeitung pausieren")},false,None)
        ).inner.on_hover_text(crate::tr!("Pausiert die Intent-Verarbeitung und blockiert neue Releases. Laufende Prozesse werden nicht gestoppt."));
        let pause = design::disabled_tooltip(pause, pause_blocked);
        let usage=design::disabled_tooltip(design::navigation_row(ui,crate::tr!("Verbrauch …"),false,None), blocked);
        let delete=design::disabled_tooltip(design::navigation_row(ui,crate::tr!("Projekt löschen …"),false,None), blocked);
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(egui::Id::new("test-project-menu-rows"), [create.rect, settings.rect, pause.rect, usage.rect, delete.rect]);
            data.insert_temp(egui::Id::new("test-project-menu-local-copy"), local_copy.rect);
        });
        let Some(p)=project else {return;};
        if settings.clicked() {
            self.dialog=Some(Dialog::project_settings(p.id));
            ui.close();
        }
        if local_copy.clicked() {
            self.dialog = Some(Dialog::local_copy(p.id));
            ui.close();
        }
        if pause.clicked() {
            self.toggle_project_pause(&p);
            ui.close();
        }
        if usage.clicked() {
            self.read(&crate::tr!("Verbrauch - {}", p.name), format!("/v1/projects/{}/usage", p.id));
            ui.close();
        }
        if delete.clicked() {
            self.dialog=Some(Dialog::form(crate::tr!("Projekt löschen"),&crate::tr!("Projekt „{}“ aus der Factory-Auswahl entfernen. Repository-Dateien und Historie bleiben erhalten. Laufende oder eingereihte Aufträge verhindern das Löschen. Zum Bestätigen den vollständigen Projektnamen eingeben.", p.name),"DELETE",format!("/v1/projects/{}",p.id),json!(DeleteProject {request_id:RequestId::new(),expected_revision:p.revision,confirm_name:String::new()})));
            ui.close();
        }
        });
    }
    pub(crate) fn begin_project_creation(&mut self) {
        if self.models.needs_setup() || (self.models.managed() && self.models.factory.value.is_none()) {
            crate::model_settings::open_setup(self);
        } else {
            self.project_editor(None);
        }
    }

    pub(crate) fn project_editor(&mut self, project: Option<&Project>) {
        let dialog = if let Some(p) = project {
            Dialog::form(
                crate::tr!("Allgemein"), "", "PATCH", format!("/v1/projects/{}", p.id),
                json!(UpdateProject {
                    logo: Some(ProjectLogoUpdate { image: p.logo.clone() }),
                    runner_mapping: None,
                    request_id: RequestId::new(),
                    expected_revision: p.revision,
                    name: Some(p.name.clone()),
                    key: (!p.key.is_empty()).then(|| p.key.clone()),
                    repository: Some(p.repository.clone()),
                    base_branch: Some(p.base_branch.clone()),
                }),
            )
        } else {
            Dialog::form(
                crate::tr!("Neues Projekt"), "", "POST", "/v1/projects".into(),
                json!(CreateProject {
                    logo: None,
                    runner_mapping: None,
                    request_id: RequestId::new(),
                    name: String::new(),
                    key: None,
                    repository: "factory:managed".into(),
                    base_branch: "main".into(),
                }),
            )
        };
        let mut dialog = Some(dialog);
        crate::project_settings::restore_form(self, &mut dialog);
        self.dialog = dialog;
    }

    fn tasks(&mut self, ui: &mut egui::Ui) {
        if self.settings.offline_tasks.iter().any(|t| t.draft.server == self.server) {
            egui::ScrollArea::vertical().id_salt("offline-sync-tasks").max_height(220.0)
                .show(ui, |ui| { crate::offline::local_tasks(ui, self); });
        }
        let Some(s) = self.snapshot.clone() else {
            return;
        };
        let Some(project) = self.settings.project else {
            return;
        };
        if let Some(id) = self.detail {
            self.task_details(ui, id);
            return;
        }
        // Hide only the row, not the stored draft, while it is being queued.
        let queuing = match &self.dialog {
            Some(Dialog::TaskEditing { id, request, enqueue: true })
                if self.in_flight.contains(request) => Some(*id),
            Some(Dialog::TaskQueue(task)) if task.draft.server == self.server =>
                task.draft.ticket.filter(|_| task.request.is_none_or(|id| self.in_flight.contains(&id))),
            Some(Dialog::Task(task)) if task.draft.server == self.server => {
                let submitting = task.request.is_some_and(|id| self.in_flight.contains(&id)
                    && self.settings.pending.iter().any(|r| r.id == id
                        && crate::model_settings::pending_task(&r.path, &r.body).is_some()
                        && r.body.get("submission").unwrap_or(&r.body)["draft"].as_bool() == Some(false)));
                task.draft.ticket.filter(|_| submitting)
            }
            _ => None,
        };
        let all = s
            .tickets
            .iter()
            .filter(|t| t.project_id == project && !(t.status == TicketState::Draft && queuing == Some(t.id))
                && !self.intent_archive_refs.contains(&t.id))
            .collect::<Vec<_>>();
        if self.task_filter > 2 {
            self.task_filter = 0;
        }
        let mut counts = [0; 3];
        let indexed=s.server_capabilities.iter().any(|c|c==factory_protocol::desktop_reads::CAPABILITY);
        let buckets = all
            .iter()
            .map(|ticket| {
                let bucket = if indexed { TaskBucket::ALL[self.task_filter] } else { task_bucket(&s,ticket) };
                counts[bucket.index()] += 1;
                (ticket.id, bucket)
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        let archive = s.intent_archive.as_ref().map(|projects| projects.get(&project).copied().unwrap_or_default());
        if let Some(summary) = archive { counts[TaskBucket::Archive.index()] = summary.count; }
        if indexed {
            if let Some(count)=self.desktop_window.as_ref().and_then(|(_,_,_,counts,_)|counts.iter().find(|c|c.project_id==project)) {
                counts=[count.active,count.draft,count.archive];
            }
        }
        let tabs = TaskBucket::ALL.map(|bucket| (bucket.title(), counts[bucket.index()]));
        design::section_toolbar(
            ui,
            "task",
            &mut self.query,
            crate::tr!("Aufgaben durchsuchen …"),
            &tabs,
            &mut self.task_filter,
        );
        if indexed && self.desktop_window.as_ref().is_none_or(|(query,_,_,_,_)|
            query.view!="tasks" || query.project!=Some(project) || query.bucket.as_str()!=match self.task_filter {
                1=>"draft",2=>"archive",_=>"active"
            } || query.q!=self.query) {
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-view-loading"), true));
            crate::skeleton::show(ui, crate::skeleton::Kind::Intents);
            return;
        }
        if indexed && self.task_filter==TaskBucket::Archive.index() {
            self.scrolling_indexed_archive(ui,&s,project);
            return;
        }
        if let Some(summary) = archive.filter(|_| self.task_filter == TaskBucket::Archive.index()) {
            self.paged_intent_archive(ui, &s, project, summary);
            return;
        }
        let needle = if indexed { String::new() } else { self.query.to_lowercase() };
        let mut tasks = all
            .into_iter()
            .filter(|t| {
                buckets[&t.id].index() == self.task_filter
                    && (needle.is_empty()
                        || t.title.to_lowercase().contains(&needle)
                        || t.intent_title.as_deref().is_some_and(|title| title.to_lowercase().contains(&needle))
                        || t.key.to_lowercase().contains(&needle)
                        || t.description.to_lowercase().contains(&needle)
                        || t.prompt.as_deref().is_some_and(|prompt| prompt.to_lowercase().contains(&needle)))
            })
            .collect::<Vec<_>>();
        if indexed {
            // Keep the SQL keyset order across page boundaries.
            tasks.sort_by_key(|t|std::cmp::Reverse((t.created_unix_ms,t.id)));
        } else {
            tasks.sort_by_key(|t| (t.status != TicketState::ReworkQueued, std::cmp::Reverse(t.created_unix_ms)));
        }
        if tasks.is_empty() {
            let message = if !needle.is_empty() {
                crate::tr!("Keine passenden Aufgaben")
            } else {
                match self.task_filter {
                    1 => crate::tr!("Keine Entwürfe"),
                    2 => crate::tr!("Keine archivierten Aufgaben"),
                    _ => crate::tr!("Keine Aufgaben"),
                }
            };
            design::list_empty_state(ui, Page::Tasks.icon(), message);
            return;
        }
        let list_key = format!("tasks/{project}/{}", self.task_filter);
        let mut list = self.take_list(
            &list_key,
            hash_of(
                tasks
                    .iter()
                    .map(|t| (t.id, &t.key, t.revision.0, task_display_status(&s, t), task_tokens(&s, t)))
                    .collect::<Vec<_>>(),
            ),
        );
        let mut scroll=crate::list_scroll::Scroll::prepare(ui,self.desktop_scroll_scope(),
            tasks.iter().map(|t|t.id.to_string()).collect());
        if scroll.inserted>0 {list.list.items_inserted_at_start(scroll.inserted);}
        let mut area=egui::ScrollArea::vertical()
            .id_salt(("tasks", project, self.task_filter)).auto_shrink([false, false]).animated(false);
        if let Some(offset)=scroll.offset {area=area.vertical_scroll_offset(offset);}
        let output=area.show(ui, |ui| {
                let visible=list.list.ui_custom_layout(ui, tasks.len(), |ui, index| {
                    let t = tasks[index];
                    let start=ui.next_widget_position().y;
                    ui.push_id(t.id, |ui| {
                        let (color, border, working) = crate::overview::intent_card_appearance(&s, t);
                        let gear_angle = working.then(|| if intent_analyzing(t) {
                             analysis_gear_angle(ui, self.online && self.factory_flow.animations_enabled())
                        } else { 0.0 });
                        let draft = t.status == TicketState::Draft;
                        let has_accept = t.status.permits("accept");
                        let width = ui.available_width() - if has_accept {
                            design::INTENT_ACCEPT_WIDTH + design::INTENT_ACCEPT_GAP
                        } else { 0.0 };
                        let card = ui.scope(|ui| {
                            ui.set_width(width);
                            design::intent_list_card(ui, border, true, |ui| {
                                let status = task_display_status(&s, t);
                                let tokens = task_tokens(&s, t);
                                let (_title, _pills) = design::intent_list_header(ui, &task_intent_text(t), tokens, false,
                                    |ui, width| design::IntentCardPill::status(ui, &t.key, status, color, gear_angle, width),
                                    |_| {});
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(egui::Id::new(("test-task-row-title", t.id)), _title.rect);
                                    if let Some(pills) = _pills {
                                        d.insert_temp(egui::Id::new(("test-task-row-pills", t.id)), pills.rect);
                                    }
                                });
                                let _preview = design::intent_list_preview(ui, task_intent_source(t), 3);
                                #[cfg(test)]
                                if let Some(preview) = _preview {
                                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-row-prompt", t.id)), preview.rect));
                                }
                                let attachments = self.desktop_attachments.get(&t.id).copied()
                                    .unwrap_or(t.images.len() + t.files.len());
                                intent_list_metadata(ui, attachments, t.created_unix_ms,
                                    crate::overview::intent_milestones(&s, t), self.online && self.factory_flow.animations_enabled());
                            })
                        }).inner;
                        if has_accept {
                            let rect = egui::Rect::from_min_size(
                                card.rect.right_top() + egui::vec2(design::INTENT_ACCEPT_GAP, 0.0),
                                egui::vec2(design::INTENT_ACCEPT_WIDTH, card.rect.height()));
                            let mut action_ui = ui.new_child(egui::UiBuilder::new()
                                .id_salt(("list-accept", t.id)).max_rect(rect));
                            self.intent_accept_button(&mut action_ui, &s, t);
                            ui.expand_to_include_rect(rect);
                        }
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-card", t.id)), card.rect));
                        if card.clicked() {
                            if !draft {
                                self.view_intent(t.id);
                            } else if !self.online || self.settings.task_drafts.iter().any(|d|
                                d.server == self.server && d.ticket == Some(t.id) && d.queue_resolution.is_some())
                            {
                                // Keep the conflict recovery actions reachable even without a card menu.
                                self.detail = Some(t.id);
                            } else {
                                self.edit_task(t.id);
                            }
                        }
                    });
                    scroll.record(&t.id.to_string(),start,ui.next_widget_position().y-start);
                    1
                });
                if visible.item_range.end==tasks.len() && self.backend.loading_more_desktop_rows() {
                    crate::skeleton::tail(ui, crate::skeleton::Kind::Intents);
                }
            });
        let edge=scroll.finish(ui,&output);
        self.load_scroll_edge(edge);
        self.put_list(list_key, list);
    }

    pub(crate) fn desktop_scroll_scope(&self) -> u64 {
        // The current view owns the anchor even before its network page arrives.
        // Reusing the previous view's anchor can clip the first rows after a
        // view/filter switch (and legacy snapshots have no desktop_window).
        hash_of((self.server.clone(),self.page(),self.settings.project,self.query.clone(),
            self.task_filter,self.sessions_closed,
            self.desktop_window.as_ref()
            .map(|(query,_,_,_,_)|format!("{:?}",crate::scroll_window::scope(query.clone())))))
    }

    pub(crate) fn load_scroll_edge(&mut self, edge: Option<crate::list_scroll::Edge>) {
        if !self.online {return;}
        let Some((_,next,sequence,_,previous))=self.desktop_window.clone() else {return;};
        match edge {
            Some(crate::list_scroll::Edge::Older)=>{
                if next.is_some() || sequence.is_some() {self.backend.next_desktop_page(next,sequence);}
                else if let Some(page)=self.desktop_pages.last() {self.backend.revisit_desktop_page(page.query.clone());}
            }
            Some(crate::list_scroll::Edge::FillOlder)=>{
                if self.desktop_cached_pages<crate::scroll_window::MAX_PAGES {
                    self.backend.next_desktop_page(next,sequence);
                }
            }
            Some(crate::list_scroll::Edge::Newer)=>{
                if let Some(previous)=previous {self.backend.previous_desktop_page(previous);}
                else if let Some(page)=self.desktop_pages.first() {self.backend.revisit_desktop_page(page.query.clone());}
            }
            Some(crate::list_scroll::Edge::Visible(key))=>{
                if let Some(page)=self.desktop_pages.iter().find(|page|page.keys.contains(&key)) {
                    self.backend.revisit_desktop_page(page.query.clone());
                }
            }
            None=>{},
        }
    }

    fn scrolling_indexed_archive(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, project: ProjectId) {
        let mut rows: Vec<_>=snapshot.tickets.iter()
            .filter(|t|t.project_id==project && self.desktop_attachments.contains_key(&t.id))
            .map(|t|IntentArchiveRow {
                id:t.id,key:t.key.clone(),title:t.title.clone(),intent_title:t.intent_title.clone(),
                has_prompt:t.prompt.is_some(),preview:t.description.clone(),status:t.status,
                state_changed_unix_ms:t.state_changed_unix_ms,
                execution_command:t.execution_command,created_unix_ms:t.created_unix_ms,
                attachment_count:self.desktop_attachments[&t.id],
            }).collect();
        rows.sort_by_key(|r|std::cmp::Reverse((r.created_unix_ms,r.id)));
        if rows.is_empty() {
            design::list_empty_state(ui,Page::Tasks.icon(),if self.query.is_empty() {
                crate::tr!("Keine archivierten Aufgaben")
            } else {crate::tr!("Keine passenden Aufgaben")});
            return;
        }
        let mut scroll=crate::list_scroll::Scroll::prepare(ui,self.desktop_scroll_scope(),
            rows.iter().map(|r|r.id.to_string()).collect());
        scroll.uniform_rows(112.0+ui.spacing().item_spacing.y);
        let mut area=egui::ScrollArea::vertical().id_salt(("indexed-intent-archive",project))
            .auto_shrink([false,false]).animated(false);
        if let Some(offset)=scroll.offset {area=area.vertical_scroll_offset(offset);}
        let more=self.backend.loading_more_desktop_rows();
        // Reserve the tail while another page exists, so starting a read does
        // not change scroll geometry or move the last real row.
        let tail=self.desktop_window.as_ref().is_some_and(|(_,next,sequence,_,_)|
            next.is_some() || sequence.is_some());
        let output=area.show_rows(ui,112.0,rows.len()+usize::from(tail),|ui,range| {
            for index in range {
                if index==rows.len() {
                    let (_,rect)=ui.allocate_space(egui::vec2(ui.available_width(),112.0));
                    if more {crate::skeleton::paint(ui,rect,crate::skeleton::Kind::Intents);}
                    continue;
                }
                let start=ui.next_widget_position().y;
                self.intent_archive_row(ui,snapshot,project,&rows[index]);
                scroll.record(&rows[index].id.to_string(),start,ui.next_widget_position().y-start);
            }
        });
        #[cfg(test)]
        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("test-indexed-archive-scroll"),(output.id,output.state,output.content_size,output.inner_rect)));
        let edge=scroll.finish(ui,&output);
        self.load_scroll_edge(edge);
    }

    fn paged_intent_archive(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, project: ProjectId, summary: IntentArchiveSummary) {
        let now = std::time::Instant::now();
        if self.intent_archive.select(project, &self.query, self.online, summary, now) {
            self.backend.cancel_intent_archive_read();
            self.opening_archived_intent = None;
        }
        if let Some(delay) = self.intent_archive.debounce_remaining(now) {
            ui.ctx().request_repaint_after(delay);
        }
        let mut visible_end = 0;
        if self.intent_archive.failed && ui.button(crate::tr!("Erneut versuchen")).clicked() {
            self.intent_archive.failed = false;
        }
        if !self.intent_archive.rows.is_empty() {
            let len = self.intent_archive.rows.len();
            egui::ScrollArea::vertical()
                .id_salt(("intent-archive", self.intent_archive.generation))
                .auto_shrink([false, false])
                .show_rows(ui, 112.0, len, |ui, range| {
                    visible_end = range.end;
                    for index in range {
                        let row = self.intent_archive.rows[index].clone();
                        self.intent_archive_row(ui, snapshot, project, &row);
                    }
                });
        }
        if let Some((project, query)) = self.intent_archive.request(visible_end, now) {
            let request = self.next_request;
            self.next_request += 1;
            if self.backend.intent_archive_page(project, query, request) {
                self.intent_archive.pending = Some(request);
            }
        }
        if !self.intent_archive.rows.is_empty() && self.intent_archive.pending.is_some() {
            crate::skeleton::tail(ui, crate::skeleton::Kind::Intents);
        }
        if self.intent_archive.rows.is_empty() {
            if self.intent_archive.pending.is_some() || self.intent_archive.debounce_remaining(now).is_some() {
                crate::skeleton::show(ui, crate::skeleton::Kind::Intents);
            } else if !self.intent_archive.failed {
                let message = if !self.online {
                    crate::tr!("Keine Treffer im lokalen Archiv-Cache")
                } else if self.query.is_empty() {
                    crate::tr!("Keine archivierten Aufgaben")
                } else {
                    crate::tr!("Keine passenden Aufgaben")
                };
                design::list_empty_state(ui, Page::Tasks.icon(), message);
            }
        }
    }

    fn intent_archive_row(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, project: ProjectId, row: &IntentArchiveRow) {
        let (_, bounds) = ui.allocate_space(egui::vec2(ui.available_width(), 112.0));
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-archive-row", row.id)), bounds));
        let mut inner = ui.new_child(egui::UiBuilder::new().id_salt(row.id).max_rect(bounds));
        inner.shrink_clip_rect(bounds);
        let title = row.intent_title.clone().unwrap_or_else(|| {
            if row.has_prompt { crate::tr!("Intent wird bearbeitet...").into() }
            else if row.title.trim().is_empty() { design::elide_first_line(&row.preview, 80) }
            else { row.title.clone() }
        });
        let status = if crate::i18n::is_german() { row.status.label_de() } else { row.status.label_en() };
        let tokens = snapshot.token_totals.by_intent.get(&row.id).copied();
        let clickable = self.online && self.opening_archived_intent.is_none();
        let color = intent_wait_color(row.status, row.state_changed_unix_ms);
        let card = design::intent_list_card(&mut inner, color.gamma_multiply(0.8), clickable, |ui| {
            ui.set_min_height(84.0);
            ui.horizontal_top(|ui| {
                let tokens = design::IntentCardPill::tokens(ui, tokens);
                let reserved = tokens.as_ref().map_or(0.0, |pill| pill.width() + ui.spacing().item_spacing.x);
                let max_width = ((ui.available_width() - reserved) * 0.5).max(0.0);
                design::IntentCardPill::status(ui, &row.key, status, color, None, max_width).show(ui);
                design::intent_list_title(ui, &title, ui.available_width() - reserved);
                if let Some(tokens) = tokens {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| tokens.show(ui));
                }
            });
            let _ = design::intent_list_preview(ui, &row.preview, 1);
            let footer_gap = ui.min_rect().bottom() - ui.next_widget_position().y - design::intent_footer_height(ui);
            if footer_gap > 0.0 { ui.add_space(footer_gap); }
            intent_list_metadata(ui, row.attachment_count, row.created_unix_ms,
                design::IntentMilestones::new(row.status, false), false);
        });
        if clickable && card.clicked() {
            if snapshot.server_capabilities.iter().any(|c|c==factory_protocol::desktop_reads::CAPABILITY) {
                self.view_intent(row.id);
            } else { self.open_intent_archive_row(project, row.id); }
        }
    }

    fn task_details(&mut self, ui: &mut egui::Ui, id: TicketId) {
        if ui.button(crate::tr!("‹ Zur Aufgabenliste")).clicked() {
            self.detail = None;
            return;
        }
        let Some(s) = self.snapshot.clone() else {
            return;
        };
        let Some(t) = s.tickets.iter().find(|t| t.id == id) else {
            ui.colored_label(AMBER, crate::tr!("Aufgabe nicht mehr verfügbar."));
            return;
        };
        let payload = self.task_data(t);
        let complete = payload.is_some();
        let t = payload.as_deref().unwrap_or(t);
        ui.horizontal(|ui| {
            if !t.key.is_empty() {design::ticket_pill(ui,&t.key);}
            ui.heading(task_text(&s, t)).on_hover_text(task_preview_source(&s, t));
        });
        if !complete && self.online {
            if design::button(
                    ui,
                    egui::Button::new(crate::tr!("Anhänge erneut laden")),
                    self.task_loading.contains_key(&t.id).then_some(crate::tr!("Anhänge werden bereits geladen.")),
                )
                .clicked()
            {
                self.task_errors.remove(&t.id);
            }
        }
        ui.horizontal_wrapped(|ui| {
             intent_status_badge(ui, &s, t, self.online && self.factory_flow.animations_enabled());
            design::token_pill(ui, design::token_label(task_tokens(&s, t)).as_deref());
            if t.status.permits("accept") {
                ui.menu_button(crate::tr!("Weitere Intent-Aktionen"), |ui| self.intent_accept_menu(ui, &s, t));
            }
            self.intent_management_actions(ui, &s, t, false);
            if ui.button(crate::tr!("Technisches Ticket bearbeiten …")).clicked() { self.dialog = Some(Dialog::form(crate::tr!("Ticket bearbeiten"), crate::tr!("Status und Metadaten des Tickets ändern. Eine Änderung beendet keine laufenden Prozesse."), "PATCH", format!("/v1/tickets/{}", t.id), json!(UpdateTicket { request_id: RequestId::new(), expected_revision: t.revision, title: Some(t.title.clone()), description: Some(t.description.clone()), acceptance_criteria: Some(t.acceptance_criteria.clone()), priority: Some(t.priority), status: Some(t.status) }))); }
            if ui.button(crate::tr!("Abhängigkeiten …")).clicked() { self.dialog = Some(Dialog::form(crate::tr!("Abhängigkeiten"), crate::tr!("Alle vorausgesetzten Aufgaben müssen abgeschlossen sein. IDs gelten innerhalb desselben Projekts."), "POST", format!("/v1/tickets/{}/dependencies", t.id), json!(SetDependencies { request_id: RequestId::new(), expected_revision: t.revision, depends_on: t.depends_on.clone() }))); }
            if design::button(ui, egui::Button::new(crate::tr!("Exportieren …")),
                (!complete).then_some(crate::tr!("Die vollständigen Intent-Daten müssen zuerst geladen werden."))).clicked() { self.backend.save_json("aufgabe.json", json!(t)); }
        });
        egui::ScrollArea::vertical()
            .id_salt(("task-detail", id))
            .show(ui, |ui| {
                ui.label(RichText::new(crate::tr!("Vollständiger Arbeitsauftrag")).strong());
                ui.add(
                    egui::Label::new(t.prompt.as_deref().unwrap_or(&t.description))
                        .wrap()
                        .selectable(true),
                );
                for (i, image) in t.images.iter().enumerate() {
                    ui.label(&image.name);
                    if !complete {
                        continue;
                    }
                    if ui.button(crate::tr!("Originalbild speichern …")).clicked() {
                        self.backend
                            .save_input_file(image.name.clone(), image.data.clone());
                    }
                    self.image_thumbnail(
                        ui,
                        format!("task/{}/{}/{i}", t.id, t.revision.0),
                        image,
                        egui::vec2(360.0, 220.0),
                    ).on_hover_text(&image.name);
                }
                for file in &t.files {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("{} · {}", file.name, file.mime));
                        if design::button(ui, egui::Button::new(crate::tr!("Datei speichern …")),
                            (!complete).then_some(crate::tr!("Die vollständigen Intent-Daten müssen zuerst geladen werden.")))
                            .clicked()
                        {
                            self.backend
                                .save_input_file(file.name.clone(), file.data.clone());
                        }
                    });
                }
                ui.separator();
                if let Some(note) = visible_routing_note(t) {
                    design::routing_note_spacing(ui);
                    ui.colored_label(intent_wait_color(t.status, t.state_changed_unix_ms), note);
                }
                if t.status == TicketState::IntegrationQueued && ui.link(crate::tr!("Zu Sync")).clicked() {
                    self.set_project(Some(t.project_id));
                    self.set_page(Page::Synchronization);
                }
                if let Some(c) = task_command(&s, t) {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Log").clicked() {
                            self.navigate(Target::Diagnose(Some(t.project_id)));
                        }
                        ui.menu_button(crate::tr!("Verwaltung …"), |ui| self.command_menu(ui, c));
                    });
                    ui.collapsing(
                        crate::tr!("Auftrag, Ausführungsprofil, Fortschritt und Ergebnis"),
                        |ui| json_read(ui, &json!(c)),
                    );
                    if s.payloads_deferred
                        && ui
                            .button(crate::tr!("Vollständigen Originalauftrag einschließlich Anhängen laden"))
                            .clicked()
                    {
                        self.read(crate::tr!("Originalauftrag"), format!("/v1/commands/{}", c.id));
                    }
                }
                ui.collapsing(crate::tr!("Alle Aufgaben-Metadaten"), |ui| json_read(ui, &json!(t)));
            });
    }
    pub(crate) fn intent_problems(&mut self, ui: &mut egui::Ui, s: &Snapshot,
        problems: Vec<(&IntentProblem, &Ticket)>,
    ) {
        let inactive_delete = s.server_capabilities.iter().any(|cap| cap == DELETE_INACTIVE_TASK_CAPABILITY);
            for (problem, ticket) in problems {
                ui.push_id((ticket.id, problem.command_id), |ui| {
                    ui.scope(|ui| {
                        ui.strong(crate::tr!("Problem"));
                        ui.add(egui::Label::new(RichText::new(&problem.reason).color(RED)).wrap().selectable(true));
                        let resetting = s.draft_resets.iter().any(|reset| reset.ticket_id == ticket.id);
                        if resetting {
                            ui.colored_label(AMBER, crate::tr!("Wartet auf das Verwerfen von Session und Worktree"));
                        }
                        let work = task_command(s, ticket);
                        let after_merger = work.is_some_and(|c| s.commands.iter().skip_while(|other| other.id != c.id)
                            .skip(1).any(|other| other.stream_id == c.stream_id && is_merger(other)));
                        let can_reset = server_supports(s, DRAFT_RESET_CAPABILITY)
                            && (!after_merger || server_supports(s, MERGER_DRAFT_RESET_CAPABILITY))
                            && task_command(s, ticket).is_some_and(|c|
                                c.id == problem.command_id && c.kind == CommandKind::RunAgent && !c.requires_target_git()
                                && c.agent_spec.as_ref().is_some_and(|spec| !spec.read_only && spec.role.is_empty())
                                && matches!(&c.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed
                                    || (agent.phase == AgentPhase::Succeeded && command_publication_blocked(c)))
                                && s.runners.iter().any(|r| r.id == c.runner_id
                                    && r.capabilities.iter().any(|cap| cap == DRAFT_RESET_CAPABILITY)
                                    && (!after_merger || r.capabilities.iter().any(|cap| cap == MERGER_DRAFT_RESET_CAPABILITY))));
                        let suggestion = problem.solution.map(|solution| match solution {
                            IntentSolution::ContinueSession => crate::tr!("Vorschlag: In derselben Session fortsetzen"),
                            IntentSolution::RetryWorkspace => crate::tr!("Vorschlag: Worktree erneut vorbereiten"),
                            IntentSolution::ReassignSession => crate::tr!("Vorschlag: Andere Session wählen lassen"),
                            IntentSolution::RetryIntegration => crate::tr!("Merge erneut starten"),
                        });
                        if let Some(suggestion) = suggestion { ui.label(suggestion); }
                        if let Some(mcp) = problem.mcp.as_ref() {
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(crate::tr!("MCP-Einstellungen öffnen")).clicked() {
                                    let mut settings = crate::project_settings::ProjectSettings::factory();
                                    settings.selected = crate::project_settings::ProjectSection::Mcps;
                                    self.factory_settings = Some(settings);
                                    self.dialog = Some(Dialog::FactorySettings);
                                }
                                let path = format!("/v1/tasks/{}/skip-blocked-mcp", ticket.id);
                                let pending = self.settings.pending.iter().any(|r| r.server == self.server && r.path == path);
                                if mcp.optional && design::button(ui, egui::Button::new(crate::tr!("Ohne dieses MCP starten")),
                                    design::offline(self.online).or(design::pending(pending))).clicked() {
                                    self.write(crate::tr!("Ohne dieses MCP starten"), "POST", path, json!(SkipBlockedMcp {
                                        request_id: RequestId::new(), expected_revision: ticket.revision,
                                        previous_command: problem.command_id, mcp_id: mcp.id.clone(),
                                    }));
                                }
                            });
                        }
                        ui.horizontal_wrapped(|ui| {
                            let path = format!("/v1/tasks/{}", ticket.id);
                            let delete_path = format!("{path}/inactive");
                            let retry_path = format!("{path}/retry");
                            let accept_path = format!("{path}/accept-solution");
                            let reset_path = format!("{path}/return-to-draft");
                            let state_path = format!("/v1/tickets/{}", ticket.id);
                            let busy = resetting || self.settings.pending.iter().any(|r| r.server == self.server
                                && (r.path == delete_path || r.path == retry_path || r.path == accept_path
                                    || r.path == reset_path || r.path == state_path));
                            if let Some(command) = task_command(s, ticket)
                                .filter(|c| is_merger(c) && c.state == CommandState::Failed)
                            {
                                let stream_busy = s.commands.iter().any(|c| c.stream_id == command.stream_id
                                    && matches!(c.state, CommandState::Pending | CommandState::Accepted));
                                 let confirm = design::button(ui, egui::Button::new(crate::tr!("Als umgesetzt bestätigen")),
                                     design::offline(self.online).or(design::pending(busy))
                                        .or((!ticket.status.permits("approve")).then_some(
                                            crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt.")))
                                         .or(stream_busy.then_some(crate::tr!("In dieser Session läuft noch ein Auftrag."))));
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-intent-recovery-complete", ticket.id)), confirm.rect));
                                if confirm.clicked() {
                                    self.confirm_intent_state(ticket, TicketState::Done);
                                }
                            }
                            if server_supports(s, CANCEL_INTENT_CAPABILITY) && ticket.status.permits("cancel")
                                && design::icon_button(ui, egui_phosphor::regular::X_CIRCLE,
                                    crate::tr!("Intent abbrechen"), design::offline(self.online).or(design::pending(busy))).clicked()
                            {
                                self.confirm_intent_state(ticket, TicketState::Cancelled);
                            }
                            if let Some(suggestion) = suggestion {
                                let permitted = ticket.status.permits("retry") || ticket.status.permits("reconcile")
                                    || ticket.status.permits("prompt");
                                let accept = design::button(ui, egui::Button::new(crate::tr!("Lösung annehmen")),
                                    design::offline(self.online).or(design::pending(busy)).or((!permitted).then_some(
                                        crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."))));
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-intent-recovery-accept", ticket.id)), accept.rect));
                                if accept.clicked() {
                                    self.dialog = Some(Dialog::form(crate::tr!("Lösung annehmen"), suggestion, "POST",
                                        accept_path, json!(AcceptIntentSolution { request_id: RequestId::new(),
                                            expected_revision: ticket.revision, previous_command: problem.command_id })));
                                }
                            } else if retryable_task(s, ticket) && design::button(ui,
                                egui::Button::new(crate::tr!("Erneut einreihen")), design::offline(self.online).or(design::pending(busy))).clicked()
                            {
                                self.requeue_task(ticket);
                            }
                            if can_reset && design::button(ui, egui::Button::new(crate::tr!("Zurück zum Entwurf")), design::offline(self.online).or(design::pending(busy))).clicked() {
                                self.dialog = Some(Dialog::form(crate::tr!("Zurück zum Entwurf"),
                                    if after_merger {
                                        crate::tr!("Der Runner sichert die Worktrees und verwirft die alten Sessions. Prompt, Anhänge und bereits integrierte Ergebnisse bleiben erhalten. Noch nicht gestartete Folge-Intents werden neu zugeordnet.")
                                    } else {
                                        crate::tr!("Session und Worktree werden endgültig verworfen. Prompt, Anhänge und bereits integrierte Ergebnisse bleiben erhalten. Noch nicht gestartete Folge-Intents werden neu zugeordnet.")
                                    },
                                    "POST", reset_path, json!(ReturnIntentToDraft { request_id: RequestId::new(),
                                        expected_revision: ticket.revision, previous_command: problem.command_id })));
                            }
                            if inactive_delete && design::icon_button(ui, egui_phosphor::regular::TRASH,
                                crate::tr!("Intent löschen"), design::offline(self.online).or(design::pending(busy))).clicked()
                            {
                                self.dialog = Some(Dialog::form(
                                    crate::tr!("Intent löschen"),
                                    &crate::tr!("Intent „{}“ löschen? Der OpenCode-Verlauf und Dateien bleiben erhalten.", task_text(s, ticket)),
                                    "DELETE", delete_path, json!(DeleteInactiveTask { request_id: RequestId::new(),
                                        expected_revision: ticket.revision, execution_command: ticket.execution_command }),
                                ));
                            }
                        });
                    });
                });
            }
    }

    fn confirm_intent_state(&mut self, ticket: &Ticket, status: TicketState) {
        let (title, help) = if status == TicketState::Cancelled {
            (crate::tr!("Intent abbrechen"), crate::tr!("Der Intent wird abgebrochen und bleibt im Archiv. Ein laufender Auftrag wird zum Stopp aufgefordert."))
        } else {
            (crate::tr!("Als umgesetzt bestätigen"), crate::tr!("Bestätige nur, wenn der Intent bereits umgesetzt ist. Der fehlgeschlagene Merger bleibt im Verlauf."))
        };
        self.dialog = Some(Dialog::form(title, help, "PATCH", format!("/v1/tickets/{}", ticket.id),
            json!(UpdateTicket { request_id: RequestId::new(), expected_revision: ticket.revision,
                title: None, description: None, acceptance_criteria: None, priority: None, status: Some(status) })));
    }
    pub(crate) fn session_list(&mut self, ui: &mut egui::Ui, page: Page) {
        let controllers = page != Page::Sessions;
        let Some(s) = self.snapshot.clone() else {
            return;
        };
        let Some(project) = self.settings.project else {
            return;
        };
        let filter_id = egui::Id::new(("project-activity-role", &self.server, Some(project)));
        let mut filter = if page == Page::ProjectActivity {
            ui.ctx().data(|data| data.get_temp::<Page>(filter_id)).unwrap_or(page)
        } else { page };
        let previous_filter = filter;
        let indexed = s.server_capabilities.iter().any(|c| c == factory_protocol::desktop_reads::CAPABILITY);
        let totals_scope = self.desktop_window.as_ref().map(|(query, ..)| query)
            .filter(|query| query.view == "sessions"
                && query.project == Some(project) && query.role == session_query_role(filter)
                && query.q == self.query);
        let totals = totals_scope.and(match page {
            Page::ProjectActivity => self.activity_counts,
            Page::Sessions => self.direct_counts,
            _ => None,
        });
        let loaded_bucket = totals_scope.filter(|_| page == Page::ProjectActivity && totals.is_some())
            .map(|query| query.closed);
        let mut sessions = sessions_for_page(&s, project, filter);
        let mut manual: Vec<_> = s.directs.iter()
             .filter(|d| page == Page::Sessions && d.project_id == project && !d.release_agent)
            .collect();
        let manual_archived = |d: &factory_protocol::directs::Direct| d.state == factory_protocol::directs::DirectState::Archived;
            let create_blocked = crate::directs::create_blocked(self, &s);
        let mut create = false;
        let mut awaiting_review = Vec::new();
        {
            let now = crate::overview::now_ms();
            let archived = |c: &RunnerCommand| session_archived_for_page(&s, c, page, now, &self.settings.archived_orchestrator_failures);
            if page == Page::Reviewer {
                awaiting_review.extend(s.tickets.iter().filter(|t| t.project_id == project
                    && t.status.lifecycle() == TicketState::Validating
                    && !sessions.iter().any(|c| !archived(c)
                        && c.agent_spec.as_ref().is_some_and(|a| a.review_of == Some(t.id)))));
                awaiting_review.sort_by_key(|t| (t.updated_unix_ms, t.id));
            }
            let mut failures = Vec::new();
            let mut next_archive = None;
            let mut closed = 0;
            for c in &sessions {
                if archived(c) {
                    closed += 1;
                 } else if c.state == CommandState::Failed
                     && (page == Page::Orchestrator
                         || page == Page::Sessions && session_role_page(c) == Page::Orchestrator)
                 {
                     if page == Page::Orchestrator {
                         failures.push(c.id);
                     }
                    let deadline = orchestrator_failure_archive_at(&s, c);
                    next_archive = Some(next_archive.map_or(deadline, |next: u64| next.min(deadline)));
                }
            }
            if let Some(deadline) = next_archive {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(deadline.saturating_sub(now)));
            }
            let mut selected = usize::from(self.sessions_closed);
            let (active_count, archive_count) = if page == Page::Sessions || indexed && page == Page::ProjectActivity {
                (totals.map(|counts| counts.active), totals.map(|counts| counts.archive))
            } else {
                (Some(sessions.len() - closed + awaiting_review.len()), Some(closed))
            };
            let archive_all = design::section_toolbar_action(
                ui,
                match page {
                    Page::Supervisor => "supervisor",
                    Page::Reviewer => "reviewer",
                    Page::Orchestrator => "controller",
                    Page::Memorizer => "memorizer",
                     Page::Merger => "merger",
                     Page::ProjectActivity => "project-activity",
                    _ => "session",
                },
                &mut self.query,
                if page == Page::Sessions {
                    crate::tr!("Chats durchsuchen...")
                } else {
                    crate::tr!("Sessions durchsuchen …")
                },
                &[
                      (if matches!(page,Page::ProjectActivity | Page::Orchestrator | Page::Supervisor | Page::Memorizer) {crate::tr!("Aktiv")} else {crate::tr!("Offen")}, active_count),
                      (if page == Page::Sessions { crate::tr!("Archiviert") } else if matches!(page,Page::ProjectActivity | Page::Orchestrator | Page::Supervisor | Page::Memorizer) {crate::tr!("Verlauf")} else if controllers {crate::tr!("Archiv")} else {crate::tr!("Geschlossen")}, archive_count),
                ],
                &mut selected,
                |ui| {
                    if page == Page::Sessions {
                        let height = ui.text_style_height(&egui::TextStyle::Body)
                            + f32::from(design::INPUT_MARGIN.top + design::INPUT_MARGIN.bottom);
                        let add = design::button(
                            ui,
                            egui::Button::new(crate::tr!("+ Chat"))
                                .min_size(egui::vec2(0.0, height.max(design::ICON_BUTTON_SIZE))),
                            create_blocked,
                        );
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-session-add-manual"), (add.rect, add.enabled())));
                        create = add.clicked();
                    }
                },
                 if page == Page::ProjectActivity { design::SECTION_FILTER_WIDTH } else { 0.0 },
                 |ui| {
                     if page == Page::ProjectActivity {
                         let _filter = design::section_filter(ui, crate::tr!("Nach Rolle filtern"), &mut filter,
                             &[(page, crate::tr!("Alle")), (Page::Orchestrator, "Orchestrator"), (Page::Supervisor, "Supervisor"), (Page::Memorizer, "Memorizer")]);
                         #[cfg(test)]
                         ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-project-activity-filter"), _filter.rect));
                     }
                 },
                (page == Page::Orchestrator).then(|| {
                    (crate::tr!("Alle Fehlgeschlagenen ins Archiv verschieben"), failures.is_empty()
                        .then_some(crate::tr!("Keine fehlgeschlagenen Läufe zum Archivieren vorhanden.")))
                }),
            );
            if archive_all {
                self.settings.archived_orchestrator_failures.extend(failures);
                self.settings_dirty = true;
                self.notice(crate::tr!("Fehlgeschlagene Orchestrator-Läufe archiviert."));
                ui.ctx().request_repaint();
            }
            if filter != previous_filter {
                ui.ctx().data_mut(|data| data.insert_temp(filter_id, filter));
                sessions = sessions_for_page(&s, project, filter);
                ui.ctx().request_repaint();
            }
            self.sessions_closed = selected == 1;
            if indexed && self.desktop_window.as_ref().is_none_or(|(query, ..)|
                query.view != "sessions" || query.project != Some(project)
                    || query.role != session_query_role(filter)
                    || query.q != self.query || query.closed != self.sessions_closed)
            {
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-view-loading"), true));
                crate::skeleton::show(ui, crate::skeleton::Kind::Chats);
                return;
            }
             let needle = if indexed {
                String::new()
            } else { self.query.to_lowercase() };
            awaiting_review.retain(|t| !self.sessions_closed && task_summary(&s, t).to_lowercase().contains(&needle));
             sessions.retain(|c| {
                 (if let Some(closed) = loaded_bucket.filter(|_| filter == previous_filter) {
                     closed == self.sessions_closed
                 } else { session_archived_for_page(
                     &s, c, page, now, &self.settings.archived_orchestrator_failures,
                 ) == self.sessions_closed })
                    && (needle.is_empty()
                        || session_title(&s, c).to_lowercase().contains(&needle)
                         || (matches!(page, Page::Sessions | Page::ProjectActivity)
                             && intent_run_role(c).to_lowercase().contains(&needle))
                        || merger_ticket(&s, c).is_some_and(|t| t.key.to_lowercase().contains(&needle))
                        || c.session_id().to_lowercase().contains(&needle)
                        || c.runner_id.to_string().contains(&needle)
                        || s.runners
                            .iter()
                            .find(|r| r.id == c.runner_id)
                            .is_some_and(|r| r.name.to_lowercase().contains(&needle))
                        || c.agent_progress
                            .as_ref()
                            .is_some_and(|p| p.summary.to_lowercase().contains(&needle)))
            });
            manual.retain(|d| manual_archived(d) == self.sessions_closed
                && (needle.is_empty()
                    || crate::directs::title(&s, d).to_lowercase().contains(&needle)
                    || d.selection.as_ref().is_some_and(|selection| s.runners.iter()
                        .any(|r| r.id == selection.runner_id && r.name.to_lowercase().contains(&needle)))));
        }
        if create {
            crate::directs::create(self, project);
        }
        if sessions.is_empty() && awaiting_review.is_empty() && manual.is_empty() {
            let message = if page == Page::ProjectActivity {
                crate::tr!("Keine passende Projektaktivität").into()
            } else if controllers {
                let modifier = if self.query.is_empty() { "" } else { crate::tr!("passenden ") };
                crate::tr!("Keine {modifier}{}-Läufe", page.title(), modifier = modifier)
            } else if !self.query.is_empty() {
                crate::tr!("Keine passenden Sessions").into()
            } else if self.sessions_closed {
                crate::tr!("Keine geschlossenen Sessions").into()
            } else {
                crate::tr!("Keine Sessions").into()
            };
            design::list_empty_state(ui, page.icon(), &message);
            return;
        }
        enum Row<'a> {
            Work(&'a RunnerCommand),
            Manual(&'a factory_protocol::directs::Direct),
        }
        let session_index = SessionListIndex::new(&s);
        let mut rows: Vec<_> = sessions.iter().map(Row::Work).chain(manual.into_iter().map(Row::Manual)).collect();
        if s.server_capabilities.iter().any(|c|c==factory_protocol::desktop_reads::SCROLL_CAPABILITY) {
            rows.sort_by_key(|row|std::cmp::Reverse(match row {
                Row::Work(c)=>(c.created_unix_ms,c.id),
                Row::Manual(d)=>(d.created_unix_ms,d.id),
            }));
        } else if page == Page::Sessions {
            rows.sort_by_cached_key(|row| std::cmp::Reverse(match row {
                Row::Work(c) => session_index.activity(c),
                Row::Manual(d) => session_index.direct_activity(d),
            }));
        }
        let layout_id = ui.make_persistent_id(("session-list-layout", &self.server, project, page, self.sessions_closed));
        let layout = ui.data_mut(|data| data.get_temp_mut_or_default::<
            std::sync::Arc<std::sync::Mutex<SessionListLayout>>
        >(layout_id).clone());
        let mut layout = layout.lock().unwrap_or_else(|error| error.into_inner());
        let row_ids: Vec<_> = rows.iter().map(|row| match row {
            Row::Work(command) => command.session_root(),
            Row::Manual(direct) => direct.id,
        }).collect();
        let mut scroll=crate::list_scroll::Scroll::prepare(ui,self.desktop_scroll_scope(),
            row_ids.iter().map(ToString::to_string).collect());
        if layout.rows != row_ids {
            layout.rows = row_ids;
            layout.list.reset();
        }
        layout.list.hide_on_resize(None);
        if scroll.inserted>0 {layout.list.items_inserted_at_start(scroll.inserted);}
        let mut area=egui::ScrollArea::vertical()
            .id_salt((
                "sessions",
                project,
                page,
                self.sessions_closed,
            )).animated(false);
        if let Some(offset)=scroll.offset {area=area.vertical_scroll_offset(offset);}
        let output=area.show(ui, |ui| {
                for ticket in awaiting_review {
                    design::task_row_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let title = task_summary(&s, ticket);
                            let width = (ui.available_width() - 220.0).max(1.0);
                            let job = design::elided_text_job(title.clone(), egui::FontId::proportional(18.0), ui.visuals().text_color(), width, 1);
                            ui.add(egui::Label::new(job)).on_hover_text(title);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button(crate::tr!("Intent anzeigen")).clicked() {
                                    self.navigate(Target::Task(project, ticket.id));
                                }
                                let status = crate::tr!("Wartend");
                                 crate::app::status_badge(ui, status, pill_status_color(status));
                            });
                        });
                    });
                }
                  let visible_rows = layout.list.ui_custom_layout(ui, rows.len(), |ui, row| {
                      let start=ui.next_widget_position().y;
                      let c = match &rows[row] {
                          Row::Work(c) => c,
                          Row::Manual(d) => {
                                self.direct_list_card(ui, &s, d, &session_index);
                               scroll.record(&d.id.to_string(),start,ui.next_widget_position().y-start);
                              return 1;
                         }
                     };
                     ui.push_id(c.session_root(), |ui| {
                         if page == Page::ProjectActivity {
                             self.project_activity_card(ui, &s, project, c, &session_index);
                             return;
                         }
                         let _row=design::task_row_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y=4.0;
                            ui.horizontal_top(|ui| {
                                let (status, color) = session_list_pill(&s, page, &c, session_index.last_task(c));
                                let color = if self.sessions_closed && page == Page::Sessions { MUTED } else { color };
                                 let tokens=design::token_label(s.token_totals.by_session.get(&c.session_root()).copied());
                                 let role = (page == Page::Sessions).then(|| intent_run_role(c));
                                  let badges_width=design::badge_width(ui,status)
                                      + tokens.as_deref().map_or(0.0, |label| design::badge_width(ui, label))
                                     + role.map_or(0.0, |role| design::badge_width(ui, role) + ui.spacing().item_spacing.x);
                                let width=(ui.available_width()-badges_width.max(185.0)).max(1.0);
                                ui.allocate_ui_with_layout(egui::vec2(width,0.0),egui::Layout::top_down(egui::Align::LEFT),|ui| {
                                     let title=session_title(&s,&c);
                                     let kind = match c.agent_spec.as_ref().map(|spec| spec.role.as_str()) {
                                         Some("memorizer" | "orchestrator-memory") => design::ListEntryKind::Memorizer,
                                         Some("supervisor") => design::ListEntryKind::Supervisor,
                                         _ => design::ListEntryKind::Session,
                                     };
                                     let _title = design::ticket_title(ui, kind, "", &title,
                                         egui::FontId::proportional(18.0), width).on_hover_text(title);
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-session-row-title",c.session_root())),_title.rect));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min),|ui| {
                                     ui.scope(|ui|crate::app::status_badge(ui,status,color)).response.on_hover_text(session_status(&s,&c));
                                      design::token_pill(ui, tokens.as_deref());
                                      if let Some(role) = role {
                                          badge(ui, role, MUTED);
                                      }
                                });
                            });
                            ui.horizontal_top(|ui| {
                                let metadata_width=(ui.available_width()-290.0).max(100.0);
                                let metadata=ui.allocate_ui_with_layout(egui::vec2(metadata_width,0.0),egui::Layout::top_down(egui::Align::LEFT),|ui| {
                                    ui.spacing_mut().item_spacing.y=design::TASK_METADATA_LINE_GAP;
                                     if let Some(CommandOutput::WorkspaceError { workspace_error }) = &c.result {
                                         ui.add(egui::Label::new(egui::RichText::new(workspace_error).color(RED)).wrap());
                                      } else {
                                          let ticket = session_index.last_task(c);
                                         let task = ticket.map(|t| task_summary(&s, t)).unwrap_or_else(||crate::tr!("Keine zugeordnete Aufgabe").into());
                                         let label = ui.add(egui::Label::new(egui::RichText::new(crate::tr!("Letzte Aufgabe: {task}", task = task)).color(MUTED)).wrap());
                                         if let Some(ticket) = ticket {
                                             label.on_hover_text(task_preview_source(&s, ticket));
                                         }
                                    }
                                     let _activity=ui.colored_label(MUTED,crate::tr!("Zuletzt aktiv {}", timestamp(session_index.activity(c)))).on_hover_text(crate::tr!("Letzte bekannte Änderung an Ausführung, Fragen oder zugeordneter Aufgabe; kein Verbindungs-Heartbeat."));
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-session-row-activity",c.session_root())),_activity.rect));
                                }).response;
                                if c.kind == CommandKind::PrepareWorkspace {
                                    return;
                                }
                                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(),metadata.rect.height()),egui::Layout::right_to_left(egui::Align::Max),|ui| {
                                    let open=ui.button(crate::tr!("OpenCode anzeigen"));
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-session-row-open",c.session_root())),open.rect));
                                    if open.clicked() {self.open_session(project,c.session_root());}
                                    if s.questions.iter().any(|q| q.session_id == c.session_id() && needs_answer(q)) {
                                        let questions = design::button(ui, egui::Button::new(crate::tr!("Zu den Fragen")), design::offline(self.online));
                                        #[cfg(test)]
                                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-session-row-questions", c.session_root())), questions.rect));
                                        if questions.clicked() {
                                            self.navigate(Target::Questions(project, c.session_id()));
                                        }
                                     } else if page == Page::Sessions && session_role_page(c) == Page::Sessions
                                         && c.state == CommandState::Succeeded
                                        && !command_publication_blocked(c) && !session_closed(&s, c)
                                        && s.commands.iter().rev().find(|other| other.stream_id == c.stream_id
                                            && other.kind == CommandKind::RunAgent).is_some_and(|last| last.id == c.id)
                                        && !s.commands.iter().any(|other| other.stream_id == c.stream_id
                                            && matches!(other.state, CommandState::Pending | CommandState::Accepted))
                                    {
                                        if let Some(stream) = s.streams.iter().find(|w| w.id == c.stream_id) {
                                            let close = design::button(ui, egui::Button::new(crate::tr!("Session schließen")), design::offline(self.online));
                                            #[cfg(test)]
                                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-session-row-close", c.session_root())), close.rect));
                                            if close.clicked() {
                                                self.confirm_close_session(c, stream);
                                            }
                                        }
                                    }
                                });
                            });
                        });
                        #[cfg(test)]
                         ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-session-row",c.session_root())),_row.response.rect));
                     });
                      scroll.record(&c.session_root().to_string(),start,ui.next_widget_position().y-start);
                      1
              });
                  if visible_rows.item_range.end==rows.len() && self.backend.loading_more_desktop_rows() {
                      crate::skeleton::tail(ui, crate::skeleton::Kind::Chats);
                  }
                  #[cfg(test)]
                 ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-session-list-range"), visible_rows.item_range));
                 #[cfg(not(test))]
                  let _ = visible_rows;
              });
        let edge=scroll.finish(ui,&output);
        self.load_scroll_edge(edge);
    }
    fn project_activity_card(&mut self, ui: &mut egui::Ui, s: &Snapshot, project: ProjectId,
        command: &RunnerCommand, index: &SessionListIndex<'_>) {
        let root = command.session_root();
        let (status, color) = project_activity_pill(command);
        let can_open = command.kind != CommandKind::PrepareWorkspace;
        let has_questions = can_open && s.questions.iter().any(|q| q.session_id == command.session_id() && needs_answer(q));
        let card = design::intent_list_card(ui, color.gamma_multiply(0.8), can_open, |ui| {
            let (_title, _) = design::intent_list_header(ui, &session_title(s, command),
                s.token_totals.by_session.get(&root).copied(), has_questions,
                |ui, width| design::IntentCardPill::status(ui, "", status, color, None, width),
                |ui| {
                    let questions = design::intent_card_pill_action(ui, egui_phosphor::regular::QUESTION,
                        crate::tr!("Zu den Fragen"), design::offline(self.online));
                    if questions.clicked() { self.navigate(Target::Questions(project, command.session_id())); }
                });
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-session-row-title", root)), _title.rect));
            if let Some(CommandOutput::WorkspaceError { workspace_error }) = &command.result {
                ui.add(egui::Label::new(egui::RichText::new(workspace_error).color(RED)).wrap());
            } else if let Some(progress) = &command.agent_progress {
                design::intent_list_preview(ui, &progress.summary, 3);
            }
            design::intent_list_metadata(ui, format!("{} · {}", intent_run_role(command),
                crate::tr!("Zuletzt aktiv {}", timestamp(index.activity(command)))))
                .on_hover_text(crate::tr!("Letzte bekannte Änderung an Ausführung, Fragen oder zugeordneter Aufgabe; kein Verbindungs-Heartbeat."));
        });
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-session-row", root)), card.rect));
        if card.clicked() { self.open_session(project, root); }
    }

    fn direct_list_card(&mut self, ui: &mut egui::Ui, s: &Snapshot, direct: &factory_protocol::directs::Direct,
        session_index: &SessionListIndex<'_>) {
        ui.push_id(("manual-session", direct.id), |ui| {
            let index = self.tabs.iter().position(|tab| tab.direct_id == Some(direct.id));
            let status = self.direct_current_activity(s, direct, index);
            let (label, color) = (status.label.as_deref().unwrap_or_default(), status.color);
            let reference = direct.reference.as_deref().unwrap_or_default();
            let card = design::intent_list_card(ui, color.gamma_multiply(0.8), true, |ui| {
                let (_title, _) = design::intent_list_header(ui, crate::directs::card_title(s, direct),
                    direct.root_command_id.and_then(|id| s.token_totals.by_session.get(&id).copied()), false,
                    |ui, width| design::IntentCardPill::status(ui, reference, label, color, None, width), |_| {});
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-manual-session-title", direct.id)), _title.rect));
                if let Some(prompt) = direct.current_command_id.and_then(|id| session_index.command(id))
                    .and_then(|command| command.agent_spec.as_ref())
                    .map(|spec| spec.user_prompt.as_deref().unwrap_or(&spec.prompt)) {
                    design::intent_list_preview(ui, prompt, 3);
                }
                design::intent_list_metadata(ui, format!("{} · {}", crate::tr!("Manuell"),
                    crate::tr!("Zuletzt aktiv {}", timestamp(session_index.direct_activity(direct)))));
            });
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-manual-session-card", direct.id)), card.rect));
            if card.clicked() { self.open_direct(direct); }
        });
    }
    fn diagnostics(&mut self, ui: &mut egui::Ui) {
        self.log_contents(ui);
    }

    fn log_contents(&mut self, ui: &mut egui::Ui) {
        self.runner_process_logs.poll(&self.server, &self.local_runners, ui.ctx());
        let mut runners = std::collections::BTreeMap::new();
        runners.extend(self.local_runners.iter().filter(|runner| runner.server == self.server)
            .map(|runner| (runner.id, runner.name.clone())));
        if let Some(snapshot) = &self.snapshot {
            runners.extend(snapshot.runners.iter().map(|r| (r.id, r.name.clone())));
        }
        for id in &self.events.runners {
            runners.entry(*id).or_insert_with(|| id.to_string());
        }
        for (_, id, _, _) in &self.runner_log {
            runners.entry(*id).or_insert_with(|| id.to_string());
        }
        let source_name = |source| log_source_name(&runners, source);
        let filters_inline = ui.horizontal(|ui| {
            let export = design::button(ui, egui::Button::new(crate::tr!("Log exportieren")), None);
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(egui::Id::new("test-log-export-open"), export.rect));
            if export.clicked() {
                self.log_export_options = Some(true);
            }
            if self.log_source != Some(LogSource::Gui) && self.event_before.is_some()
                && design::button(ui, egui::Button::new(crate::tr!("Ältere Einträge laden")), design::offline(self.online)
                    .or(self.events_loading.then_some(crate::tr!("Ältere Einträge werden gerade geladen.")))).clicked()
            {
                self.events_loading = true;
                self.backend.history(self.event_before);
            }
            // Wrap the filters as a group rather than overlapping the actions.
            let fits = ui.available_width() >= 410.0;
            if fits {
                self.log_filters(ui, &runners);
            }
            fits
        }).inner;
        if !filters_inline {
            ui.horizontal(|ui| self.log_filters(ui, &runners));
        }
        use crate::{diagnostics::Severity, log_view::Row};
        let mut rows: Vec<_> = self.action_errors.iter()
            .map(|(time, message)| Row::message(*time, LogSource::Gui, Severity::Error, message.clone().into())).collect();
        rows.extend(self.gui_log.iter().rev().map(|(time, level, message)| Row::message(*time, LogSource::Gui, *level, message.clone().into())));
        rows.extend(self.runner_log.iter().map(|(time, id, level, message)| Row::message(*time, LogSource::Runner(*id), *level, message.clone().into())));
        rows.extend(self.client_error.iter().chain(&self.instance_error).map(|error| Row::message(0, LogSource::Gui, Severity::Error, error.clone().into())));
        rows.extend(self.tabs.iter().flat_map(|tab| tab.archive_errors.values().map(|error|
            Row::message(0, LogSource::Gui, Severity::Error, format!("OpenCode · {}: {error}", tab.title).into()))));
        rows.extend(self.task_errors.iter().map(|(id, (_, error))| Row::message(0, LogSource::Gui, Severity::Error, format!("{id}: {error}").into())));
        self.log_view.update(&self.events, self.runner_process_logs.revision, &self.runner_process_logs.rows,
            rows, self.log_source, self.log_severity);
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-log-area"), ui.available_rect_before_wrap()));
        egui::Frame::new().fill(egui::Color32::BLACK).inner_margin(10).show(ui, |ui| {
            ui.style_mut().override_font_id = Some(egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE));
            if self.online && self.events_loading && !self.events.initialized && self.action_errors.is_empty()
                && self.gui_log.is_empty() && self.runner_log.is_empty()
                && self.client_error.is_none() && self.instance_error.is_none() {
                crate::skeleton::show(ui, crate::skeleton::Kind::History);
                return;
            }
            self.log_view.show(ui, &source_name);
        });
        if let Some(anonymized) = log_export_dialog(ui.ctx(), &mut self.log_export_options) {
            self.backend.save_log(self.log_view.export_rows(), anonymized, move |source| log_source_name(&runners, source));
        }
    }

    fn log_filters(&mut self, ui: &mut egui::Ui, runners: &BTreeMap<RunnerId, String>) {
        let source_name = |source| log_source_name(runners, source);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let source_filter = egui::ComboBox::from_id_salt("log-source")
                .selected_text(self.log_source.map_or_else(|| crate::tr!("Alle Komponenten").into(), &source_name))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.log_source, None, crate::tr!("Alle Komponenten"));
                    for source in [LogSource::Gui, LogSource::Factory].into_iter()
                        .chain(runners.keys().copied().map(LogSource::Runner))
                    {
                        let response = ui.selectable_value(&mut self.log_source, Some(source), source_name(source));
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new(("test-log-source-option", source)), response.rect));
                        let _ = response;
                    }
                });
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-log-source-filter"), source_filter.response.rect));
            let _ = source_filter;
            let severity_filter = egui::ComboBox::from_id_salt("log-severity")
                .width(85.0)
                .selected_text(self.log_severity.label())
                .show_ui(ui, |ui| {
                    for level in crate::diagnostics::Severity::ALL {
                        let response = ui.selectable_value(&mut self.log_severity, level, level.label());
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new(("test-log-severity-option", level)), response.rect));
                        let _ = response;
                    }
                });
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-log-severity-filter"), severity_filter.response.rect));
            severity_filter.response.on_hover_text(crate::tr!("Zeigt diese Severity und alle höheren Stufen."));
            ui.label(crate::tr!("Severity"));
        });
    }
    fn session_tab(&mut self, ui: &mut egui::Ui) {
        let index = self.active_tab - 1;
        if index >= self.tabs.len() {
            self.active_tab = 0;
            return;
        }
        let intent=self.tabs[index].intent;
        let show_details = self.session_shows_intent_details(index);
        if self.tabs[index].showing_intent_integrator(self.snapshot.as_deref()) {
            crate::project_merger_view::prepare_intent(self,index);
        }
        if let Some((id, snapshot)) = intent.zip(self.snapshot.clone()) {
            if let Some(ticket) = snapshot.tickets.iter().find(|ticket| ticket.id == id).filter(|_| show_details) {
                for question in snapshot.questions.iter().filter(|q| intent_clarification(q, ticket)) {
                    ui.push_id(("intent-clarification", question.id), |ui| {
                        if let Some(title) = question.external.payload["title"].as_str() { ui.strong(title); }
                        crate::dialogs::inline_question_answer(ui, self, question);
                    });
                }
            }
        }
        if let Some(id) = intent.filter(|_| show_details) {
            self.intent_overview_tab(ui, index, id);
        } else if !crate::project_agents::intent_log(self, ui, index) {
            self.session_body(ui, index, ui.available_height());
        }
    }

    fn session_shows_intent_details(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        tab.phase_log == Some("intent") || tab.intent.is_some_and(|id|
            self.snapshot.as_ref().and_then(|s| self.ticket_for_view(s, id)).is_some_and(|ticket| ticket.draft))
    }

    fn intent_overview_tab(&mut self, ui: &mut egui::Ui, index: usize, id: TicketId) {
        let Some(snapshot) = self.snapshot.clone() else { return; };
        let Some(ticket) = self.ticket_for_view(&snapshot, id).cloned() else { return; };
        let payload = self.task_data(&ticket);
        let mut settings = std::mem::take(&mut self.tabs[index].intent_settings);
        let path = format!("/v1/tasks/{id}/settings");
        settings.settle(self);
        if settings.value.as_ref().and_then(Option::as_ref).is_some_and(|s| s.revision.0 < ticket.revision.0) {
            settings.value = None;
        }
        settings.load(self, &path);
        conversation::session_surface(ui, ui.available_height(), |ui| {
            egui::ScrollArea::vertical().id_salt(("intent-overview", id)).auto_shrink([false, false])
                .scroll_source(egui::scroll_area::ScrollSource { drag: false, ..Default::default() })
                .show_viewport(ui, |ui, viewport| {
                    let visible = viewport.translate(ui.max_rect().min.to_vec2()).intersect(ui.clip_rect());
                    conversation::transcript_surface(ui, visible, None, |ui| {
                        let problems: Vec<_> = active_intent_problems(&snapshot, ticket.project_id)
                            .filter(|(_, owner)| owner.id == id).collect();
                        if ticket.status.allows_runner_reassignment(ticket.execution_command.is_some(),ticket.requested_session.is_some())
                            && snapshot.editable_tasks.contains_key(&id) {
                            if design::button(ui,egui::Button::new(crate::tr!("Runner wechseln")),
                                design::offline(self.online)).clicked() {
                                self.edit_task(id);
                            }
                        }
                        if intent_has_blocker(&ticket) && !problems.iter().any(|(problem, _)| !problem.reason.trim().is_empty()) {
                            let detail = intent_blocker_detail(&snapshot, &ticket).or_else(||
                                (ticket.status != TicketState::RecoveryQueued
                                    && !snapshot.questions.iter().any(|q| intent_clarification(q, &ticket))
                                    && !self.intent_context_pending.contains(&id)).then_some(crate::tr!(
                                    "Die Factory meldet eine Blockade ohne Fehlerdetails. Prüfe den Verlauf der Factory-Phasen dieses Intents.")));
                            if let Some(detail) = detail {
                                conversation::factory_error(ui, detail);
                            }
                        }
                        if !problems.is_empty() {
                            self.intent_problems(ui, &snapshot, problems);
                            let line_height = conversation::line_height(ui);
                            ui.add_space(line_height);
                        }
                        conversation::transcript_text(ui, |ui| {
                            ui.strong(crate::tr!("Prompt"));
                            let line_height = conversation::line_height(ui);
                            ui.add_space(line_height);
                            if let Some(payload) = payload.as_deref() {
                                if !payload.images.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                                        for (i, image) in payload.images.iter().enumerate() {
                                            ui.push_id(i, |ui| {
                                                let detail = design::attachment_details(&image.mime, &image.data);
                                                design::attachment_preview_tile(ui, &image.name, &detail, |ui| {
                                                    self.image_thumbnail(ui, format!("intent/{id}/{}/{i}", payload.revision.0),
                                                        image, design::ATTACHMENT_SIZE - egui::Vec2::splat(8.0))
                                                });
                                            });
                                        }
                                    });
                                    ui.add_space(8.0);
                                }
                                conversation::SubmittedPrompt::new(task_intent_source(payload),
                                    payload.files.iter().map(|f| f.name.as_str()))
                                    .show(ui, self, BLUE);
                            } else if let Some((_, error)) = self.task_errors.get(&id) {
                                ui.colored_label(RED, error);
                                if self.online && ui.button(crate::tr!("Erneut versuchen")).clicked() {
                                    self.task_errors.remove(&id);
                                }
                            } else {
                                ui.colored_label(MUTED, if self.online { crate::tr!("Wird geladen …") } else { crate::tr!("Offline") });
                            }
                            ui.add_space(line_height);
                            ui.strong(crate::tr!("Settings"));
                            ui.add_space(line_height);
                            let runner = ticket.requested_runner.map(|id| snapshot.runners.iter()
                                .find(|runner| runner.id == id).map(|runner| runner.name.clone())
                                .unwrap_or_else(|| id.to_string())).unwrap_or_else(|| crate::tr!("Auto Runner").into());
                            ui.label(format!("Runner: {runner}"));
                            if let Some(Some(value)) = &settings.value {
                                let catalog = self.models.factory.value.as_ref().map_or(&[][..], |m| m.accesses.as_slice());
                                let model = value.models.as_ref().and_then(|models| models.implementer_override.as_ref()
                                    .or(models.implementer.as_ref())).map(|model| crate::model_settings::label(catalog, model));
                                let model = match (value.models.as_ref().and_then(|m| m.implementer_override.as_ref()), model) {
                                    (None, Some(model)) => format!("Default ({model})"),
                                    (_, Some(model)) => model,
                                    _ => "Default".into(),
                                };
                                ui.label(format!("{}: {model}", crate::tr!("Modell")));
                                for (label, enabled) in [(crate::tr!("Grill me"), value.grill_me),
                                    (crate::tr!("Projektwissen"), value.include_project_knowledge)] {
                                    let (icon, color, state) = if enabled {
                                        (egui_phosphor::regular::CHECK_CIRCLE, GREEN, crate::tr!("Aktiviert"))
                                    } else {
                                        (egui_phosphor::regular::X, MUTED, crate::tr!("Deaktiviert"))
                                    };
                                    ui.horizontal(|ui| {
                                        ui.label(format!("{label}:"));
                                        ui.colored_label(color, icon).on_hover_text(state).widget_info(||
                                            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, state));
                                    });
                                }
                                let mcps = crate::mcp_settings::intent_names(ui, self, &value.local_mcps);
                                ui.label(format!("MCPs: {}", if mcps.is_empty() { crate::tr!("Keine").into() }
                                    else { mcps.join(", ") }));
                            } else if let Some(error) = &settings.error {
                                ui.colored_label(RED, error);
                                if self.online && ui.button(crate::tr!("Erneut versuchen")).clicked() { settings.fetch(self, &path); }
                            } else if matches!(&settings.value, Some(None)) {
                                ui.colored_label(MUTED, crate::tr!("Diese Factory stellt die übrigen Intent-Settings noch nicht bereit. Aktualisiere die Factory und lade die Settings erneut."));
                                if self.online && ui.button(crate::tr!("Erneut versuchen")).clicked() { settings.fetch(self, &path); }
                            } else {
                                ui.colored_label(MUTED, if self.online { crate::tr!("Wird geladen …") } else { crate::tr!("Offline") });
                            }
                        });
                    });
                });
        });
        self.tabs[index].intent_settings = settings;
    }

    fn session_header(&mut self, ui: &mut egui::Ui, index: usize) {
        if let Some(snapshot) = self.snapshot.as_deref() {
            self.tabs[index].follow_phase_continuation(snapshot);
        }
        let agent_actions = crate::project_agents::session_actions(self, ui, index);
        let tab = &self.tabs[index];
        let snapshot = self.snapshot.clone();
        let full_intent = tab.intent.and_then(|id| self.task_payloads.get(&id)).cloned();
        let intent = snapshot.as_deref().and_then(|s| {
            let id = tab.intent?;
            let current = s.tickets.iter().find(|ticket| ticket.id == id);
            let ticket = full_intent.as_deref().filter(|full| current.is_none_or(|t| t.revision == full.revision)).or(current)?;
            Some((s, ticket))
        });
        let status = if tab.merger {
            crate::project_sync_view::integrator_status(self, tab.project).map(|(label,color)| {
                (std::borrow::Cow::Borrowed(label),color)
            })
        } else {
            intent.map(|(s, ticket)| (
                crate::overview::intent_status_label(s, ticket), intent_wait_color(ticket.status, ticket.state_changed_unix_ms),
            ))
        };
        let status = status.as_ref().map(|(label, color)| (label.as_ref(), *color));
        let accept = intent.and_then(|(s, ticket)| self.intent_accept_control(s, ticket));
        let more_action = (egui_phosphor::regular::DOTS_THREE, crate::tr!("Weitere OpenCode-Aktionen"));
        let direct = tab.direct_id.and_then(|id| snapshot.as_ref()?.directs.iter().find(|d| d.id == id)).filter(|d| !d.release_agent);
        let delete_blocked = direct.and_then(|direct| crate::directs::delete_blocker(self, snapshot.as_deref()?, direct));
        let title = tab.display_title(snapshot.as_deref()).into_owned();
        let project = snapshot.as_ref().and_then(|s| s.projects.iter().find(|p| p.id == tab.project));
        let mut go_back = false;
        let statistics_target = tab.intent.map(|id|crate::statistics::Target {kind:"intent",id:id.to_string()})
            .or_else(||tab.direct_id.map(|id|crate::statistics::Target {kind:"chat",id:id.to_string()}));
        let is_intent = tab.intent.is_some();
        let mut open_statistics = false;
        let controls = page_header_row(ui, |ui| {
                let back = design::flat_icon_button(ui, egui_phosphor::regular::ARROW_LEFT, crate::tr!("Zurück"), None);
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-session-back"), back.rect));
                go_back = back.clicked();
                if statistics_target.is_some() && !is_intent {
                    let statistics=design::flat_icon_button(ui,egui_phosphor::regular::CHART_BAR,
                        crate::tr!("Statistik"),(!self.online).then_some(crate::tr!("Offline")));
                    open_statistics=statistics.clicked();
                    #[cfg(test)]
                    ui.data_mut(|d|d.insert_temp(egui::Id::new("test-statistics-button"),statistics.rect));
                }
                if let Some(project) = project {
                    if project.logo.as_ref().and_then(|logo| crate::project_logo::show_image(ui, logo, 24.0)).is_none() {
                        let label = if project.key.is_empty() { &project.name } else { &project.key };
                        let text = RichText::new(label).size(design::PAGE_TITLE_FONT_SIZE);
                        let galley = egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Truncate),
                            ui.available_width() * 0.25, egui::TextStyle::Body);
                        ui.label(galley)
                            .on_hover_text(&project.name);
                    }
                    ui.label(RichText::new(egui_phosphor::regular::CARET_RIGHT).color(MUTED));
                }
                if let Some(role) = agent_actions {
                    let [more, delete, choose] = design::session_content_header(ui, &title, [
                        (more_action.0, more_action.1, None),
                        (egui_phosphor::regular::TRASH,
                            crate::project_agents::cleanup_title(role), (!self.online).then_some(crate::tr!("Offline"))),
                        (egui_phosphor::regular::LIST_CHECKS, crate::tr!("Sessions auswählen"), None),
                    ], status);
                    crate::project_agents::show_session_actions(self, ui, index, role, Some(choose), delete);
                    Some((more, None, false, false))
                } else if let Some(direct) = direct.filter(|d| d.state != factory_protocol::directs::DirectState::Archived) {
                    let archive_blocked = snapshot.as_ref().and_then(|s| crate::directs::archive_blocker(self, s, direct));
                    let [trash, archive, more] = design::session_content_header(ui, &title, [
                        (egui_phosphor::regular::TRASH, crate::tr!("Chat löschen"), delete_blocked),
                        (egui_phosphor::regular::BOOK, crate::tr!("Chat archivieren"), archive_blocked),
                        (more_action.0, more_action.1, None),
                    ], status);
                    #[cfg(test)]
                    ui.data_mut(|d| {
                        d.insert_temp(egui::Id::new("test-direct-trash"), trash.rect);
                        d.insert_temp(egui::Id::new("test-direct-archive"), (archive.rect, archive.enabled()));
                    });
                    Some((more, None, trash.clicked(), archive.clicked()))
                } else if direct.is_some() {
                    let [trash, more] = design::session_content_header(ui, &title, [
                        (egui_phosphor::regular::TRASH, crate::tr!("Chat löschen"), delete_blocked),
                        (more_action.0, more_action.1, None),
                    ], status);
                    #[cfg(test)]
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-direct-trash"), trash.rect));
                    Some((more, None, trash.clicked(), false))
                } else if is_intent {
                    let ([more, statistics], accept) = design::intent_content_header(ui, &title, [
                        (more_action.0, more_action.1, None),
                        (egui_phosphor::regular::CHART_BAR, crate::tr!("Statistik"),
                            (!self.online).then_some(crate::tr!("Offline"))),
                    ], status, accept);
                    open_statistics = statistics.clicked();
                    #[cfg(test)]
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-statistics-button"), statistics.rect));
                    Some((more, accept, false, false))
                } else {
                    let (_, [more], accept) = design::content_header(ui, &title, [more_action], status, accept, true, false);
                    Some((more, accept, false, false))
                }
            });
        if go_back {
            self.active_tab = 0;
            ui.ctx().request_repaint();
            return;
        }
        if let Some((more, accept, delete, archive)) = controls {
            if let Some(direct) = direct.filter(|_| delete) {
                crate::directs::confirm_delete(self, direct);
            }
            if let Some(direct) = direct.filter(|_| archive) {
                crate::directs::confirm_archive(self, direct);
            }
            if let (Some(response), Some((_, ticket))) = (accept, intent) {
                self.handle_intent_accept(ui, ticket, response);
            }
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(egui::Id::new("test-session-more"), more.rect));
            let menu = egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(220.0);
                self.session_more_menu(ui, index, intent)
            });
            if menu.is_some_and(|menu| menu.inner) { return; }
        }
        if let Some(target)=statistics_target.filter(|_|open_statistics) {crate::statistics::open(self,target);}
        if let Some(error) = agent_actions.and_then(|role|
            crate::project_agents::cleanup_error(self, self.tabs[index].project, role)) {
            ui.add(egui::Label::new(RichText::new(error).color(RED)).wrap());
        }
        let tab = &self.tabs[index];
        if let Some((s, ticket)) = intent {
            let mut runs = intent_runs(s, ticket);
            for command in tab.phase_commands.values() {
                if !runs.iter().any(|c|c.id==command.id) {runs.push(command);}
            }
            runs.sort_by_key(|c|(c.created_unix_ms,c.id));
            let (run, log) = self.session_run_controls(ui, s, ticket, &runs, index);
            if let Some(run) = run.cloned() {
                self.switch_intent_run(index, s, ticket.id, &run);
            }
            if let Some(log) = log { self.tabs[index].phase_log = Some(log); }
            return;
        }
        // A rendered phase row already reaches the frame edge, even if it wraps.
        ui.expand_to_include_y(ui.min_rect().bottom() + f32::from(PAGE_HEADER_PADDING));
    }

    fn intent_details_control(&self, ui: &mut egui::Ui, ticket: TicketId, active: bool) -> bool {
        let button = ui.push_id(("intent-stage-tab", ticket, "Intent"), |ui|
            design::tab_with_icon(ui, Some(egui_phosphor::regular::LIGHTBULB),
                crate::tr!("Intent"), active, 96.0, false).0).inner;
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-session-role", "Intent")), button.rect));
        button.clicked()
    }

    fn session_run_controls<'a>(&self, ui: &mut egui::Ui, snapshot: &Snapshot, ticket: &Ticket,
        runs: &[&'a RunnerCommand], tab_index: usize,
    ) -> (Option<&'a RunnerCommand>, Option<&'static str>) {
        let tab = &self.tabs[tab_index];
        let (root, selected) = (tab.root, tab.selected_execution);
        let mut choice = None;
        let mut log = None;
        ui.horizontal_wrapped(|ui| {
            let details = ticket.draft || tab.phase_log == Some("intent");
            if self.intent_details_control(ui, ticket.id, details) && !details { log = Some("intent"); }
            for role in ["Orchestrator", "Discussion", "Implementer", "Reviewer", "Integrator"] {
                let group: Vec<_> = runs.iter().copied().filter(|run| intent_run_stage(run) == role
                    || role == "Integrator" && intent_run_stage(run) == "Git Merge").collect();
                if matches!(role, "Orchestrator" | "Integrator") {
                    let enabled = !ticket.draft && (role == "Orchestrator" || !group.is_empty()
                        || self.intent_integrations.contains_key(&ticket.id)
                        || tab.showing_intent_integrator(Some(snapshot)));
                    let key = if role == "Orchestrator" { "orchestrator" } else { "integrator" };
                    let active = if role == "Integrator" { tab.showing_intent_integrator(Some(snapshot)) }
                        else { crate::project_agents::log_role(self, tab_index) == Some(key) };
                    let status = group.last().map_or_else(|| if role == "Integrator" {
                        self.integration_tab_status(ticket).unwrap_or(design::RunTabStatus::Idle)
                    } else { design::RunTabStatus::Idle }, |run|
                        self.run_tab_status(snapshot, ticket, run, &group));
                    let id = ui.make_persistent_id(("intent-stage-tab", ticket.id, role));
                     let (button, _) = ui.add_enabled_ui(enabled, |ui|
                         design::run_tab(ui, id, role, active, status, false, self.factory_flow.animations_enabled())).inner;
                    #[cfg(test)]
                    ui.data_mut(|data| {
                        data.insert_temp(egui::Id::new(("test-session-role", role)), button.rect);
                        data.insert_temp(egui::Id::new(("test-session-role-enabled", role)), button.enabled());
                    });
                    if button.clicked() && !active || log.is_none() && choice.is_none()
                        && role == "Integrator" && tab.phase_log == Some(key) && !group.is_empty() {
                        if let Some(run) = group.last().filter(|_| role == "Integrator") { choice = Some(*run); }
                        else { log = Some(key); }
                    }
                    continue;
                }
                let Some(latest) = group.last() else {
                    let title = match role {
                        "Discussion" => crate::tr!("Diskussion"),
                        "Implementer" => crate::tr!("Implementierung"),
                        _ => role,
                    };
                    let id = ui.make_persistent_id(("intent-stage-tab", ticket.id, role));
                    let (_button, _) = ui.add_enabled_ui(false, |ui|
                        design::run_tab(ui, id, title, false, design::RunTabStatus::Idle, false,
                            self.factory_flow.animations_enabled())).inner;
                    #[cfg(test)]
                    ui.data_mut(|data| {
                        data.insert_temp(egui::Id::new(("test-session-role", role)), _button.rect);
                        data.insert_temp(egui::Id::new(("test-session-role-enabled", role)), _button.enabled());
                    });
                    continue;
                };
                let active = tab.phase_log.is_none() && group.iter().any(|run| Some(run.id) == selected
                    || (selected.is_none() && run.session_root() == root));
                let mut attempts: Vec<&RunnerCommand> = Vec::new();
                let key = RunnerCommand::session_root;
                for run in group.iter().copied() {
                    if let Some(slot) = attempts.iter_mut().find(|prior| key(prior) == key(run)) {
                        *slot = run;
                    } else {
                        attempts.push(run);
                    }
                }
                let selected_key = group.iter().rev().find(|run| Some(run.id) == selected
                    || (selected.is_none() && run.session_root() == root)).map(|run| key(run));
                let index = attempts.iter().position(|run| Some(key(run)) == selected_key)
                    .unwrap_or_else(|| attempts.iter().position(|run| key(run) == key(latest)).unwrap());
                let label = |index: usize| match role {
                    "Discussion" => format!("{} · {}", crate::tr!("Diskussion"), timestamp(attempts[index].created_unix_ms)),
                    "Implementer" => crate::tr!("Implementierung").into(),
                    "Reviewer" => "Reviewer".into(),
                    _ => crate::tr!("Versuch {}", index + 1),
                };
                let run = attempts[index];
                let title = match role {
                    "Discussion" => crate::tr!("Diskussion").into(),
                    "Implementer" => label(index),
                    _ => role.into(),
                };
                let status = self.run_tab_status(snapshot, ticket, run, &attempts);
                let id = ui.make_persistent_id(("intent-stage-tab", ticket.id, role));
                let (tab, menu) = design::run_tab(ui, id, &title, active, status,
                     attempts.len() > 1, self.factory_flow.animations_enabled());
                #[cfg(test)]
                ui.data_mut(|data| {
                    data.insert_temp(egui::Id::new(("test-session-role", role)), tab.rect);
                    data.insert_temp(egui::Id::new(("test-session-role-enabled", role)), tab.enabled());
                });
                if tab.clicked() && !active {
                    choice = Some(run);
                }
                if let Some(menu) = menu {
                    let popup = egui::Popup::menu(&menu).show(|ui| {
                            for (option_index, run) in attempts.iter().copied().enumerate() {
                                let title = if matches!(role, "Implementer" | "Reviewer") {
                                    format!("{} · {}", label(option_index), timestamp(run.created_unix_ms))
                                } else {
                                    label(option_index)
                                };
                                let option = ui.selectable_label(active && option_index == index, title)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                #[cfg(test)]
                                ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-session-attempt", run.id)), option.rect));
                                if option.clicked() {
                                    choice = Some(run);
                                    ui.close();
                                }
                            }
                        });
                    if let Some(popup) = popup.filter(|popup| menu.layer_id.order == popup.response.layer_id.order) {
                        ui.memory_mut(|memory| memory.areas_mut().set_sublayer(menu.layer_id, popup.response.layer_id));
                    }
                    #[cfg(test)]
                    if active {
                        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-session-attempt-menu"), menu.rect));
                    }
                }
            }
        });
        (choice, log)
    }

    pub(crate) fn integration_tab_status(&self, ticket: &Ticket) -> Option<design::RunTabStatus> {
        use design::RunTabStatus::*;
        use egui_phosphor::regular::{CHECK, WARNING};
        use factory_protocol::project_sync::IntegrationStatus;
        // The Intent owns the current workflow state. A separately polled
        // integration receipt must not keep an accepted/queued Intent running.
        use factory_core::TicketState::*;
        if matches!(ticket.status, IntegrationQueued | IntegrationRetry | IntegrationAgentMerge | IntegrationCheckoutBlocked
            | IntegrationCheckoutResume | TargetMainPending | TargetMainConfirmed | WaitingAcceptance
            | Accepted | Done | MergerExhausted | LegacyFactoryConfirmed | Cancelled) {
            let color = intent_wait_color(ticket.status, ticket.state_changed_unix_ms);
            return Some(if ticket.status.pill_status() == "working" {
                if self.online { Working(BLUE) } else { Idle }
            } else {
                let label = crate::model::intent_status_label(ticket.status);
                Glyph(design::labeled_status_icon(label, color), color, label)
            });
        }
        let progress = &self.intent_integrations.get(&ticket.id)?.progress;
        Some(if progress.status == IntegrationStatus::Integrated {
            Glyph(CHECK, GREEN, crate::tr!("Abgeschlossen"))
        } else if self.online && progress.working {
            Working(BLUE)
        } else if progress.blocker.is_some() {
            Glyph(WARNING, RED, crate::tr!("Übernahme blockiert"))
        } else {
            // A finished repair is only a candidate, not an integrated result.
            design::RunTabStatus::waiting(crate::tr!("Wartet auf Übernahme"))
        })
    }

    fn run_tab_status(&self, snapshot: &Snapshot, ticket: &Ticket, run: &RunnerCommand,
        attempts: &[&RunnerCommand]) -> design::RunTabStatus {
        use design::RunTabStatus::*;
        use crate::app::PURPLE;
        use egui_phosphor::regular::{CHECK, PAUSE, QUESTION, WARNING, X};
        let stage = intent_run_stage(run);
        let current_phase = match ticket.status.overview() {
            factory_core::IntentOverviewColumn::Orchestrator => stage == "Orchestrator",
            factory_core::IntentOverviewColumn::Implementer => matches!(stage, "Implementer" | "Discussion"),
            factory_core::IntentOverviewColumn::Validation => matches!(stage, "Reviewer" | "Integrator" | "Git Merge"),
            _ => false,
        };
        if current_phase && ticket.status.pill_status() == "technical" {
            return Glyph(egui_phosphor::regular::CLOCK,
                intent_wait_color(ticket.status, ticket.state_changed_unix_ms),
                crate::model::intent_status_label(ticket.status));
        }
        let status = session_status(snapshot, run);
        if stage == "Implementer" && status == crate::tr!("Braucht Antwort") {
            return Glyph(QUESTION, PURPLE, status);
        }
        if self.online && stage == "Implementer" && run.state == CommandState::Accepted
            && !runner_offline_for_command(snapshot,run)
            && ![crate::tr!("Pausiert"),crate::tr!("OpenCode-Turn pausiert")].contains(&status) {
            if let Some(state)=snapshot.session_states.get(&run.id) {
                use factory_protocol::interactive::InteractiveState as I;
                return match state {
                    I::NeedsInput=>Glyph(QUESTION,PURPLE,crate::tr!("Braucht Antwort")),
                    I::Delivering=>design::RunTabStatus::waiting(crate::tr!("Wartet auf Zustellung")),
                    I::WaitingTurn=>design::RunTabStatus::waiting(crate::tr!("In Warteschlange")),
                    I::Retry(_)=>design::RunTabStatus::waiting(crate::tr!("Wartet auf Runner-Rückmeldung")),
                    I::Failed=>Glyph(WARNING,RED,crate::tr!("Fehlgeschlagen")),
                    I::Idle=>Idle,
                    I::Paused=>Glyph(PAUSE,AMBER,crate::tr!("Projekt pausiert")),
                    _=>Working(BLUE),
                };
            }
        }
        if matches!(stage, "Integrator" | "Git Merge") {
            if let Some(status) = self.integration_tab_status(ticket) {
                return status;
            }
        }
        // A live attempt still belongs to this phase while an older attempt is being read.
        if self.online && attempts.iter().any(|c| {
            let matching_tabs = || self.tabs.iter().enumerate().filter(|(_, tab)| tab.intent == Some(ticket.id));
            !runner_offline_for_command(snapshot, c) && (
                matching_tabs().any(|(index, _)| self.tab_prompt_pending_for(index, c.session_root()))
                || crate::overview::agent_running(snapshot, c)
                    && c.agent_progress.as_ref().is_none_or(|p|
                        matches!(p.phase, AgentPhase::Starting | AgentPhase::Running | AgentPhase::Finalizing))
                    && (c.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::Finalizing)
                        || !matching_tabs().any(|(index, _)| self.session_turn_has_ended(index, c, true))))
        })
        {
            return Working(BLUE);
        }
        if stage != "Discussion" {
            if stage == "Reviewer" {
                use factory_protocol::desktop_reads::ReviewOutcome::*;
                return match self.intent_review_outcomes.get(&ticket.id).and_then(|outcomes| outcomes.get(&run.id)) {
                    Some(Approved) => Glyph(CHECK, GREEN, crate::tr!("Freigegeben")),
                    Some(NotApproved) => Glyph(X, RED, crate::tr!("Nicht freigegeben")),
                    None if run.state == CommandState::Failed => Glyph(X, RED, crate::tr!("Fehlgeschlagen")),
                    None if run.state == CommandState::Succeeded => design::RunTabStatus::waiting(crate::tr!("Wartet auf Review-Entscheidung")),
                    _ => Idle,
                };
            }
            if command_publication_blocked(run) {
                return Glyph(WARNING, RED, crate::tr!("Übernahme blockiert"));
            }
            match run.state {
                CommandState::Succeeded => return Glyph(CHECK, GREEN, crate::tr!("Abgeschlossen")),
                CommandState::Failed => return Glyph(X, RED, crate::tr!("Fehlgeschlagen")),
                _ => {}
            }
            if stage == "Implementer" {
                if [crate::tr!("Pausiert"), crate::tr!("OpenCode-Turn pausiert"), crate::tr!("Unterbrochen")].contains(&status) {
                    return Glyph(PAUSE, AMBER, status);
                }
                if runner_offline_for_command(snapshot, run) {
                    return design::RunTabStatus::waiting(crate::tr!("Wartet auf Runner-Rückmeldung"));
                }
                if run.state == CommandState::Pending {
                    return design::RunTabStatus::waiting(status);
                }
            } else {
                return Idle;
            }
        }
        if !self.online { return Idle; }
        let root = run.session_root();
        let prompt_blocked = snapshot.questions.iter().any(|q| question_blocks_prompt(q)
            && snapshot.commands.iter().any(|c| c.id == q.command_id && c.session_root() == root));
        let prompt = self.session_prompt_state(ticket.project_id, root, prompt_blocked);
        if prompt.show_composer && prompt.send_blocked.is_none() { Promptable } else { Idle }
    }

    fn session_body(&mut self, ui: &mut egui::Ui, index: usize, height: f32) {
        if !self.session_subagents(ui, index, height) { self.session_body_contents(ui, index, height); }
    }

    fn session_body_contents(&mut self, ui: &mut egui::Ui, index: usize, height: f32) {
        conversation::session_surface(ui, height, |ui| self.session_content(ui, index));
    }

    fn intent_accept_blocker(&self, snapshot: &Snapshot, ticket: &Ticket) -> Option<&'static str> {
        let path = format!("/v1/tasks/{}/action", ticket.id);
        design::offline(self.online)
            .or(design::incompatible(!server_supports(snapshot, INTENT_ACTION_CAPABILITY)))
            .or(design::pending(self.settings.pending.iter().any(|r| r.server == self.server && r.path == path)))
    }

    fn accept_intent(&mut self, ticket: &Ticket) {
        let request = self.write(intent_action_label(IntentAction::Accept), "POST", format!("/v1/tasks/{}/action", ticket.id),
            json!(RunIntentAction { request_id: RequestId::new(), expected_revision: ticket.revision,
                action: IntentAction::Accept }));
        self.factory_flow.accept_started(ticket.id, request);
        self.backend.context().request_repaint();
    }

    fn intent_accept_control(&self, snapshot: &Snapshot, ticket: &Ticket) -> Option<(&'static str, &'static str, Option<&'static str>)> {
        ticket.status.permits("accept").then(|| (egui_phosphor::regular::CHECK,
            intent_action_label(IntentAction::Accept), self.intent_accept_blocker(snapshot, ticket)))
    }

    pub(crate) fn intent_accept_button(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, ticket: &Ticket) {
        if let Some((glyph, label, blocked)) = self.intent_accept_control(snapshot, ticket) {
            let response = design::intent_card_accept_action(ui, glyph, label, blocked);
            self.handle_intent_accept(ui, ticket, response);
        }
    }

    fn handle_intent_accept(&mut self, _ui: &egui::Ui, ticket: &Ticket, response: egui::Response) {
        #[cfg(test)]
        _ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-intent-accept", ticket.id)), response.rect));
        if response.clicked() {
            self.accept_intent(ticket);
        }
    }

    fn intent_accept_menu(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, ticket: &Ticket) {
        if ticket.status.permits("accept") && session_menu_item(ui, intent_action_label(IntentAction::Accept),
            self.intent_accept_blocker(snapshot, ticket)).clicked() {
            self.accept_intent(ticket);
            ui.close();
        }
    }

    fn intent_management_actions(&mut self, ui: &mut egui::Ui, s: &Snapshot, t: &Ticket, in_menu: bool) {
        let item = |ui: &mut egui::Ui, label, blocked| {
            if in_menu { session_menu_item(ui, label, blocked) }
            else { design::button(ui, egui::Button::new(label), blocked) }
        };
        let draft = t.status == TicketState::Draft;
        let offline = design::offline(self.online);
        if t.status.permits("edit") && (draft || s.editable_tasks.contains_key(&t.id)) {
            let edit = item(ui, crate::tr!("Bearbeiten …"), offline);
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-task-detail-edit", t.id)), edit.rect));
            if edit.clicked() { self.edit_task(t.id); }
        }
        if draft {
            if self.settings.task_drafts.iter().any(|d| d.server == self.server && d.ticket == Some(t.id)
                && d.queue_resolution == Some(crate::persistence::DraftQueueResolution::Conflict))
            {
                let separate = item(ui, crate::tr!("Lokale Änderungen separat sichern"), None);
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-task-detail-separate", t.id)), separate.rect));
                if separate.clicked() { self.separate_conflicting_draft(t.id); }
            }
            let queue = item(ui, crate::tr!("Einreihen"), offline);
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-task-detail-queue", t.id)), queue.rect));
            if queue.clicked() {
                self.detail = None;
                self.enqueue_draft(t.id);
            }
        } else if t.status.permits("enqueue") && s.editable_tasks.contains_key(&t.id)
            && item(ui, crate::tr!("Aus der Queue nehmen"), offline).clicked()
        {
            self.take_out_of_queue(t.id);
        }

        let deletion = intent_deletion(s, t);
        let busy = self.intent_delete_blocker(t.id);
        let retryable = retryable_task(s, t);
        if retryable && item(ui, crate::tr!("Erneut einreihen"), busy).clicked() {
            self.requeue_task(t);
        }
        if t.status.permits("cancel") && server_supports(s, CANCEL_INTENT_CAPABILITY) {
            let state_path = format!("/v1/tickets/{}", t.id);
            let pending = s.draft_resets.iter().any(|r| r.ticket_id == t.id)
                || self.settings.pending.iter().any(|r| r.server == self.server && r.path == state_path);
            if item(ui, crate::tr!("Intent abbrechen"), offline.or(design::pending(pending))).clicked() {
                self.confirm_intent_state(t, TicketState::Cancelled);
            }
        }
        if deletion.is_some() || retryable && task_command(s, t).is_some_and(|c| c.state == CommandState::Failed) {
            let delete = item(ui, crate::tr!("Intent löschen"), busy.or(design::incompatible(deletion.is_none())));
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-task-detail-delete", t.id)), delete.rect));
            if delete.clicked() {
                self.dialog = deletion.map(|mode| mode.confirmation(t));
            }
        }
    }

    pub(crate) fn intent_delete_blocker(&self, id: TicketId) -> Option<&'static str> {
        let path = format!("/v1/tasks/{id}");
        let pending = self.settings.pending.iter().any(|r| r.server == self.server && match r.path.strip_prefix(&path) {
            Some("/retry") => true,
            Some("" | "/intent" | "/inactive") => r.method == "DELETE",
            _ => false,
        });
        design::offline(self.online).or(design::pending(pending))
    }

    fn session_more_menu(&mut self, ui: &mut egui::Ui, index: usize, intent: Option<(&Snapshot, &Ticket)>) -> bool {
        let root = self.tabs[index].root;
        let project = self.tabs[index].project;
        if !self.session_shows_intent_details(index) && crate::project_agents::log_role(self, index).is_none() {
            let older_runs = |ui: &mut egui::Ui, pending: bool| {
                let item = session_menu_item(ui, crate::tr!("Ältere Läufe laden"),
                    pending.then_some(crate::tr!("Wird bereits geladen.")));
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-session-older-runs"), (item.rect, item.enabled())));
                item.clicked()
            };
            if let Some((id, before)) = self.tabs[index].intent.and_then(|id|
                self.intent_context_next.get(&id).map(|&before| (id, before)))
            {
                if older_runs(ui, self.intent_context_pending.contains(&id)) {
                    self.intent_context_pending.insert(id);
                    self.backend.intent_context(id, Some(before));
                }
            } else if let Some(&before) = self.session_context_next.get(&root) {
                if older_runs(ui, self.session_context_loading.contains(&root)) {
                    self.session_context_loading.insert(root);
                    self.backend.session_context(root, Some(before));
                }
            }
        }
        let direct = self.tabs[index].direct_id.and_then(|id|self.snapshot.as_ref()?.directs.iter().find(|d|d.id==id)).cloned();
        let initial = direct.as_ref().filter(|d|d.selection.is_none() && d.state == factory_protocol::directs::DirectState::Open);
        let blocked = design::offline(self.online).or_else(|| if initial.is_some() { None } else {
            design::incompatible(!self.snapshot.as_ref().is_some_and(|s| server_supports(s, factory_protocol::directs::SESSION_OPTIONS_CAPABILITY)))
                .or(direct.as_ref().is_some_and(|d|d.root_command_id.is_none() || d.state != factory_protocol::directs::DirectState::Open)
                    .then_some(crate::tr!("Für diese Ansicht können keine Session-Einstellungen gespeichert werden.")))
        });
        for kind in [crate::directs::OptionKind::Model,crate::directs::OptionKind::Mcps] {
            if session_menu_item(ui,kind.title(),blocked).clicked() {
                self.dialog = Some(Dialog::SessionOptions(crate::directs::OptionsDialog::open(self,index,initial,kind)));
                return true;
            }
        }
        if let Some(direct) = direct {
            crate::directs::follow_up_menu(ui,self,index,&direct);
            if direct.state==factory_protocol::directs::DirectState::Archived {
                if session_menu_item(ui,crate::tr!("Verknüpften Intent öffnen"),design::offline(self.online)).clicked() {
                    self.read(crate::tr!("Verknüpften Intent öffnen"),format!("/v1/directs/{}/result-intent",direct.id));
                }
                if let Some(merger)=direct.current_command_id.filter(|id|self.snapshot.as_ref().is_some_and(|s|
                    s.commands.iter().any(|c|c.id==*id&&c.agent_spec.as_ref().is_some_and(|spec|spec.role==MERGER_ROLE)))) {
                    if session_menu_item(ui,crate::tr!("Merger-Verlauf"),None).clicked() {
                        self.open_question_session(project,merger); return true;
                    }
                }
            }
        }
        if let Some((s, ticket)) = intent {
            if ticket.status != TicketState::Draft {
                let button = session_menu_item(ui, crate::tr!("Verlauf"), None);
                #[cfg(test)]
                ui.data_mut(|data| data.insert_temp(egui::Id::new("test-intent-history-button"), button.rect));
                if button.clicked() { self.view_intent_history(ticket.id); }
            }
            if let Some(target) = task_session_command(s, ticket).filter(|cmd| ticket.status.is_discussion()
                && cmd.session_root() != root && cmd.agent_spec.as_ref().is_some_and(|spec| spec.discussion))
            {
                if session_menu_item(ui, crate::tr!("Aktuelle Diskussion öffnen"), None).clicked() {
                    self.open_question_session(project, target.session_root());
                    return true;
                }
            }
            let path = format!("/v1/tasks/{}/action", ticket.id);
            let pending = self.settings.pending.iter().any(|r| r.server == self.server &&
                (r.path == path || r.path == format!("/v1/tasks/{}/retry", ticket.id)));
            let supported = server_supports(s, INTENT_ACTION_CAPABILITY);
            let base = design::offline(self.online).or(design::incompatible(!supported)).or(design::pending(pending));
            ui.separator();
            if let Some(revision) = self.offline_restart_revisions.get(&ticket.id).copied()
                .filter(|revision| s.tickets.iter().any(|row| row.id == ticket.id && row.revision == *revision))
            {
                let item = session_menu_item(ui, crate::tr!("Auf anderem Runner neu starten …"), design::offline(self.online));
                #[cfg(test)]
                ui.data_mut(|data| data.insert_temp(egui::Id::new("test-session-offline-restart"), item.rect));
                if item.clicked() {
                    self.dialog = Some(Dialog::RestartOfflineIntent { ticket: ticket.id, revision,
                        summary: crate::tr!("Der ursprüngliche Runner ist offline.").into() });
                    return true;
                }
            }
            let problems: Vec<_> = active_intent_problems(s, ticket.project_id)
                .filter(|(_, row)| row.id == ticket.id).collect();
            if problems.is_empty() {
                self.intent_management_actions(ui, s, ticket, true);
            } else {
                self.intent_problems(ui, s, problems);
            }
            for action in [IntentAction::Requeue, IntentAction::Implement, IntentAction::Validate, IntentAction::Merge] {
                // Use the dedicated discussion handoff to preserve discussion history.
                if action == IntentAction::Implement && ticket.status.is_discussion()
                    && server_supports(s, DISCUSSION_CAPABILITY) { continue; }
                let blocked = base.or_else(|| intent_action_blocker(s, ticket, action));
                let item = session_menu_item(ui, &format!("{} …", intent_action_label(action)), blocked);
                #[cfg(test)]
                ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-session-intent-action", action as u8)),
                    (item.rect, item.enabled())));
                if item.clicked() {
                    let help = match action {
                        IntentAction::Requeue => crate::tr!("Der Intent wird erneut dem Orchestrator vorgelegt. Bisherige Sessions und Arbeitsstände bleiben erhalten."),
                        IntentAction::Implement => crate::tr!("Der Implementer erhält einen neuen Auftrag mit Vorrang, ohne erneute Orchestrierung. Bisherige Arbeitsstände bleiben erhalten; Runner und Projektvorgaben gelten weiterhin."),
                        IntentAction::Validate => crate::tr!("Der Reviewer prüft den gespeicherten Arbeitsstand erneut. Ein früheres Review wird dafür nicht übernommen."),
                        IntentAction::Merge => crate::tr!("Deine Bestätigung ersetzt die Reviewer-Freigabe für diesen Git-Snapshot. Der Merger übernimmt ihn in den Zielbranch, sobald die Git-Prüfungen erfolgreich sind."),
                        IntentAction::Accept => unreachable!("acceptance is a header action"),
                    };
                    let title = if action != IntentAction::Merge || ticket.key.is_empty() {
                        intent_action_label(action).to_owned()
                    } else {
                        format!("{} · {}", intent_action_label(action), ticket.key)
                    };
                    self.dialog = Some(Dialog::form(&title,
                        &format!("{}\n{help}", design::elide(&task_intent_text(ticket).split_whitespace().collect::<Vec<_>>().join(" "), 80)),
                        "POST", path.clone(), json!(RunIntentAction {
                            request_id: RequestId::new(), expected_revision: ticket.revision, action,
                        })));
                }
            }
        }
        let manual = self.snapshot.as_ref().is_some_and(|s| s.manual_sessions.contains(&root));
        let discussion = manual.then(|| self.discussion_ticket(root)).flatten();
        let legacy = !self.snapshot.as_ref().is_some_and(|s| server_supports(s, SESSION_CHAT_CAPABILITY));
        let takeover = legacy && !manual && self.snapshot.as_ref().is_some_and(|s| can_take_over_session(s, project, root));
        let handoff = self.snapshot.as_ref().is_some_and(|s| can_offer_handoff(s, root));
        if let Some(ticket) = discussion {
            if intent.is_some() { ui.separator(); }
            self.discussion_menu_actions(ui, root, ticket);
        } else if takeover || manual || handoff {
            if intent.is_some() { ui.separator(); }
            self.manual_session_action(ui, root, manual || handoff);
        }
        false
    }

    fn session_prompt_state(&self, project: ProjectId, root: CommandId, prompt_blocked: bool) -> SessionPromptState {
        let manual = self.snapshot.as_ref().is_some_and(|s| s.manual_sessions.contains(&root));
        let chat = self.snapshot.as_ref().is_some_and(|s| server_supports(s, SESSION_CHAT_CAPABILITY)
            && (manual || can_take_over_session(s, project, root)));
        let discussion = manual.then(|| self.discussion_ticket(root)).flatten();
        let reopen = self.completed_prompt_ticket(root);
        let reopening = self.tabs.iter().any(|tab| tab.root == root && tab.discussion_after.is_some());
        let native_queue = self.native_prompt_queue(root);
        let finishing_factory_turn = !chat && manual && !native_queue && self.snapshot.as_ref().is_some_and(|s| s.commands.iter().any(|c|
            c.session_root() == root && matches!(c.state, CommandState::Pending | CommandState::Accepted)
                && c.agent_spec.as_ref().is_some_and(|spec| !spec.manual_turn && !spec.discussion)));
        // Keep drafts accessible while the Factory turn finishes. Questions
        // retain their dedicated answer editor instead of a competing composer.
        let show_composer = reopen.is_some() || reopening || chat || manual && !prompt_blocked;
        let send_blocked = if reopening {
            Some(crate::tr!("Warte, bis die Diskussion gestartet ist."))
        } else if prompt_blocked {
            Some(crate::tr!("Beantworte zuerst die offene Frage in dieser Session."))
        } else if let Some((ticket, implementation)) = reopen {
            let (action, capability) = if implementation { ("implementation-prompt", IMPLEMENTATION_PROMPT_CAPABILITY) }
                else { ("discussion-prompt", DISCUSSION_PROMPT_CAPABILITY) };
            design::incompatible(!self.snapshot.as_ref().is_some_and(|s| server_supports(s, capability)))
                .or(design::pending(self.settings.pending.iter().any(|r| r.server == self.server
                    && r.path == format!("/v1/tasks/{ticket}/{action}"))))
        } else if native_queue || chat && discussion.is_none() {
            self.session_chat_blocker(root)
        } else {
            (!self.manual_session_idle(root)).then_some(crate::tr!("In dieser Session läuft noch ein Auftrag."))
        };
        let state_blocked = self.snapshot.as_ref().and_then(|s| {
            let intent = self.tabs.iter().find(|tab| tab.root == root).and_then(|tab| tab.intent);
            s.tickets.iter().find(|t| intent == Some(t.id) ||
                t.execution_command.is_some_and(|id| s.commands.iter().any(|c| c.id == id && c.session_root() == root)))
        }).and_then(|t| {
            if t.status.blocks_implementation_prompt() {
                Some(crate::tr!("Während Review oder Integration kann der Implementer keine Prompts annehmen."))
            } else if reopen.is_none() && !t.status.permits("prompt") && !t.status.permits("manual")
                && !t.status.permits("answer") {
                Some(crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."))
            } else { None }
        });
        SessionPromptState { show_composer, send_blocked: send_blocked.or(state_blocked), finishing_factory_turn }
    }

    pub(crate) fn session_execution_details(&self, execution: Option<&RunnerCommand>,
        selection: Option<&factory_protocol::directs::DirectSelection>, project: ProjectId) -> String {
        let catalog = self.models.factory.value.as_ref().map_or(&[][..], |settings| settings.accesses.as_slice());
        let model = execution.and_then(|c| c.agent_spec.as_ref())
            .and_then(|spec| crate::overview::card_model_label(&spec.profile, catalog))
            .or_else(|| selection.and_then(|selection| {
                selection.model.as_ref().or_else(|| crate::model_settings::effective_implementer(self, project))
                    .or_else(|| self.models.factory.value.as_ref().and_then(|settings| settings.default_model.as_ref()))
                    .map(|model| crate::model_settings::label(catalog, model))
                    .or_else(|| self.snapshot.as_ref()?.projects.iter().find(|p| p.id == project)
                        .and_then(|p| crate::overview::card_model_label(&p.profile, catalog)))
            }));
        let runner = execution.map(|c| c.runner_id).or_else(|| selection.map(|selection| selection.runner_id))
            .and_then(|id| self.snapshot.as_ref()?.runners.iter().find(|r| r.id == id));
        let actor=if execution.is_some_and(|c|c.runner_id.to_string()==FACTORY_EXECUTOR_ID) {Some("Factory".into())}
            else {runner.map(|r|r.name.clone())};
        model.into_iter().chain(actor).collect::<Vec<_>>().join(" · ")
    }

    fn session_working<'a>(&self, index: usize, active_questions: impl IntoIterator<Item = &'a Question>) -> bool {
        let tab = &self.tabs[index];
        let Some(s) = self.snapshot.as_ref() else { return false; };
        let selected = tab.selected_execution;
        let mut answer_pending = false;
        for q in active_questions {
            if selected.is_some_and(|id| q.command_id != id) { continue; }
            let pending = self.question_answer_pending(q) || q.state == QuestionState::AnswerQueued;
            if needs_answer(q) && !question_under_automation(q) && !pending { return false; }
            answer_pending |= pending;
        }
        if self.session_prompt_pending(index) || tab.discussion_after.is_some() { return true; }
        if tab.direct_id.and_then(|id| s.directs.iter().find(|d| d.id == id)).is_some_and(|d|
            d.root_command_id.is_none() && d.current_command_id.is_some() && !d.preparation_failed) {
            return true;
        }
        if s.session_closures.iter().any(|closure| closure.root_command_id == tab.root) { return false; }
        let Some(command) = s.deferred_manual_turns.iter().rev().chain(s.commands.iter().rev()).find(|c|
            c.kind == CommandKind::RunAgent && c.session_root() == tab.root && selected.is_none_or(|id| c.id == id))
        else {
            return selected.is_none() && tab.direct_id.and_then(|id| s.directs.iter().find(|d| d.id == id))
                .is_some_and(|direct| self.direct_current_activity(s, direct, Some(index)).working);
        };
        if s.runtime_terminations.iter().any(|t| t.command_id == command.id && t.state == TerminationState::Stopped) {
            return false;
        }
        if selected.is_none() {
            if let Some(direct) = tab.direct_id.and_then(|id| s.directs.iter().find(|d| d.id == id)) {
                return answer_pending || self.direct_current_activity(s, direct, Some(index)).working;
            }
        }
        match command.state {
            CommandState::Pending => return true,
            CommandState::Accepted => {}
            _ => return false,
        }
        let phase = command.agent_progress.as_ref().map(|p| p.phase);
        match phase {
            Some(AgentPhase::Succeeded | AgentPhase::Failed | AgentPhase::Interrupted) => return false,
            Some(AgentPhase::Finalizing) => return true,
            // Until the first question record arrives, WaitingInput is all we know.
            Some(AgentPhase::WaitingInput) => return answer_pending,
            _ => {}
        }
        if answer_pending { return true; }
        !self.session_turn_has_ended(index, command, selected.is_none())
    }

    fn session_turn_has_ended(&self, index: usize, command: &RunnerCommand, current: bool) -> bool {
        let tab = &self.tabs[index];
        if tab.statuses.get(&command.id).is_some_and(|status| status.final_scan_complete) { return true; }
        // A native follow-up may be accepted while the same command still shows
        // the previous turn's terminal archive event.
        let queued_followup = current && self.queued_session_prompts
            .range((command.session_root(), 0)..=(command.session_root(), u64::MAX)).any(|(_, (_, execution, prompt))| {
                *execution == Some(command.id) && prompt.native_message_id.as_ref()
                    .is_some_and(|id| !tab.message_positions.contains_key(id))
            });
        !queued_followup && tab.archives.get(&command.id).is_some_and(|entries| conversation::current_turn_ended(entries,Some(&tab.message_positions)))
    }

    fn session_content(&mut self, ui: &mut egui::Ui, index: usize) {
        let context_root = self.tabs[index].root;
        if self.session_context_loading.contains(&context_root)
            && !self.session_context_loaded.contains(&context_root) {
            conversation::loading_spinner(ui, ui.max_rect());
            return;
        }
        if !self.session_context_loaded.contains(&context_root) {
            if let Some(error) = self.session_context_errors.get(&context_root) {
                ui.colored_label(RED, error);
                if design::button(ui, egui::Button::new(crate::tr!("Erneut versuchen")), design::offline(self.online)).clicked() {
                    self.session_context_loading.insert(context_root);
                    self.backend.session_context(context_root, None);
                }
                return;
            }
        }
        let integrator = self.tabs[index].intent.filter(|_| self.tabs[index].showing_intent_integrator(self.snapshot.as_deref()));
        let integration_without_run = integrator.is_some() && self.tabs[index].phase_log == Some("integrator");
        let root = self.tabs[index].root;
        let project = self.tabs[index].project;
        let direct_id = self.tabs[index].direct_id;
        let direct = direct_id.and_then(|id|
            self.snapshot.as_ref()?.directs.iter().find(|d| d.id == id)).cloned();
        let active_questions = self.snapshot.as_ref().map(|s| s.questions.iter().filter(|q|
            question_blocks_prompt(q) && self.tabs[index].has_question(s, q)
                && !s.tickets.iter().any(|ticket| Some(ticket.id) == self.tabs[index].intent && intent_clarification(q, ticket))
        ).map(|q| self.tabs[index].question_details.get(&q.id)
            .filter(|full| full.update_seq == q.update_seq && full.state == q.state)
            .unwrap_or(q).clone()).collect::<Vec<_>>()).unwrap_or_default();
        // The single composer answers one question at a time; don't let a queued
        // answer prevent the user from answering the next open question.
        let composer_question = active_questions.iter()
            .filter(|q| crate::dialogs::session_question_fields(q).is_some())
            .min_by_key(|q| (!needs_answer(q), q.id));
        let prompt_blocked = !active_questions.is_empty() || self.snapshot.as_ref().is_some_and(|s|
            s.tickets.iter().find(|t| Some(t.id) == self.tabs[index].intent)
                .is_some_and(|t| s.questions.iter().any(|q| intent_clarification(q, t))));
        let awaiting_session = self.tabs[index].awaiting_session && integrator.is_none();
        let implementation_wait=self.tabs[index].implementation_after.is_some() && integrator.is_none();
        let waiting_intent = self.tabs[index].intent.filter(|_| awaiting_session||implementation_wait).and_then(|id| {
            let s = self.snapshot.as_deref()?;
            Some((s, self.ticket_for_view(s, id)?))
        });
        let target_started=implementation_wait&&waiting_intent.is_some_and(|(s,ticket)|
            ticket.execution_command.and_then(|id|s.commands.iter().find(|c|c.id==id))
                .is_some_and(|c|c.kind==CommandKind::RunAgent&&c.state==CommandState::Accepted));
        let implementation_followup = self.waiting_for_implementation_followup(index);
        let transition_note=if implementation_followup {
            crate::tr!("Folgeprompt eingereiht. Warte auf die Implementer-Session …")
        } else if target_started {
            crate::tr!("Der Implementierungsverlauf wird geladen. Die Diskussion bleibt sichtbar.")
        } else {crate::tr!("Die Umsetzung wird vorbereitet. Der Diskussionsverlauf bleibt sichtbar.")};
        let followup_status = waiting_intent.filter(|(_, ticket)|
            implementation_followup && ticket.status != TicketState::ImplementationQueued).map(|(s, ticket)| {
            let note = (!ticket.routing_note.is_empty() && ticket.routing_note != "Folgeprompt zur Umsetzung eingereiht.")
                .then(|| ticket.routing_note.clone());
            (task_status(s, ticket), note)
        });
        let starting = self.online && waiting_intent.is_some_and(|(s, ticket)| {
            // After a discussion handoff, task_status can still see the completed
            // discussion as the most recent command until a new one is assigned.
            let implementation_queued = self.tabs[index].implementation_after.is_some()
                && ticket.status == TicketState::ImplementationQueued && ticket.execution_command.is_none()
                && !s.scheduler_policies.iter().any(|p| p.project_id == project && !p.enabled)
                && s.runners.iter().any(|r| r.connection == ConnectionState::Online);
            matches!(ticket.status.lifecycle(), TicketState::Backlog | TicketState::Ready | TicketState::InProgress | TicketState::ReworkQueued)
                && ticket.status != TicketState::Draft && !s.projects.iter().any(|p| p.id == project && p.paused)
                && task_command(s, ticket).is_none_or(|c| !runner_offline_for_command(s, c))
                && (implementation_queued || target_started || [crate::tr!("Eingereiht"), crate::tr!("Wird vorbereitet"), crate::tr!("Wartet auf Start"),
                        crate::tr!("Orchestrator prüft"), crate::tr!("Wird gestartet")].contains(&task_status(s, ticket)))
        });
        let initial_prompt = waiting_intent.filter(|_|awaiting_session).map(|(_, ticket)| conversation::SubmittedPrompt::from_inputs(
            task_intent_source(ticket), &ticket.images, &ticket.files));
        let SessionPromptState { show_composer, send_blocked, finishing_factory_turn } =
            self.session_prompt_state(project, root, prompt_blocked);
        // Keep the draft visible but read-only when the session cannot accept prompts.
        let send_blocked = send_blocked.or(implementation_wait.then_some(transition_note))
            .or_else(|| (!show_composer).then_some(
            crate::tr!("Diese Session kann nicht fortgesetzt werden. Starte den Intent über „Jetzt implementieren“ neu.")))
            .or_else(||self.discussion_ticket(root).and_then(|ticket|design::pending(
                self.settings.pending.iter().any(|r|r.server==self.server
                    && r.path==format!("/v1/tasks/{ticket}/discussion")))));
        if finishing_factory_turn && composer_question.is_none() {
            ui.colored_label(MUTED, crate::tr!("Der laufende Factory-Prompt wird noch abgeschlossen."));
        }
        let selected = self.tabs[index].selected_execution;
        let (execution, published) = self.snapshot.as_ref().map_or((None, false), |s| {
            let execution = viewed_execution(s, root, selected);
            (execution, selected.is_none() && execution.is_some_and(|c| execution_was_published(s, c)))
        });
        let outcome = execution.and_then(|command| {
            if integration_without_run { return None; }
            let delivery = self.snapshot.as_deref().and_then(|s| s.tickets.iter()
                .filter_map(|t| t.execution_command)
                .filter_map(|id| s.commands.iter().find(|c| c.id == id))
                .find(|c| c.id != command.id && command_publication_blocked(c)
                    && publication_session_source(s, c).is_some_and(|source| source.id == command.id)));
            let shown = delivery.unwrap_or(command);
            let detail = self.tabs[index].execution_details.get(&shown.id);
            let indexed = self.snapshot.as_ref().is_some_and(|s|
                server_supports(s, factory_protocol::desktop_reads::CAPABILITY));
            // Metadata previews are never an assistant answer. Until details
            // arrive, the native archive alone is authoritative.
            if indexed && detail.is_none() { return None; }
            let shown = detail.unwrap_or(shown);
            let tab=&self.tabs[index];
            let archived = tab.archives.iter().filter(|(id,_)|tab.archive_in_phase(self.snapshot.as_deref(),**id))
                .flat_map(|(_,entries)|entries).cloned().collect::<Vec<_>>();
            conversation::execution_outcome(shown, &archived, published).map(|outcome|(shown.id,outcome))
        });
        let integration_run = integrator.filter(|_| !integration_without_run).and_then(|intent|
            execution.or_else(||self.tabs[index].phase_commands.get(&selected.unwrap_or(root)))
                .filter(|run| matches!(intent_run_stage(run),"Git Merge" | "Integrator"))
                .map(|run|(intent,run.state,intent_run_stage(run)=="Git Merge")));
        let intent_integration = integrator.and_then(|intent|self.intent_integrations.get(&intent).cloned());
        let integration_result = integrator.and_then(|intent| {
            let state = self.snapshot.as_deref().and_then(|s| self.ticket_for_view(s, intent)).map(|t| t.status);
            crate::project_merger_view::intent_result(state, intent_integration.as_deref())
        });
        let mut footer = crate::dialogs::SessionPromptFooter::default();
        let discussion_decision=self.discussion_ticket(root).filter(|id| integrator.is_none() &&
            self.snapshot.as_ref().is_some_and(|s| s.tickets.iter().any(|t|
                t.id == *id && crate::model::discussion_turn_needs_decision(t)
                    && selected.is_none_or(|selected| t.execution_command == Some(selected)))));
        if let Some(ticket)=discussion_decision {
            let has_draft=self.session_prompts.get(&root).is_some_and(|p|
                !p.draft.prompt.trim().is_empty() || !p.draft.images.is_empty() || !p.draft.files.is_empty());
            footer.discussion=Some((root,self.discussion_blocker(root,ticket).or(
                has_draft.then_some(crate::tr!("Sende deinen Entwurf zuerst oder leere das Eingabefeld.")))));
        }
        let starting_execution = waiting_intent.and_then(|(s, ticket)| {
            let id = ticket.execution_command?;
            s.commands.iter().find(|c| c.id == id)
        });
        footer.details = self.session_execution_details(execution.or(starting_execution), direct.as_ref().and_then(|d| d.selection.as_ref()), project);
        if direct_id.is_some() {
            let status = self.direct_tab_status(index);
            footer.status = status.label.map(|label| (label, status.color));
        } else if let Some((snapshot, ticket)) = self.snapshot.as_deref().and_then(|snapshot|
            self.tabs[index].intent.and_then(|id| snapshot.tickets.iter().find(|t| t.id == id)).map(|t| (snapshot, t))) {
            if self.online && (execution.or(starting_execution)).is_some_and(|c| Some(c.id) == ticket.execution_command) {
                footer.status = implementation_startup_label(snapshot, ticket).map(|label| (label.into(), BLUE));
            }
        }
        // A second layout pass must not replay interaction with the question or composer.
        let passive_frame = ui.input(|input| !input.pointer.any_down()
            && input.smooth_scroll_delta == egui::Vec2::ZERO
            && input.events.iter().all(|e| matches!(e, egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_))));
        let merger_tab=self.tabs[index].merger;
        let show_handoff = !merger_tab && integrator.is_none() && discussion_decision.is_none()
            && !self.session_prompt_pending(index)
            && self.snapshot.as_ref().is_some_and(|s| s.manual_sessions.contains(&root))
            && self.manual_session_idle(root) && self.manual_session_blocker(root, true).is_none();
        let factory_agent = if merger_tab || integrator.is_some() { Some("Integrator") } else {
            execution.or_else(|| self.tabs[index].phase_commands.get(&selected.unwrap_or(root)))
                .and_then(|command| command.agent_spec.as_ref())
                .and_then(|spec| factory_core::factory_agent_name(&spec.role))
        };
        let panel_id = ui.make_persistent_id(("session-prompt", root));
        footer.interrupt_hint = crate::session_interrupt::hint(ui.ctx());
        let footer_height = crate::dialogs::SessionPromptFooter::ROW_HEIGHT + conversation::SURFACE_INSET.sum().y + 8.0;
        let previous_height = egui::containers::panel::PanelState::load(ui.ctx(), panel_id)
            .map_or(footer_height, |state| state.rect.height());
        let _panel = egui::TopBottomPanel::bottom(panel_id)
                .default_height(footer_height)
                .show_separator_line(false)
                .frame(egui::Frame::new().inner_margin(egui::Margin { bottom: 8, ..egui::Margin::ZERO }))
                .show_inside(ui, |ui| {
                      let direct_queue = direct.as_ref().is_some_and(|d| self.snapshot.as_deref().is_some_and(|s|
                          crate::directs::durable_prompt_queue(s, d)));
                      let mut answering = composer_question.is_some();
                      if let Some(question) = composer_question.filter(|_| direct_queue) {
                          let mode = panel_id.with((question.id, "queue-while-answering"));
                          answering = !ui.ctx().data(|d| d.get_temp::<bool>(mode).unwrap_or_default());
                          let label = if answering { crate::tr!("Prompt schreiben") } else { crate::tr!("Zur Frage") };
                          if design::button(ui, egui::Button::new(label), None).clicked() {
                              answering = !answering;
                              ui.ctx().data_mut(|d| d.insert_temp(mode, !answering));
                          }
                      }
                      let direct_prompt = direct.as_ref().and_then(|direct| {
                           crate::directs::tab_controls(ui, self, index, direct,
                               if direct_queue { answering } else { prompt_blocked }, &mut footer)
                      });
                        let submitted = if let Some(question) = composer_question.filter(|_| answering) {
                           ui.push_id(root, |ui| crate::dialogs::session_question_prompt(ui, self, root, question, &mut footer));
                           direct_prompt
                       } else if let Some(agent) = factory_agent {
                          if !merger_tab {
                            egui::Frame::new().fill(design::HOVER_FILL)
                               .inner_margin(egui::Margin::symmetric(13, 11)).show(ui, |ui| {
                                   ui.set_width(ui.available_width());
                                   ui.colored_label(MUTED, crate::tr!("Der {} ist ein Factory-Agent und kann nicht direkt gesteuert werden.", agent));
                                });
                           }
                           direct_prompt
                       } else if awaiting_session && !show_composer {
                         let blocked = design::offline(self.online)
                             .unwrap_or(crate::tr!("Senden ist erst nach dem Start der OpenCode-Session möglich."));
                          ui.push_id(root, |ui| crate::dialogs::waiting_session_prompt(ui, root, &mut footer, blocked));
                          direct_prompt
                      } else if direct_id.is_none() {
                        let mut composer = self.session_prompts.remove(&root)
                            .unwrap_or_else(|| crate::dialogs::TaskDialog::session(self, project, root));
                        let submitted = ui.push_id(root, |ui| composer.show_session_prompt(ui, self, send_blocked, &mut footer)).inner;
                        self.session_prompts.insert(root, composer);
                        submitted
                    } else { direct_prompt };
                      if !merger_tab {footer.ensure_visible(ui);}
                      if show_handoff && submitted.is_none() {
                          self.manual_session_link(ui, root);
                      }
                    submitted
                });
        let new_prompt = _panel.inner;
        if let Some(action)=footer.discussion_action.take() {
            if let Some(ticket)=discussion_decision.filter(|ticket|
                self.discussion_blocker(root,*ticket).is_none() && self.session_prompts.get(&root).is_none_or(|p|
                    p.draft.prompt.trim().is_empty() && p.draft.images.is_empty() && p.draft.files.is_empty())) {
                let label=if matches!(action,DiscussionAction::Implement) {crate::tr!("Umsetzen")}
                    else {crate::tr!("Abschließen")};
                self.set_discussion_exit(root,ticket,label,action);
            }
        }
        if (previous_height - _panel.response.rect.height()).abs() > 0.5 {
            if passive_frame { ui.ctx().request_discard("keep the OpenCode composer anchored to the bottom"); }
            if !ui.ctx().will_discard() { ui.ctx().request_repaint(); }
        }
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-session-prompt-panel", root)), _panel.response.rect));
        let working = if direct_id.is_some() {
            self.direct_tab_status(index).working || self.online && (self.session_prompt_pending(index)
                || active_questions.iter().any(|q| self.question_answer_pending(q)))
        } else {
            starting || self.session_working(index, &active_questions)
                || self.tabs[index].merger && self.tabs[index].merger_prompt_request.is_some()
        };
        let jump_to_end = std::mem::take(&mut self.tabs[index].scroll_to_end);
        let history_prepended = std::mem::take(&mut self.tabs[index].history_prepended);
        let tab = &self.tabs[index];
        if implementation_wait {
            if let Some((status, note)) = followup_status {
                ui.colored_label(MUTED, status);
                if let Some(note) = note { ui.colored_label(MUTED, note); }
            } else {
                ui.colored_label(MUTED, transition_note);
            }
        }
        let follow = tab.follow && !awaiting_session;
        let show_versions = tab.show_versions;
        let archive_loading = tab.loading.values().any(|(_, mode)| *mode == crate::backend::ArchiveRead::Latest);
        let archive_ready = tab.archives.keys().any(|id| tab.archive_in_phase(self.snapshot.as_deref(), *id))
            || tab.cursors.keys().any(|id| tab.archive_in_phase(self.snapshot.as_deref(), *id));
        let archive_failed = !tab.archive_errors.is_empty();
        let loading_older = tab.loading_older();
        let older = self.snapshot.as_ref().and_then(|s| tab.older_archive(s));
        let older_blocked = design::offline(self.online);
        let engineer_tab=direct.as_ref().is_some_and(|d|d.release_agent);
        let transcript_cache_id = ui.make_persistent_id(("prepared-transcript", root));
        let mut transcript_cache = ui.data_mut(|data|
            data.remove_temp::<conversation::TranscriptCache>(transcript_cache_id)).unwrap_or_default();
        let prepare_rows = || {
        let mut entries = conversation::ordered_messages(tab.archives.iter()
            .filter(|(id,_)|tab.archive_in_phase(self.snapshot.as_deref(),**id))
            .flat_map(|(id, values)| values.iter().map(move |entry| (*id, entry.clone()))),
            tab.show_versions, Some(&tab.message_positions));
        if !tab.show_versions {
            conversation::fold_turn_outcomes(&mut entries);
            conversation::fold_publication_into_footer(&mut entries, self.snapshot.as_deref());
            if let Some(snapshot) = self.snapshot.as_deref().filter(|_| integrator.is_none()) {
                conversation::restore_manual_prompt_history(&mut entries, snapshot, root);
            }
        }
        if let Some((command, ticket)) = self.snapshot.as_ref().and_then(|s| {
            let command = viewed_execution(s, root, tab.selected_execution)?;
            let ticket = s.tickets.iter().find(|t| t.execution_command == Some(command.id)
                || tab.intent == Some(t.id))?;
            Some((command, ticket))
        }).filter(|(c, _)| integrator.is_none() && c.state == CommandState::Failed
            && c.agent_spec.as_ref().is_none_or(|spec| spec.continuation.is_none())) {
            let id = agent_message_id(command.id);
            if !entries.iter().any(|(cmd, entry)| *cmd == command.id
                && (entry.message["id"] == id || entry.message["type"] == "user" || entry.message["role"] == "user"))
            {
                entries.push(initial_prompt_row(command.id, id, command.created_unix_ms,
                    task_intent_source(ticket), ticket.images.iter().map(|i| i.name.as_str())
                        .chain(ticket.files.iter().map(|f| f.name.as_str()))));
            }
        }
        // Native archive positions define conversation order. Message clocks
        // are only used to insert Factory steps, never to reorder native rows.
        let native_scripts=if (merger_tab || engineer_tab) && !show_versions {conversation::project_script_steps(&entries)} else {Vec::new()};
        let sources = integrator.map(|_| tab.intent_integrator_runs(self.snapshot.as_deref()).iter()
            .map(|run| run.id).collect());
        let mut rows = conversation::transcript_rows_for_sources(entries, self.snapshot.as_deref(), root, None,
            &tab.question_details, sources.as_ref());
        rows.retain(|row| !matches!(row, conversation::TranscriptRow::Question(q) if question_blocks_prompt(q)));
        if merger_tab {
            rows.extend(active_questions.iter().map(|q|conversation::TranscriptRow::Question((*q).clone())));
            let mut steps=crate::project_merger_view::timeline_steps(tab);
            if tab.merger_tasks.is_empty() {
                if let Some(progress)=&tab.merger_integration {steps.push(crate::project_merger_view::TimelineStep::Progress(progress.clone()));}
            }
            rows=conversation::interleave_factory_steps(rows,steps);
        } else if engineer_tab {
            let mut steps=crate::releases::engineer_steps(self,project);
            steps.extend(native_scripts);
            rows=conversation::interleave_factory_steps(rows,steps);
        }
        if integrator.is_some() {
            rows=conversation::interleave_factory_steps(rows,crate::project_merger_view::timeline_steps(tab));
        }
        rows
        };
        // Factory timelines have additional live inputs; native session rows
        // depend only on these immutable sources and presentation metadata.
        let rows = if merger_tab || engineer_tab || integrator.is_some() {
            std::sync::Arc::new(prepare_rows())
        } else {
            let sources = tab.archives.iter()
                .filter(|(id, _)| tab.archive_in_phase(self.snapshot.as_deref(), **id))
                .flat_map(|(id, entries)| entries.iter().map(move |entry| (*id, entry.clone())))
                .collect();
            transcript_cache.prepare(self.snapshot.as_ref(), sources, &tab.message_positions,
                &tab.question_details, (root, selected, tab.intent, tab.show_versions), prepare_rows)
        };
        ui.data_mut(|data| data.insert_temp(transcript_cache_id, transcript_cache));
        let mut submitted = if integrator.is_none() { self.submitted_session_prompts(index) } else { Default::default() };
        // A newly assigned Intent phase can initially contain just the queued
        // follow-up. Start at its text, not at the bottom of its attachments.
        // Resume normal end-following as soon as the phase has transcript rows.
        let show_followup_start = rows.is_empty() && active_questions.is_empty() && new_prompt.is_none()
            && self.tabs[index].intent.is_some_and(|intent| submitted.keys().any(|id|
                self.queued_session_prompts.get(&(root, *id)).is_some_and(|(ticket, execution, _)|
                    *ticket == Some(intent) && execution.is_some())));
        let follow = follow && !show_followup_start;
        let jump_to_end = jump_to_end && !show_followup_start;
        if self.tabs[index].merger {submitted.extend(crate::project_merger_view::pending_entries(self,index));}
        let restored = if submitted.is_empty() && integrator.is_none() {
            self.queued_session_entries(index)
        } else {
            vec![]
        };
        let empty = !awaiting_session && self.online && !prompt_blocked && rows.is_empty() && !working
            && (direct_id.is_none() || direct.as_ref().is_some_and(|d| d.state == factory_protocol::directs::DirectState::Open))
            && outcome.is_none() && submitted.is_empty() && restored.is_empty() && intent_integration.is_none() && integration_result.is_none()
            && integration_run.is_none();
        let history_loading = rows.is_empty() && initial_prompt.is_none() && submitted.is_empty()
            && restored.is_empty() && active_questions.is_empty() && outcome.is_none()
            && integration_result.is_none() && intent_integration.is_none() && !archive_failed
            && (archive_loading || !archive_ready && !awaiting_session
                && !direct.as_ref().is_some_and(|d| d.selection.is_none()));
        let list_key = integrator.map_or_else(|| format!("archive/{root}"), |ticket| format!("intent-integrator/{ticket}"));
        let content_revision = hash_of(rows.iter().map(conversation::TranscriptRow::key).collect::<Vec<_>>());
        let mut list = self.take_list(
            &list_key,
            content_revision,
        );
        // A solid scrollbar animates the available width and makes the virtual
        // list remeasure and restore its scroll position on successive frames.
        // Keep the scrollbar in the transcript's existing right inset instead.
        let scrollbar = &mut ui.style_mut().spacing.scroll;
        scrollbar.floating = true;
        scrollbar.floating_allocated_width = 0.0;
        scrollbar.floating_width = scrollbar.bar_width;
        scrollbar.dormant_handle_opacity = scrollbar.active_handle_opacity;
        let selection_id = ui.make_persistent_id(("session-transcript-selection", root, selected, show_versions));
        let mut selection = conversation::TranscriptSelection::load(ui, selection_id);
        let selecting = selection.is_some() && ui.input(|i| i.pointer.primary_down());
        let activity_layout_id = selection_id.with("activity-layout");
        let activity_layout = ui.data_mut(|d| d.remove_temp::<bool>(activity_layout_id)).unwrap_or_default();
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("session-archive", root, integrator))
            .scroll_source(egui::scroll_area::ScrollSource {
                drag:false,mouse_wheel:!history_prepended,..Default::default()
            })
            // egui applies the stored offset even on a disabled scroll axis.
            .horizontal_scroll_offset(0.0)
            .auto_shrink([false, false])
            .animated(!history_prepended && !jump_to_end && !selecting && !activity_layout)
            .stick_to_bottom(follow && !selecting);
        let display_rows = conversation::display_rows_with_execution(&rows, show_versions, self.snapshot.as_deref());
        let anchor_id = ui.make_persistent_id(("session-history-anchor", root));
        let layout_revision = content_revision;
        let layout_changed = ui.data_mut(|data| {
            let previous = data.get_temp::<u64>(anchor_id.with("layout-revision"));
            data.insert_temp(anchor_id.with("layout-revision"), layout_revision);
            previous.is_some_and(|previous| previous != layout_revision)
        });
        let prior_anchor = if (history_prepended || layout_changed && !follow && passive_frame) && !jump_to_end && !activity_layout {
            ui.data(|data| data.get_temp::<Option<(egui::Id, f32)>>(anchor_id)).flatten()
        } else { None };
        let scroll = if prior_anchor.is_some() { scroll.animated(false) } else { scroll };
        let mut next_anchor = None;
        #[cfg(test)]
        let mut row_positions = Vec::new();
        let mut load_older = false;
        let mut toggled_activity = false;
        let mut selection_delta = 0.0;
        let scroll = scroll.show_viewport(ui, |ui, viewport| {
            let visible = viewport.translate(ui.max_rect().min.to_vec2()).intersect(ui.clip_rect());
            let offset = viewport.top();
            let (retained, delta) = conversation::TranscriptSelection::update(&mut selection, ui, visible, offset);
            selection_delta = delta;
            conversation::transcript_surface(ui, visible, retained, |ui| {
            if loading_older || older.is_some() {
                load_older = conversation::older_history_control(ui, loading_older,
                    older_blocked);
            }
            if merger_tab {
                if self.snapshot.as_ref().is_some_and(|s| server_supports(s,factory_protocol::project_sync::FACTORY_MERGER_CAPABILITY)
                    && !server_supports(s,factory_protocol::project_sync::MERGER_TIMELINE_CAPABILITY)) {
                    ui.colored_label(MUTED,crate::tr!("Factory aktualisieren, um Integrationsschritte im Verlauf zu sehen."));
                }
                crate::project_merger_view::page_controls(ui,self,index);
            }
            if let Some(anchor) = prior_anchor {
                conversation::restore_history_anchor(ui, self, &display_rows, show_versions, visible.top(), anchor);
            }
            if let Some(prompt) = &initial_prompt {
                prompt.show(ui, self, conversation::PENDING_PROMPT_MARKER);
                let height = conversation::line_height(ui);
                ui.add_space(height);
            }
            if merger_tab || integrator.is_some() {
                toggled_activity|=crate::project_merger_view::show_tasks(ui,self,index,&rows);
            } else {
            list.list.ui_custom_layout(ui, display_rows.len(), |ui, index| {
                let top = ui.next_widget_position().y;
                #[cfg(test)]
                if let conversation::DisplayRow::Original(conversation::TranscriptRow::Message(_, entry)) = &display_rows[index] {
                    if let Some(text) = entry.message["text"].as_str() {
                        if top >= visible.top() && top < visible.bottom() {
                            row_positions.push((text.to_owned(), top));
                        }
                    }
                }
                toggled_activity |= conversation::show_display_row(ui, self, &display_rows[index], show_versions, false);
                let height = conversation::line_height(ui);
                ui.add_space(height);
                if next_anchor.is_none() && ui.next_widget_position().y > visible.top() && top < visible.bottom() {
                    next_anchor = Some(conversation::history_row_anchor(ui, &display_rows[index], show_versions, top, visible));
                }
                1
            });
            }
            let has_tail = outcome.is_some() || !submitted.is_empty() || !restored.is_empty();
            // `execution_outcome` already requires a terminal execution. A
            // later queued prompt may animate the composer, but cannot hide
            // the preceding completed reply while its archive is arriving.
            let outcome = outcome.filter(|_| !prompt_blocked);
            // A result belongs AFTER its own provisional input, but BEFORE
            // later inputs. Snapshot and archive responses can arrive in either
            // order; never use arrival order as conversation chronology.
            let answered=outcome.as_ref().map(|(command,_)|*command);
            let preceding=submitted.iter().filter_map(|(id,(prompt,_))|
                (answered.is_some() && prompt.execution==answered).then_some(*id)).collect::<Vec<_>>();
            for id in preceding {
                let (prompt,color)=submitted.remove(&id).unwrap();
                let height=conversation::line_height(ui);
                ui.add_space(height);
                let response=ui.push_id(("submitted-prompt",id),|ui|prompt.show(ui,self,color)).inner;
                if Some(id)==new_prompt {response.scroll_to_me(Some(egui::Align::BOTTOM));}
            }
            if let Some((_,outcome)) = outcome {
                outcome.show(ui, self);
            }
            for (id, (prompt, color)) in submitted {
                let height = conversation::line_height(ui);
                ui.add_space(height);
                let response = ui.push_id(("submitted-prompt", id), |ui| prompt.show(ui, self, color)).inner;
                if Some(id) == new_prompt { response.scroll_to_me(Some(egui::Align::BOTTOM)); }
            }
            for (prompt, color) in restored {
                let height = conversation::line_height(ui);
                ui.add_space(height);
                prompt.show(ui, self, color);
            }
            for question in active_questions.iter().filter(|_|!merger_tab) {
                let height = conversation::line_height(ui);
                ui.add_space(height);
                ui.push_id(("active-question", question.id), |ui| {
                    if let Some(intent) = factory_protocol::directs::DirectIntent::from_permission(&question.external)
                        .filter(|_| needs_answer(question)) {
                        crate::directs::intent_approval(ui, self, question, &intent);
                    } else {
                        let composer = composer_question.map(|active| (root, (active.id != question.id)
                            .then_some(crate::tr!("Beantworte zuerst die andere offene Rückfrage."))));
                        conversation::question_with_composer(ui, question, Some(self), composer);
                    }
                });
            }
            let created = self.snapshot.as_ref().map(|s| s.questions.iter()
                .filter(|q| q.external.kind == QuestionKind::Permission && self.tabs[index].has_question(s, q))
                .filter_map(|q| factory_protocol::directs::DirectIntent::saved_result(&q.external))
                .collect::<Vec<_>>()).unwrap_or_default();
            for (ticket, draft) in created {
                crate::directs::saved_intent_link(ui, self, ticket, draft);
            }
            // Virtual rows already end with a blank line. The content after them
            // needs the same clearance, inside the scroll area so it follows the end.
            if has_tail || prompt_blocked {
                let height = conversation::line_height(ui);
                ui.add_space(height);
            }
            if new_prompt.is_some() || jump_to_end {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
            }
            });
            if selection.is_none() {
                selection = conversation::TranscriptSelection::start(ui, visible, offset);
            }
            if selection_delta != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, -selection_delta));
            }
            viewport.top()
        });
        if !merger_tab {footer.paint(working);}
        // Status lives inside the empty viewport without reserving layout space.
        // Background polls must not move the transcript or change its height.
        // After a failure the toast reports the retry. Don't flash the initial
        // loading indicator on and off on each automatic retry.
        let direct_loading = direct_id.is_some() && direct.is_none();
        if direct_loading || history_loading || (empty && !archive_failed) {
            if history_loading || direct_loading {
                conversation::loading_spinner(ui, scroll.inner_rect);
            } else {
                let mut status = ui.new_child(egui::UiBuilder::new()
                    .max_rect(scroll.inner_rect.shrink(12.0)));
                status.set_clip_rect(ui.clip_rect().intersect(scroll.inner_rect));
                if let Some(direct) = direct.as_ref().filter(|d| d.selection.is_none() && d.state == factory_protocol::directs::DirectState::Open) {
                    crate::directs::show_initial_choices(&mut status, self, index, direct);
                } else if factory_agent.is_some() || !archive_ready {
                    if archive_ready {
                        status.centered_and_justified(|ui| { ui.colored_label(MUTED, crate::tr!("Noch keine Einträge.")); });
                    } else {
                        conversation::loading_spinner(&status, scroll.inner_rect);
                    }
                } else {
                    status.centered_and_justified(|ui| { ui.colored_label(MUTED, crate::tr!("Starte mit prompten ...")); });
                }
            }
        }
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-opencode-scroll"), (scroll.id, scroll.inner_rect)));
        if toggled_activity {
            // Let the expanded group reveal its own end instead of following the transcript tail.
            self.tabs[index].follow = false;
            ui.data_mut(|d| d.insert_temp(activity_layout_id, true));
            list.list.reset();
        }
        if selection_delta != 0.0 && (scroll.state.offset.y - scroll.inner).abs() > 0.0 {
            self.tabs[index].follow = false;
            ui.ctx().request_repaint();
        }
        if history_prepended || toggled_activity || jump_to_end { selection = None; }
        ui.data_mut(|d| d.insert_temp(selection_id, selection));
        let wheel = ui.input(|input| input.raw_scroll_delta.y);
        let over_transcript = ui.ctx().pointer_hover_pos().is_some_and(|pos| scroll.inner_rect.contains(pos));
        if over_transcript && wheel>0.0 && scroll.state.offset.y<=96.0
            && older.is_some() && older_blocked.is_none() && !loading_older {
            // Read one older page on an actual upward scroll, not a background
            // frame. The existing prepend anchor keeps native rows in place.
            load_older=true;
        }
        if !awaiting_session && !toggled_activity && over_transcript
            && (wheel != 0.0 || ui.input(|input| input.pointer.any_down())) {
            self.tabs[index].follow = scroll.state.offset.y + scroll.inner_rect.height()
                >= scroll.content_size.y - 0.5;
        }
        conversation::settle_transcript_end(ui.ctx(), &scroll, self.tabs[index].follow && follow,
            passive_frame && !history_prepended && !toggled_activity && new_prompt.is_none());
        self.put_list(list_key, list);
        let next_anchor = next_anchor.map(|(key, y)| (key, y - (scroll.state.offset.y - scroll.inner)));
        ui.data_mut(|data| data.insert_temp(anchor_id, next_anchor));
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-opencode-row-positions"), row_positions));
        if load_older {
            self.load_older_archive(index);
        }
        conversation::show_tool_dialog(ui.ctx(), &rows, self.online);
    }

    fn discussion_ready(&self, root: CommandId) -> bool {
        self.manual_session_idle(root) && self.discussion_ticket(root).is_some_and(|id|
            self.snapshot.as_ref().is_some_and(|s| s.tickets.iter().any(|t|
                t.id == id && t.status.permits("implement") && t.status.permits("close"))))
    }

    pub(crate) fn discussion_blocker(&self, root: CommandId, ticket: TicketId) -> Option<&'static str> {
        let path = format!("/v1/tasks/{ticket}/discussion");
        let pending = self.settings.pending.iter().any(|r| r.server == self.server && r.path == path);
        design::offline(self.online).or(design::pending(pending))
            .or_else(|| self.snapshot.as_ref().and_then(|s|
                (!server_supports(s, INTENT_STATE_CAPABILITY)).then_some(
                    crate::tr!("Aktualisiere den Factory-Server für eindeutige Intent-Zustände."))))
            .or_else(|| self.snapshot.as_ref().and_then(|s| s.tickets.iter().find(|t| t.id == ticket))
                .filter(|t| !DiscussionAction::Implement.permitted_by(t.status)
                    || !DiscussionAction::Close.permitted_by(t.status))
                .map(|t| if t.status.permits("answer") {
                    crate::tr!("Beantworte zuerst die offene Frage in dieser Session.")
                } else {
                    crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt.")
                }))
            .or((!self.discussion_ready(root)).then_some(crate::tr!("Warte, bis ein OpenCode-Prompt erfolgreich abgeschlossen ist.")))
            .or_else(|| self.session_prompts.get(&root).filter(|p|
                !p.draft.prompt.trim().is_empty() || !p.draft.images.is_empty() || !p.draft.files.is_empty())
                .map(|_| crate::tr!("Sende deinen Entwurf zuerst oder leere das Eingabefeld.")))
    }

    fn discussion_menu_actions(&mut self, ui: &mut egui::Ui, root: CommandId, ticket: TicketId) {
        let blocked = self.discussion_blocker(root, ticket);
        for (label, action) in [
            (crate::tr!("Umsetzung einreihen"), DiscussionAction::Implement),
            (crate::tr!("Ohne Umsetzung abschließen"), DiscussionAction::Close),
        ] {
            let response = session_menu_item(ui, label, blocked);
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-discussion-action", matches!(action, DiscussionAction::Implement))),
                (response.rect, response.enabled())));
            if response.clicked() {
                self.set_discussion_exit(root, ticket, label, action);
            }
        }
    }

    fn manual_session_blocker(&self, root: CommandId, manual: bool) -> Option<&'static str> {
        let path = format!("/v1/commands/{root}/manual");
        let supported = self.snapshot.as_ref().is_some_and(|s| server_supports(s, MANUAL_SESSION_CAPABILITY));
        let pending = self.settings.pending.iter().any(|r| r.server == self.server && r.path == path);
        let has_snapshot = self.snapshot.as_ref().and_then(|s| s.commands.iter().rev().find(|c| c.session_root() == root))
            .is_some_and(review_handoff_ready);
        let state_blocked = self.snapshot.as_ref().and_then(|s| s.tickets.iter().find(|t|
            t.execution_command.is_some_and(|id| s.commands.iter().any(|c| c.id == id && c.session_root() == root))))
            .filter(|t| !t.status.permits(if manual { "handoff" } else { "manual" }))
            .map(|_| crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."));
        design::offline(self.online).or(design::incompatible(!supported)).or(design::pending(pending))
            .or(state_blocked)
            .or_else(|| self.session_chat_blocker(root))
            .or((manual && !self.manual_session_idle(root)).then_some(crate::tr!("In dieser Session läuft noch ein Auftrag.")))
            .or((manual && !has_snapshot).then_some(crate::tr!("Der Runner hat noch keinen abgeschlossenen Review-Snapshot gespeichert.")))
    }

    fn manual_session_link(&mut self, ui: &mut egui::Ui, root: CommandId) {
        let button = ui.link(egui::RichText::new(crate::tr!("An Factory übergeben")).color(crate::app::PURPLE));
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-manual-session-link", root)), button.rect));
        if button.clicked() && self.manual_session_blocker(root, true).is_none() {
            self.write(crate::tr!("An Factory übergeben"), "POST", format!("/v1/commands/{root}/manual"),
                json!(SetSessionManual { request_id: RequestId::new(), manual: false }));
        }
    }

    fn manual_session_action(&mut self, ui: &mut egui::Ui, root: CommandId, manual: bool) {
        let path = format!("/v1/commands/{root}/manual");
        let label = if manual { crate::tr!("An Factory übergeben") } else { crate::tr!("Session übernehmen") };
        let blocked = self.manual_session_blocker(root, manual);
        let button = session_menu_item(ui, label, blocked);
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-manual-session-action", root)),
            (button.rect, button.enabled())));
        if button.clicked() {
            self.write(label, "POST", path, json!(SetSessionManual { request_id: RequestId::new(), manual: !manual }));
        }
    }

    fn discussion_ticket(&self, root: CommandId) -> Option<TicketId> {
        let s = self.snapshot.as_ref()?;
        if !server_supports(s, DISCUSSION_CAPABILITY) { return None; }
        s.tickets.iter().filter(|ticket| ticket.status.is_discussion() && !ticket.status.completed())
            .find(|ticket| ticket.execution_command.is_some_and(|id| s.commands.iter().any(|c|
                c.id == id && c.session_root() == root && c.agent_spec.as_ref().is_some_and(|spec| spec.discussion))))
            .map(|ticket| ticket.id)
    }

    pub(crate) fn completed_prompt_ticket(&self, root: CommandId) -> Option<(TicketId, bool)> {
        let s = self.snapshot.as_ref()?;
        let tab = self.tabs.iter().find(|tab| tab.root == root);
        let intent = tab.and_then(|tab| tab.intent);
        s.tickets.iter().filter(|t| intent.is_none_or(|id| t.id == id)).find_map(|ticket| {
            if ticket.status == TicketState::DiscussionClosed && (intent == Some(ticket.id)
                || task_session_command(s, ticket).is_some_and(|c| c.session_root() == root)) {
                return Some((ticket.id, false));
            }
            let shown = viewed_execution(s, root, tab.and_then(|tab| tab.selected_execution))?;
            (ticket.status.permits("implementation_prompt") && is_implementer(shown)
                && shown.agent_spec.as_ref().is_some_and(|spec| !spec.discussion && !spec.read_only)
                && (intent == Some(ticket.id) || intent_runs(s, ticket).iter().any(|c| c.id == shown.id)
                    || task_session_command(s, ticket).is_some_and(|c| c.session_root() == root)))
                .then_some((ticket.id, true))
        })
    }

    pub(crate) fn queued_session_entries(&self, index: usize) -> Vec<(conversation::SubmittedPrompt, egui::Color32)> {
        let tab = &self.tabs[index];
        let root = tab.root;
        let archived: std::collections::BTreeSet<_> = tab.archives.values().flatten()
            .filter_map(|entry| entry.message["id"].as_str()).collect();
        let mut rows = BTreeMap::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut add_ticket = |request, ticket: &Ticket| {
            if ticket.requested_session != Some(root) || ticket.status == TicketState::Draft || !seen.insert(request) {
                return;
            }
            let id = ticket.execution_command.map(agent_message_id).unwrap_or_else(|| format!("queued/{request}"));
            if !archived.contains(id.as_str()) {
                let failed = ticket.status == TicketState::Cancelled || ticket.execution_command.is_some_and(|id|
                    self.snapshot.as_ref().is_some_and(|s| s.commands.iter().any(|c| c.id == id && c.state == CommandState::Failed)));
                rows.insert(request, (conversation::SubmittedPrompt::from_inputs(ticket.prompt.as_deref().unwrap_or_default(), &ticket.images, &ticket.files),
                    if failed { RED } else { conversation::PENDING_PROMPT_MARKER }));
            }
        };
        if let Some(snapshot) = &self.snapshot {
            for ticket in &snapshot.tickets {
                if let Some(request) = ticket.session_prompt_request {
                    add_ticket(request, ticket);
                }
            }
        }
        for (&request, ticket) in &self.confirmed_session_prompts {
            add_ticket(request, ticket);
        }
        let path = format!("/v1/commands/{root}/prompt");
        for pending in &self.settings.pending {
            if pending.server != self.server || pending.path != path { continue; }
            let Ok(request) = serde_json::from_value::<RequestId>(pending.body["request_id"].clone()) else { continue; };
            if seen.insert(request) {
                if let Some(prompt) = conversation::SubmittedPrompt::from_request(&pending.body) {
                    rows.insert(request, (prompt, conversation::PENDING_PROMPT_MARKER));
                }
            }
        }
        let mut result = rows.into_values().collect::<Vec<_>>();
        if let Some(snapshot) = &self.snapshot {
            for cmd in snapshot.commands.iter().filter(|cmd| cmd.session_root() == root
                && matches!(cmd.state, CommandState::Pending | CommandState::Accepted)) {
                let Some(spec) = cmd.agent_spec.as_ref().filter(|spec| spec.manual_turn
                    || (tab.direct_id.is_some() && factory_protocol::directs::is_manual_role(&spec.role))) else { continue; };
                let id = agent_message_id(cmd.id);
                if !archived.contains(id.as_str()) {
                    let marker = if tab.direct_id.is_some() && (crate::directs::prompt_received(cmd)
                        || tab.direct_id.and_then(|id| snapshot.directs.iter().find(|d| d.id == id))
                            .is_some_and(|d| d.current_command_id == Some(cmd.id))
                            && crate::tab_activity::session(self, index) == Some(factory_protocol::desktop_reads::TabSessionStatus::Working)) { BLUE }
                        else { conversation::PENDING_PROMPT_MARKER };
                    result.push((conversation::SubmittedPrompt::from_agent(spec), marker));
                }
            }
        }
        result
    }
    fn confirm_close_session(&mut self, c: &RunnerCommand, w: &Workstream) {
        self.dialog = Some(Dialog::form(crate::tr!("Session schließen"), crate::tr!("Eine geschlossene Session steht nicht mehr für neue Folgeaufgaben zur Verfügung. Vorher laufende Arbeit und Fragen prüfen."), "POST", format!("/v1/commands/{}/closure", c.id), json!(CloseSession { request_id: RequestId::new(), expected_stream_revision: w.revision, reason: String::new() })));
    }

    pub(super) fn command_menu(&mut self, ui: &mut egui::Ui, c: &RunnerCommand) {
        let Some(s) = self.snapshot.clone() else {
            return;
        };
        let Some(w) = s.streams.iter().find(|w| w.id == c.stream_id) else {
            return;
        };
        if c.kind == CommandKind::RunAgent && ui.button(crate::tr!("Vollständiges Sessionarchiv exportieren …")).clicked() {
            let commands = s.commands.iter().filter(|command| command.kind == CommandKind::RunAgent
                && command.session_root() == c.session_root()).map(|command|command.id).collect();
            self.backend.export_archive(commands);
            ui.close();
        }
        if c.runner_id.to_string()==FACTORY_EXECUTOR_ID {return;}
        for (label, operation) in [
            (crate::tr!("Modell-/Provider-Bereitschaft prüfen …"), "readiness"),
            (crate::tr!("Repository-Refs abrufen …"), "fetch"),
            (crate::tr!("Geprüftes Ergebnis veröffentlichen …"), "publish"),
        ] {
            if ui.button(label).clicked() {
                let remote = s
                    .runners
                    .iter()
                    .find(|r| r.id == c.runner_id)
                    .is_some_and(|r| r.location == RunnerLocation::Server);
                let profile = c
                    .agent_spec
                    .as_ref()
                    .map(|a| a.profile.clone())
                    .unwrap_or_else(|| {
                        self.project()
                            .map_or_else(ExecutionProfile::default, |p| p.profile.clone())
                    });
                self.dialog = Some(Dialog::form(label, crate::tr!("Nichtinteraktiver Runner-Helfer. Transport ausdrücklich wählen; SSH erfordert das lokale Runnerprofil. Journal-/Konfigurationspfade gelten auf dem ausführenden Host. Es wird keine OpenCode-TUI gestartet."), "RUNNER_HELPER", format!("runner-helper/{}/{}", c.runner_id, c.id), json!({"request_id":RequestId::new(),"operation":operation,"transport":if remote {"ssh"} else {"local"},"runner_id":c.runner_id,"command_id":c.id,"server":self.server,"journal":"","opencode_registration":"","hosting_config":"","token_file":"","provider_id":profile.provider_id,"model_id":profile.model_id})));
                ui.close();
            }
        }
        for (label, kind) in [
            (
                crate::tr!("Arbeitsbereich vorbereiten …"),
                CommandKind::PrepareWorkspace,
            ),
            (crate::tr!("OpenCode-Bereitschaft prüfen …"), CommandKind::CheckOpenCode),
        ] {
            if ui.button(label).clicked() {
                self.dialog = Some(Dialog::form(label, crate::tr!("Neuen technischen Auftrag an den zugeordneten Runner senden. Bestehende Aufträge werden nicht dupliziert."), "POST", format!("/v1/streams/{}/commands", w.id), json!(EnqueueCommand { request_id: RequestId::new(), expected_revision: w.revision, kind, prompt: None })));
                ui.close();
            }
        }
        if let Some(control) = s.controls.iter().find(|v| v.stream_id == w.id) {
            if let Some(proof) = &control.proof {
                if ui
                    .button(crate::tr!("Angeforderte Container-Steuerung erneut versuchen …"))
                    .clicked()
                {
                    self.dialog = Some(Dialog::form(crate::tr!("Container-Steuerung abgleichen"), crate::tr!("Den angeforderten Schritt für denselben Container erneut versuchen und danach seinen Zustand lesen; keine andere Ausführung starten."), "POST", format!("/v1/streams/{}/control/retry", w.id), json!(RetryControl { request_id: RequestId::new(), expected_revision: w.revision, previous_request: control.request_id, expected_proof: proof.clone(), reason: String::new() })));
                    ui.close();
                }
            }
        }
        if ui.button(crate::tr!("Arbeitsbereich-Metadaten")).clicked() {
            self.read(
                crate::tr!("Arbeitsbereiche"),
                format!("/v1/desktop/sessions/{}/context", c.session_root()),
            );
            ui.close();
        }
        for (label, action) in [
            (crate::tr!("Arbeitsbereich pausieren …"), ControlAction::Pause),
            (crate::tr!("Arbeitsbereich fortsetzen …"), ControlAction::Resume),
        ] {
            if ui.button(label).clicked() {
                self.dialog = Some(Dialog::form(label, crate::tr!("Pause und Fortsetzung sind asynchron. Ein unbestätigter Stopp ist kein Nachweis gestoppter Hintergrundprozesse."), "POST", format!("/v1/streams/{}/control", w.id), json!(SetControl { request_id: RequestId::new(), expected_revision: w.revision, action })));
                ui.close();
            }
        }
        if ui.button(crate::tr!("Session schließen …")).clicked() {
            self.confirm_close_session(c, w);
            ui.close();
        }
        if ui.button(crate::tr!("Compaction anfordern …")).clicked() {
            self.dialog = Some(Dialog::form(crate::tr!("Session komprimieren"), crate::tr!("Die vorhandene Sessionpflege verwenden; Verlauf bleibt im Factory-Archiv zugänglich."), "POST", format!("/v1/commands/{}/compaction", c.id), json!(RequestCompaction { request_id: RequestId::new(), expected_stream_revision: w.revision, reason: String::new() })));
            ui.close();
        }
        if ui.button(crate::tr!("Checkpoint erstellen …")).clicked() {
            self.dialog = Some(Dialog::form(
                crate::tr!("Checkpoint erstellen"),
                crate::tr!("Der Runner erstellt einen Git-Snapshot nach den vorhandenen Sicherheitsprüfungen."),
                "POST",
                format!("/v1/streams/{}/commands", w.id),
                json!(EnqueueCommand {
                    request_id: RequestId::new(),
                    expected_revision: w.revision,
                    kind: CommandKind::Checkpoint,
                    prompt: None
                }),
            ));
            ui.close();
        }
        if ui.button(crate::tr!("Ergebnis-Review …")).clicked() {
            self.dialog = Some(Dialog::form(crate::tr!("Ergebnis prüfen"), crate::tr!("Checkpoint und erwarteten Zielcommit ausdrücklich auswählen. Der Runner muss Review unterstützen."), "POST", format!("/v1/streams/{}/review", w.id), json!(RequestReview { request_id: RequestId::new(), expected_revision: w.revision, checkpoint_command: c.id, expected_target_commit: String::new() })));
            ui.close();
        }
        if ui.button(crate::tr!("Review integrieren …")).clicked() {
            self.dialog = Some(Dialog::form(crate::tr!("Review integrieren"), crate::tr!("Nur einen erfolgreich geprüften Reviewkandidaten integrieren. Git-CAS schützt vor verändertem Zielstand."), "POST", format!("/v1/streams/{}/integrate", w.id), json!(RequestIntegration { request_id: RequestId::new(), expected_revision: w.revision, review_command: c.id })));
            ui.close();
        }
        if ui.button(crate::tr!("Checkpoint an Runner übergeben …")).clicked() {
            self.dialog = Some(Dialog::form(crate::tr!("Arbeitsbereich übergeben"), crate::tr!("Checkpoint und Zielrunner prüfen. Ownership wird revisionsgeschützt übertragen; keine unbestätigte laufende Ausführung übergehen."), "POST", format!("/v1/streams/{}/handoff", w.id), json!(HandoffStream { request_id: RequestId::new(), expected_revision: w.revision, checkpoint_command: c.id, target_runner: c.runner_id, reason: String::new() })));
            ui.close();
        }
        if ui.button(crate::tr!("Supervisor-Einstellungen …")).clicked() {
            if let Some(p) = command_project(&s, c) {
                let mut settings = crate::project_settings::ProjectSettings::new(p);
                settings.selected = crate::project_settings::ProjectSection::Supervisor;
                self.dialog = Some(Dialog::ProjectSettings(Box::new(settings)));
            }
            ui.close();
        }
        if ui.button(crate::tr!("Runtime-/Beendigungszustand")).clicked() {
            self.read(
                crate::tr!("Runtime-Beendigung"),
                format!("/v1/commands/{}/termination", c.id),
            );
            ui.close();
        }
        if ui.button(crate::tr!("Runtime-Identität / gezielt beenden …")).clicked() {
            self.read(
                crate::tr!("Bestätigte Runtime-Identität"),
                format!("/v1/commands/{}/runtime-binding", c.id),
            );
            ui.close();
        }
        if ui.button(crate::tr!("Archivdateien")).clicked() {
            self.read(crate::tr!("Dateiarchiv"), format!("/v1/commands/{}/files", c.id));
            ui.close();
        }
    }
}

#[cfg(test)]
pub(crate) fn project_navigation_badges(
    s: &Snapshot, project: ProjectId, page: Page,
) -> (Vec<(usize, egui::Color32)>, String) {
    project_navigation_badges_with_archive(s, project, page, &Default::default(), &Default::default())
}

fn indexed_navigation_badges(n: &factory_protocol::desktop_reads::NavigationCounts, page: Page)
    -> (Vec<(usize, egui::Color32)>, String)
{
    let rows=match page {
        Page::Tasks=>vec![(n.drafts,MUTED,TaskBucket::Draft.title())],
        Page::ProjectActivity=>vec![(n.working_agents.unwrap_or(n.activity_working),BLUE,crate::tr!("Arbeitende Agenten"))],
        _=>vec![],
    };
    let hint=rows.iter().filter(|(count,_,_)|*count>0)
        .map(|(count,_,title)|format!("{count} × {title}")).collect::<Vec<_>>().join("\n");
    let mut badges=Vec::new();
    for (count,color,_) in rows.into_iter().filter(|(count,_,_)|*count>0) {
        if let Some((n,_))=badges.iter_mut().find(|(_,c)|*c==color) { *n+=count; }
        else { badges.push((count,color)); }
    }
    (badges,hint)
}

#[test]
fn agents_navigation_hides_zero_even_with_waiting_activity() {
    let mut counts = factory_protocol::desktop_reads::NavigationCounts {
        working_agents: Some(0), activity_working: 2, activity_open: 3, ..Default::default()
    };
    assert_eq!(indexed_navigation_badges(&counts, Page::ProjectActivity), (vec![], String::new()));
    counts.working_agents = None; // Older servers only report the previous activity scope.
    assert_eq!(indexed_navigation_badges(&counts, Page::ProjectActivity).0, vec![(2, BLUE)]);
}

fn project_navigation_badges_with_archive(
    s: &Snapshot, project: ProjectId, page: Page,
    manually_archived: &std::collections::BTreeSet<CommandId>,
    archived_intents: &std::collections::BTreeSet<TicketId>,
) -> (Vec<(usize, egui::Color32)>, String) {
    let now = crate::overview::now_ms();
    let mut badges = [GREEN, BLUE, AMBER, crate::app::PURPLE, RED, MUTED].map(|color| (0, color));
    let mut statuses = BTreeMap::new();
    let mut count = |(status, color)| {
        if let Some((n, _)) = badges.iter_mut().find(|(_, badge_color)| *badge_color == color) {
            *n += 1;
        }
        *statuses.entry(status).or_insert(0) += 1;
    };
    match page {
        Page::Tasks => s.tickets.iter()
            .filter(|t| t.project_id == project && !archived_intents.contains(&t.id))
            .filter(|t| task_bucket(s, t) == TaskBucket::Draft)
            .for_each(|_| count((TaskBucket::Draft.title(), MUTED))),
         Page::ProjectActivity | Page::Orchestrator | Page::Supervisor | Page::Reviewer | Page::Memorizer | Page::Merger => {
            sessions_for_page(s, project, page).iter()
                .filter(|c| !session_archived_for_page(s, c, page, now, manually_archived))
                 .map(|c| session_list_pill(s, page, c, None))
                 .filter(|(_, color)| page != Page::ProjectActivity || *color == BLUE)
                .for_each(&mut count);
        }
        _ => {}
    }
    let hint = statuses.into_iter().map(|(status, n)| format!("{n} × {status}"))
        .collect::<Vec<_>>().join("\n");
    (badges.into_iter().filter(|(n, _)| *n > 0).collect(), hint)
}

fn session_query_role(page: Page) -> &'static str {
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
        CommandState::Failed if c.agent_progress.as_ref().is_some_and(|p|p.phase==AgentPhase::Interrupted) =>
            (crate::tr!("Abgebrochen"), MUTED),
        CommandState::Failed => (crate::tr!("Fehlgeschlagen"), MUTED),
        CommandState::Accepted => match c.agent_progress.as_ref().map(|p|p.phase) {
            Some(AgentPhase::Unknown | AgentPhase::Interrupted | AgentPhase::Failed | AgentPhase::WaitingInput) =>
                (crate::tr!("Automatische Wiederherstellung"), AMBER),
            Some(AgentPhase::Starting) => (crate::tr!("Wird gestartet"), BLUE),
            Some(AgentPhase::Finalizing | AgentPhase::Succeeded) => (crate::tr!("Wird abgeschlossen"), BLUE),
            None => (crate::tr!("Wartet auf Runner-Rückmeldung"), AMBER),
            _ => (crate::tr!("In Bearbeitung"), BLUE),
        },
    }
}

fn session_list_pill(s: &Snapshot, page: Page, c: &RunnerCommand, last_task: Option<&Ticket>) -> (&'static str, egui::Color32) {
    let page = if page == Page::Sessions { session_role_page(c) } else { page };
    if matches!(page,Page::ProjectActivity | Page::Orchestrator | Page::Supervisor | Page::Memorizer) {
        return project_activity_pill(c);
    }
    if page == Page::Sessions && !session_closed(s, c) {
        if let Some(ticket) = last_task {
            let status = task_display_status(s, ticket);
            return (status, intent_wait_color(ticket.status, ticket.state_changed_unix_ms));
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
        || (page == Page::Sessions && !session_closed(s, c)
            && (phase == Some(AgentPhase::Failed)
                || c.state == CommandState::Failed && phase != Some(AgentPhase::Interrupted)))
    {
        return (crate::tr!("Fehlgeschlagen"), RED);
    }
    let status = session_row_status(s, c);
    let color = if status == "Working" { BLUE } else { pill_status_color(status) };
    (status, color)
}

fn analysis_gear_angle(ui: &egui::Ui, animate: bool) -> f32 {
    if animate {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        (ui.input(|i| i.time).rem_euclid(2.4) / 2.4) as f32 * std::f32::consts::TAU
    } else { 0.0 }
}

fn intent_status_badge(ui: &mut egui::Ui, snapshot: &Snapshot, ticket: &Ticket, animate: bool) {
    let label = implementation_startup_label(snapshot, ticket).unwrap_or_else(|| task_display_status(snapshot, ticket).into());
    let color=intent_wait_color(ticket.status, ticket.state_changed_unix_ms);
    ui.scope(|ui|design::status_badge(ui,label,color,animate)).response.on_hover_ui(|ui| {
        ui.add(egui::Label::new(egui::RichText::new(crate::model::intent_status_description(snapshot,ticket))
            .color(color)).wrap());
    });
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
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default().as_millis() as u64;
    if state.presentation_status(since, now) == "waiting" { BLUE } else { intent_pill_color(state) }
}

/// Status pills are independent of log levels and native OpenCode content.
pub(crate) fn pill_status_color(status: &str) -> egui::Color32 {
    if let Some(state) = TicketState::ALL.iter().find(|state|
        state.label_de() == status || state.label_en() == status) {
        return intent_pill_color(*state);
    }
    if [crate::tr!("Runner offline"),crate::tr!("Abgebrochen"),crate::tr!("Archiviert"),
        crate::tr!("Entwurf"),crate::tr!("Geschlossen"),crate::tr!("Session geschlossen"),
        crate::tr!("Runtime beendet"),crate::tr!("Projekt pausiert"),crate::tr!("Verteilung pausiert")].contains(&status) { MUTED }
    else if [crate::tr!("Fehlgeschlagen"),crate::tr!("Git Merge fehlgeschlagen"),
        crate::tr!("Blockiert"),crate::tr!("Übernahme blockiert"),crate::tr!("Abgelehnt"),
        crate::tr!("OpenCode-Modell prüfen"),crate::tr!("Runner unterstützt Merger nicht"),
        crate::tr!("Runner unterstützt Git Merge nicht"),
        crate::tr!("Merger-Wiederaufnahme braucht einen neueren Runner")].contains(&status) { RED }
    else if [crate::tr!("Wartend"),crate::tr!("Eingereiht"),crate::tr!("Wartet auf Wiederholung"),
        crate::tr!("Orchestrator wartet"),crate::tr!("Wartet auf Runner"),crate::tr!("Wartet auf Session"),
        crate::tr!("Warten auf Session"),crate::tr!("Wartet auf Start"),crate::tr!("Wartet auf OpenCode"),
        crate::tr!("Antwort gespeichert – wartet auf OpenCode"),crate::tr!("Merger eingereiht"),
        crate::tr!("Git Merge eingereiht"),crate::tr!("Merger wartet auf Runner"),
        crate::tr!("Git Merge wartet auf Runner"),crate::tr!("Warten auf Merger"),
        crate::tr!("Wartet auf Ausführungsumgebung")].contains(&status) { AMBER }
    else if [crate::tr!("Offen"),crate::tr!("Braucht Antwort"),crate::tr!("Wartet auf Eingabe"),crate::tr!("Eingabe nötig"),
        crate::tr!("Antwort erforderlich"),crate::tr!("Unbeantwortet"),crate::tr!("Teilweise beantwortet"),
        crate::tr!("Diskussion: Antwort benötigt"),crate::tr!("Diskussion: Entscheidung benötigt"),
        crate::tr!("Diskussion: Umsetzung einreihen"),crate::tr!("Warten auf Abnahme")].contains(&status) { crate::app::PURPLE }
    else if [crate::tr!("Bereit"),crate::tr!("Fertig"),crate::tr!("Abgeschlossen"),
        crate::tr!("Beantwortet"),crate::tr!("Synchron"),crate::tr!("Verbunden")].contains(&status) { GREEN }
    else { BLUE }
}

pub(crate) fn status_color(status: &str) -> egui::Color32 {
    if [crate::tr!("Braucht Antwort"), crate::tr!("Diskussion: Antwort benötigt"),
        crate::tr!("Diskussion: Entscheidung benötigt"), crate::tr!("Diskussion: Umsetzung einreihen"),
        crate::tr!("Offen"), crate::tr!("Antwort erforderlich"), crate::tr!("Antwort abgelehnt · erneut prüfen"),
        crate::tr!("Eingabe nötig"), crate::tr!("Wartet auf Eingabe"), crate::tr!("Unbeantwortet"), crate::tr!("Teilweise beantwortet"),
        crate::tr!("Warten auf Abnahme")].contains(&status) { return crate::app::PURPLE; }
    if [crate::tr!("Wartend"), crate::tr!("Wartet auf Runner"), crate::tr!("Wartet auf Session"),
        crate::tr!("Wartet auf Start"), crate::tr!("Merger wartet auf Runner"), crate::tr!("Git Merge wartet auf Runner"),
        crate::tr!("Warten auf Session"), crate::tr!("Eingereiht"), crate::tr!("Antwort gespeichert – wartet auf OpenCode"),
        crate::tr!("Merger eingereiht"), crate::tr!("Git Merge eingereiht"), crate::tr!("Warten auf Merger")]
        .contains(&status) { return AMBER; }
    if [crate::tr!("Fehlgeschlagen"), crate::tr!("Git Merge fehlgeschlagen"), crate::tr!("Abgebrochen"), crate::tr!("Übernahme blockiert")].contains(&status) { RED }
    else if [
        crate::tr!("Blockiert"), crate::tr!("Factory prüft den OpenCode-Lauf"),
        crate::tr!("Wartet auf OpenCode"), crate::tr!("OpenCode-Modell prüfen"), crate::tr!("Wartet auf Ausführungsumgebung"),
        crate::tr!("Runner offline"), crate::tr!("Orchestrator · Runner offline"),
        crate::tr!("Unterbrochen"), crate::tr!("Pause angefordert – wartet auf Runner"),
        crate::tr!("Abgelehnt"),
        crate::tr!("Wartet auf Wiederholung"), crate::tr!("Orchestrator wartet"),
        crate::tr!("Merger-Wiederaufnahme braucht einen neueren Runner"),
        crate::tr!("Runner unterstützt Merger nicht"), crate::tr!("Runner unterstützt Git Merge nicht"),
        crate::tr!("Projekt pausiert"), crate::tr!("Verteilung pausiert"),
    ].contains(&status) { AMBER }
    else if [
        crate::tr!("In Bearbeitung"), crate::tr!("Wird gestartet"), crate::tr!("Abgeschlossen"),
        crate::tr!("Fertig"),
    ].contains(&status) { GREEN }
    else if [
        crate::tr!("Wird vorbereitet"), crate::tr!("Orchestrator prüft"), crate::tr!("Wird abgeschlossen"),
        crate::tr!("Wird fortgesetzt"), crate::tr!("In Validierung"), crate::tr!("Review"),
        crate::tr!("Dispatching"), crate::tr!("Initialisiere OpenCode"), crate::tr!("Implementieren"),
        crate::tr!("Mergen"), crate::tr!("Git Merge läuft"),
    ].contains(&status) { BLUE }
    else { MUTED }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LogSource {
    Gui,
    Factory,
    Runner(RunnerId),
}

fn log_export_dialog(ctx: &egui::Context, options: &mut Option<bool>) -> Option<bool> {
    let anonymized = options.as_mut()?;
    let viewport = ctx.content_rect();
    let size = design::dialog_content_size(viewport.size());
    let id = egui::Id::new("log-export");
    let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).constrain_to(viewport.shrink(design::DIALOG_OUTER_GAP)))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(size.x.min(400.0));
            let close = design::dialog_header(ui, crate::tr!("Log exportieren"));
            let body_height = (size.y - ui.min_rect().height() - 82.0).max(24.0);
            egui::ScrollArea::vertical()
                .max_height(body_height)
                .min_scrolled_height(0.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add(egui::Label::new(crate::tr!("Exportiert die geladenen Einträge der aktuellen Auswahl.")).wrap());
                    let _choice = ui.checkbox(anonymized, crate::tr!("Anonymisieren"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let (hint, color) = if *anonymized {
                        (crate::tr!("Nur technische Kategorien, ohne Freitext, Namen, IDs oder Zeitstempel."), MUTED)
                    } else {
                        (crate::tr!("Der unveränderte Export kann sensible Daten enthalten."), AMBER)
                    };
                    let _hint = ui.add(egui::Label::new(RichText::new(hint).color(color)).wrap());
                    #[cfg(test)]
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-log-export-options"), (_choice.rect, _hint.rect)));
                });
            ui.separator();
            let (save, cancel) = design::dialog_footer(ui, |ui| {
                let save = design::accent_button(ui, egui::Button::new(crate::tr!("Speichern …")), None, BLUE.gamma_multiply(0.7));
                let cancel = design::button(ui, egui::Button::new(crate::tr!("Abbrechen")), None);
                (save, cancel)
            });
            #[cfg(test)]
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-log-export-actions"), (save.rect, cancel.rect)));
            (save.clicked(), close.clicked() || cancel.clicked())
        });
    #[cfg(test)]
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-log-export-modal"), modal.response.rect));
    let (save, dismiss) = modal.inner;
    if dismiss || modal.should_close() {
        *options = None;
        None
    } else if save {
        options.take()
    } else {
        None
    }
}

fn log_source_name(runners: &std::collections::BTreeMap<RunnerId, String>, source: LogSource) -> String {
    match source {
        LogSource::Gui => "GUI".into(),
        LogSource::Factory => "Factory".into(),
        LogSource::Runner(id) => format!("Runner · {}", runners.get(&id).cloned().unwrap_or_else(|| id.to_string())),
    }
}

pub(crate) fn log_event_source(event: &FactoryEvent) -> LogSource {
    let payload = &event.payload;
    // Pending/created commands show Factory scheduling, not runner activity.
    if event.kind == "command.updated" && matches!(payload["state"].as_str(), Some("accepted" | "succeeded" | "failed")) {
        if let Some(id) = payload.get("runner_id").and_then(|value| serde_json::from_value(value.clone()).ok()) {
            return LogSource::Runner(id);
        }
    }
    LogSource::Factory
}

pub(crate) fn log_event_message(event: &FactoryEvent) -> String {
    let payload = &event.payload;
    let description = event.kind.as_str();
    let state = payload["state"].as_str();
    let kind = payload["kind"].as_str().filter(|_| event.kind.starts_with("command."));
    let phase = payload["agent_progress"]["phase"].as_str();
    let detail = state.into_iter().chain(kind).chain(phase).collect::<Vec<_>>().join(" · ");
    if detail.is_empty() { format!("{description} · {}", event.aggregate_id) }
    else { format!("{description} · {detail} · {}", event.aggregate_id) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intent_details_never_offer_manual_pause_or_resume_in_either_language() {
        fn text_rect(shape:&egui::Shape,text:&str)->Option<egui::Rect> {
            match shape {
                egui::Shape::Text(shape) if shape.galley.text()==text=>
                    Some(egui::Rect::from_min_size(shape.pos,shape.galley.size())),
                egui::Shape::Vec(shapes)=>shapes.iter().find_map(|shape|text_rect(shape,text)),
                _=>None,
            }
        }
        for language in [crate::i18n::Language::German,crate::i18n::Language::English] {
            for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,900.0)] {
                for state in [TicketState::InProgress,TicketState::ExecutionPaused,TicketState::ValidationPaused] {
                    let mut app=crate::tests::fixture();
                    crate::i18n::set_language(language);
                    let snapshot=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
                    snapshot.questions.clear();
                    snapshot.tickets[0].status=state;
                    let (project,id)=(snapshot.tickets[0].project_id,snapshot.tickets[0].id);
                    app.navigate(Target::IntentProblem(project,id));
                    let ctx=app.backend.context().clone();
                    let frame=ctx.run(egui::RawInput {
                        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                        ..Default::default()
                    },|ctx| {egui::CentralPanel::default().show(ctx,|ui|app.session_tab(ui));});
                    for label in ["Fortsetzen","Pausieren","Resume","Pause"] {
                        assert!(frame.shapes.iter().all(|shape|text_rect(&shape.shape,label).is_none()),
                            "Unexpected {label} at {size:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn intent_details_show_current_failure_or_factory_note() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        let id = snapshot.tickets[0].id;
        let command = snapshot.commands[0].id;
        let reason = "OpenCode: model provider returned HTTP 503";
        let note = "Factory: Runner-Zuordnung für diesen Intent prüfen.";
        let ticket = &mut snapshot.tickets[0];
        ticket.status = TicketState::RecoveryQueued;
        ticket.execution_command = Some(command);
        ticket.routing_note = note.into();
        let run = &mut snapshot.commands[0];
        run.state = CommandState::Failed;
        let mut agent = run.agent_progress.clone().unwrap();
        agent.phase = AgentPhase::Failed;
        agent.summary = reason.into();
        run.result = Some(CommandOutput::Agent { agent });
        app.navigate(Target::IntentProblem(app.settings.project.unwrap(), id));
        assert!(app.active_tab > 0);
        assert_eq!(app.tabs[app.active_tab - 1].phase_log, Some("intent"));
        let ctx = app.backend.context().clone();
        for (execution, expected, other) in [(command, reason, note), (CommandId::new(), note, reason)] {
            std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].execution_command = Some(execution);
            let frame = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.session_tab(ui));
            });
            fn contains(shape: &egui::Shape, text: &str) -> bool {
                match shape {
                    egui::Shape::Text(shape) => shape.galley.text() == text,
                    egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains(shape, text)),
                    _ => false,
                }
            }
            assert!(frame.shapes.iter().any(|shape| contains(&shape.shape, expected)), "missing {expected}");
            assert!(!frame.shapes.iter().any(|shape| contains(&shape.shape, other)), "unexpected {other}");
        }
    }

    #[test]
    fn canonical_action_fences_cover_all_states_and_ignore_prose() {
        for language in [crate::i18n::Language::German, crate::i18n::Language::English] {
            let app = crate::tests::fixture();
            crate::i18n::set_language(language);
            let mut s = (*app.snapshot.unwrap()).clone();
            s.questions.clear();
            s.commands[0].state = CommandState::Succeeded;
            s.commands[0].agent_spec.as_mut().unwrap().defer_publication = true;
            let mut agent = s.commands[0].agent_progress.clone().unwrap();
            agent.phase = AgentPhase::Succeeded;
            agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot ready");
            s.commands[0].result = Some(CommandOutput::Agent { agent });
            for &state in TicketState::ALL {
                s.tickets[0].status = state;
                s.tickets[0].draft = state == TicketState::Draft;
                for action in [IntentAction::Requeue, IntentAction::Implement,
                    IntentAction::Validate, IntentAction::Merge] {
                    let baseline = intent_action_blocker(&s, &s.tickets[0], action);
                    assert_eq!(baseline.is_none(), action.permitted_by(state) && state != TicketState::Draft,
                        "{} {action:?}", state.code());
                    for note in [DISCUSSION_OPEN_NOTE, INTEGRATION_WAITING_NOTE,
                        MERGER_ATTEMPTS_EXHAUSTED_NOTE, "Requirements agreed?", "Approved!"] {
                        s.tickets[0].routing_note = note.into();
                        assert_eq!(intent_action_blocker(&s, &s.tickets[0], action), baseline);
                    }
                }
            }
            s.tickets[0].status = TicketState::ValidationBlocked;
            s.server_capabilities.clear();
            assert_eq!(intent_action_blocker(&s, &s.tickets[0], IntentAction::Merge),
                Some(crate::tr!("Aktualisiere den Factory-Server für eindeutige Intent-Zustände.")));
        }
        crate::i18n::set_language(crate::i18n::Language::German);
    }

    #[test]
    fn log_severity_thresholds_render_labels_and_combine_with_component_filters() {
        use crate::diagnostics::Severity;
        let mut app = crate::tests::fixture();
        let runner = app.snapshot.as_ref().unwrap().runners[0].id;
        app.action_errors.push((100, "gui-error-line\ncontinuation-line".into()));
        app.events = Severity::ALL.into_iter().enumerate().map(|(index, level)| FactoryEvent {
            sequence: index as u64 + 1, kind: "command.updated".into(),
            aggregate_id: format!("severity-fixture-{}", level.label()),
            created_unix_ms: index as u64 + 1,
            payload: json!({"runner_id":runner,"state":"accepted","severity":level.label()}),
        }).collect();
        let ctx = app.backend.context().clone();
        for size in [egui::vec2(760.0, 480.0), egui::vec2(1360.0, 900.0)] {
            for minimum in Severity::ALL {
                app.log_severity = minimum;
                for source in [None, Some(LogSource::Runner(runner)), Some(LogSource::Gui)] {
                    app.log_source = source;
                    let mut text = vec![];
                    for _ in 0..3 {
                        let frame = ctx.run(egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                            ..Default::default()
                        }, |ctx| {egui::CentralPanel::default().show(ctx,|ui|app.log_contents(ui));});
                        text.clear();
                        for shape in frame.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
                    }
                    for level in Severity::ALL {
                        let needle = format!("severity-fixture-{}",level.label());
                        let visible = minimum.includes(level) && source != Some(LogSource::Gui);
                        assert_eq!(text.iter().any(|line|line.contains(&needle)),visible,"{minimum:?}/{source:?}: {text:?}");
                        if visible {
                            assert!(text.iter().any(|line|line.contains(&needle) && line.contains(&format!("[{}]",level.label()))));
                        }
                    }
                    let gui = text.iter().find(|line|line.contains("gui-error-line"));
                    assert_eq!(gui.is_some(),source != Some(LogSource::Runner(runner)));
                    if let Some(gui) = gui {
                        assert_eq!(gui.matches("[ERROR]").count(),2,"Continuation lines retain severity too");
                    }
                    let rect = |name|ctx.data(|data|data.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
                    let source = rect("test-log-source-filter");
                    let severity = rect("test-log-severity-filter");
                    assert!(!source.intersects(severity));
                    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO,size).contains_rect(severity));
                }
            }
        }
    }

    #[test]
    fn gui_log_shows_connection_and_toast_entries_without_a_factory_snapshot() {
        use crate::backend::Event;
        let mut app = crate::tests::fixture();
        app.online = false;
        app.backend.use_manual_snapshots_for_test();
        app.connect("https://factory.example".into(), "x".repeat(32)).unwrap();
        app.backend.emit_for_test(Event::Snapshot(Err("test connection timeout".into())));
        app.receive();
        app.log_source = Some(LogSource::Gui);
        let ctx = app.backend.context().clone();
        let draw = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0))),
            ..Default::default()
        };
        let mut text = vec![];
        for _ in 0..3 {
            let frame = ctx.run(draw(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.log_contents(ui));
            });
            text.clear();
            for shape in frame.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        }
        for (level, message) in [
            ("INFO", "Connecting to the Factory…"),
            ("ERROR", "test connection timeout"),
        ] {
            assert!(text.iter().any(|line| line.contains(&format!("[{level}]  [GUI]")) && line.contains(message)), "{text:?}");
        }
    }

    #[test]
    fn log_export_button_opens_a_compact_dialog_with_a_safe_default_each_time() {
        for size in [egui::vec2(420.0, 360.0), egui::vec2(1200.0, 900.0)] {
            let mut app = crate::tests::fixture();
            let ctx = app.backend.context().clone();
            crate::app::configure_style(&ctx);
            let draw = |app: &mut App, events| {
                ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.log_contents(ui));
                })
            };
            let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
            let click = |rect: egui::Rect| crate::tests::click_events(rect.center());
            for _ in 0..3 {
                let _ = draw(&mut app, vec![]);
            }
            let _ = draw(&mut app, click(rect("test-log-export-open")));
            assert_eq!(app.log_export_options, Some(true), "viewport: {size:?}");
            let _ = draw(&mut app, vec![]);
            let modal = rect("test-log-export-modal");
            assert!(ctx.content_rect().shrink(30.0).contains_rect(modal), "{modal:?}");
            assert!(modal.width() <= 450.0 && modal.height() < 300.0, "{modal:?}");
            let (choice, hint) = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-log-export-options"))).unwrap();
            let (save, cancel) = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-log-export-actions"))).unwrap();
            assert!((12.0..48.0).contains(&(save.top() - hint.bottom())), "{hint:?} {save:?}");
            assert!(save.left() > cancel.right());
            let warning = draw(&mut app, click(choice));
            assert_eq!(app.log_export_options, Some(false));
            let mut text = vec![];
            for shape in warning.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
            assert!(text.iter().any(|label| label == crate::tr!("Der unveränderte Export kann sensible Daten enthalten.")), "{text:?}");
            let _ = draw(&mut app, vec![]);
            let (_, cancel) = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-log-export-actions"))).unwrap();
            let _ = draw(&mut app, click(cancel));
            assert_eq!(app.log_export_options, None);
            let _ = draw(&mut app, vec![]);
            let _ = draw(&mut app, click(rect("test-log-export-open")));
            assert_eq!(app.log_export_options, Some(true));
        }
    }

    #[test]
    fn log_export_dialog_submits_the_selected_mode_only_on_save() {
        for anonymized in [true, false] {
            let ctx = egui::Context::default();
            let mut options = Some(anonymized);
            let mut draw = |events| {
                let mut export = None;
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                    events,
                    ..Default::default()
                }, |ctx| export = log_export_dialog(ctx, &mut options));
                export
            };
            assert_eq!(draw(vec![]), None);
            assert_eq!(draw(vec![]), None);
            let (save, _) = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-log-export-actions"))).unwrap();
            assert_eq!(draw(crate::tests::click_events(save.center())), Some(anonymized));
            assert_eq!(draw(vec![]), None);
        }
    }

    #[test]
    fn log_severity_dropdown_changes_the_threshold_by_click() {
        use crate::diagnostics::Severity;
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let draw = |app:&mut App,events| {
            ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,egui::vec2(900.0,600.0))),events,..Default::default()},
                |ctx| {egui::CentralPanel::default().show(ctx,|ui|app.log_contents(ui));})
        };
        for _ in 0..3 {let _=draw(&mut app,vec![]);}
        let filter=ctx.data(|data|data.get_temp::<egui::Rect>(egui::Id::new("test-log-severity-filter"))).unwrap();
        let _=draw(&mut app,crate::tests::click_events(filter.center()));
        let _=draw(&mut app,vec![]);
        let option=ctx.data(|data|data.get_temp::<egui::Rect>(
            egui::Id::new(("test-log-severity-option",Severity::Warn)))).unwrap();
        let _=draw(&mut app,crate::tests::click_events(option.center()));
        assert_eq!(app.log_severity,Severity::Warn);
    }

    #[test]
    fn lazy_scroll_small_response_pages_do_not_autofetch_the_entire_history() {
        use factory_protocol::desktop_reads::*;
        let mut app=crate::tests::fixture();
        let query=ViewQuery {view:"tasks".into(),bucket:Bucket::Archive,..Default::default()};
        app.backend.set_desktop_scope(query.clone());
        app.backend.desktop_loaded();
        let cursor=PageCursor {sort_key:10,id:TicketId::new().to_string()};
        app.desktop_window=Some((query.clone(),Some(cursor.clone()),None,vec![],None));
        app.desktop_cached_pages=crate::scroll_window::MAX_PAGES;
        app.load_scroll_edge(Some(crate::list_scroll::Edge::FillOlder));
        assert!(app.backend.desktop_query_is_current(&query),"A small viewport buffer is not permission to drain history");
        app.load_scroll_edge(Some(crate::list_scroll::Edge::Older));
        let requested=ViewQuery {before_key:Some(cursor.sort_key),before_id:Some(cursor.id),..query};
        assert!(app.backend.desktop_query_is_current(&requested),"A real scroll gesture can request the next page");
    }

    #[test]
    fn lazy_scroll_archive_virtualizes_and_keeps_its_anchor_when_old_pages_are_evicted() {
        use factory_protocol::desktop_reads::*;
        for size in [egui::vec2(760.0,460.0),egui::vec2(1440.0,900.0)] {
            let mut app=crate::tests::fixture();
            let ctx=app.backend.context().clone();
            let mut snapshot=(**app.snapshot.as_ref().unwrap()).clone();
            let project=app.settings.project.unwrap();
            let mut pages=Vec::new();
            for high in [150,125,100,75] {
                let mut page=crate::scroll_window::tests::page(&snapshot,high);
                for row in &mut page.rows {row.project_id=project;}
                pages.push(page.rows);
            }
            snapshot.server_capabilities.extend([CAPABILITY.into(),SCROLL_CAPABILITY.into()]);
            let query=ViewQuery {view:"tasks".into(),project:Some(project),bucket:Bucket::Archive,..Default::default()};
            app.backend.set_desktop_scope(query.clone());
            app.backend.desktop_loaded();
            let next=PageCursor {sort_key:76,id:pages[2][24].id.to_string()};
            app.desktop_window=Some((query,Some(next),None,vec![],None));
            let replace=|app: &mut App,snapshot: &mut Snapshot,rows: Vec<IntentRow>| {
                snapshot.tickets=rows.iter().map(IntentRow::list_ticket).collect();
                app.desktop_attachments=rows.iter().map(|r|(r.id,0)).collect();
            };
            replace(&mut app,&mut snapshot,pages[..3].concat());
            let draw=|app: &mut App,snapshot: &Snapshot,events| {
                for row in pages.iter().flatten() {
                    ctx.data_mut(|d|d.remove::<egui::Rect>(egui::Id::new(("test-archive-row",row.id))));
                }
                let _=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),events,..Default::default()},|ctx| {
                    egui::CentralPanel::default().show(ctx,|ui|app.scrolling_indexed_archive(ui,snapshot,project));
                });
            };
            draw(&mut app,&snapshot,vec![]);
            let last=pages[2][24].id;
            let rect=|id|ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-archive-row",id))));
            assert!(rect(pages[0][0].id).is_some());
            assert!(rect(last).is_none(),"Only viewport rows are drawn");
            let (scroll_id,mut state,content,viewport)=ctx.data(|d|d.get_temp::<(
                egui::Id,egui::scroll_area::State,egui::Vec2,egui::Rect
            )>(egui::Id::new("test-indexed-archive-scroll")).unwrap());
            state.offset.y=(content.y-viewport.height()).max(0.0);
            state.store(&ctx,scroll_id);
            let events=vec![egui::Event::PointerMoved(size.to_pos2()*0.5),egui::Event::MouseWheel {
                unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.0,-120.0),modifiers:Default::default(),
            }];
            draw(&mut app,&snapshot,events);
            draw(&mut app,&snapshot,vec![]);
            let before=rect(last).expect("Last cached row is visible after scrolling");
            replace(&mut app,&mut snapshot,pages[1..4].concat());
            draw(&mut app,&snapshot,vec![]);
            let after=rect(last).expect("Evicting a page must retain the visible anchor");
            assert!((before.top()-after.top()).abs()<=1.0,"{size:?}: {before:?} -> {after:?}");
            assert_eq!(app.desktop_attachments.len(),75);
        }
    }
    #[test]
    fn excerpts_do_not_split_unicode_and_are_marked() {
        assert_eq!(design::elide("Grüße界", 5), "Grüße…");
        assert_eq!(design::elide("abc", 3), "abc");
    }

    #[test]
    fn archive_rows_stay_virtualized_and_append_without_moving_the_viewport() {
        use crate::intent_archive::tests::row;
        for size in [egui::vec2(760.0, 460.0), egui::vec2(1440.0, 900.0)] {
            let mut app = crate::tests::fixture();
            let project = app.settings.project.unwrap();
            let ctx = app.backend.context().clone();
            let snapshot = app.snapshot.clone().unwrap();
            let summary = IntentArchiveSummary { count: 100, version: 1 };
            app.intent_archive.select(project, "", true, summary, std::time::Instant::now());
            let rows: Vec<_> = (51..=100).rev().map(row).collect();
            let first = rows[0].id;
            let second = rows[1].id;
            let last = rows.last().unwrap().id;
            let cursor = IntentArchiveCursor { created_unix_ms: 51, id: last };
            app.intent_archive.pending = Some(1);
            app.intent_archive.receive(1, Ok(IntentArchivePage { rows, next_before: Some(cursor) }), &Default::default());
            let draw = |app: &mut App, events| {
                let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.paged_intent_archive(ui, &snapshot, project, summary));
                });
            };
            let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-archive-row", id))));
            draw(&mut app, vec![]);
            assert!(rect(first).is_some());
            assert!(rect(last).is_none());
            assert_eq!(rect(first).unwrap().width(), rect(second).unwrap().width());
            let position = size.to_pos2() * 0.5;
            draw(&mut app, vec![egui::Event::PointerMoved(position), egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -9000.0), modifiers: egui::Modifiers::NONE,
            }]);
            for _ in 0..3 { draw(&mut app, vec![]); }
            let before = rect(last).expect("oldest loaded row should now be visible");
            app.intent_archive.pending = Some(2);
            app.intent_archive.receive(2, Ok(IntentArchivePage { rows: (1..=50).rev().map(row).collect(), next_before: None }), &Default::default());
            draw(&mut app, vec![]);
            let after = rect(last).unwrap();
            assert!((before.top() - after.top()).abs() <= 1.0, "{before:?} -> {after:?}");
        }
    }
}
