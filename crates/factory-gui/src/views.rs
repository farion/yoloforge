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
const HEADER_LOGO_HEIGHT: f32 =
    (design::SECTION_TAB_HEIGHT + 2.0 * HEADER_PADDING as f32) * 4.0 / 3.0
    - 2.0 * HEADER_PADDING as f32;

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

pub(crate) fn intent_action_label(action: IntentAction) -> &'static str {
    match action {
        IntentAction::Requeue => crate::tr!("Neu einreihen"),
        IntentAction::Implement => crate::tr!("Jetzt implementieren"),
        IntentAction::Validate => crate::tr!("Jetzt validieren"),
        IntentAction::Merge => crate::tr!("Jetzt mergen"),
        IntentAction::Accept => crate::tr!("Intent abnehmen"),
    }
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

fn overview_filter_tooltip(ui: &egui::Ui, toolbar: egui::Rect, reason: &str) {
    if !ui.rect_contains_pointer(toolbar) {
        return;
    }
    // The project filter is the toolbar's only disabled click control.
    // Use its actual response so this adds no widget and intercepts no input.
    let ctx = ui.ctx();
    let hits = ctx.interaction_snapshot(|snapshot| snapshot.contains_pointer.clone());
    if let Some(response) = hits.into_iter().filter_map(|id| ctx.read_response(id)).find(|r| {
        r.layer_id == ui.layer_id() && !r.enabled() && r.sense.senses_click()
            && toolbar.contains_rect(r.rect)
            && ctx.pointer_hover_pos().is_some_and(|pos| r.interact_rect.contains(pos))
    }) {
        design::disabled_tooltip(response, Some(reason));
    }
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
    request: Option<(u64, bool)>,
    refresh_after: Option<std::time::Instant>,
    keyboard_row: usize,
}

impl App {
    fn subagent_read(&mut self, view: &mut SubagentView, child: bool, path: String) {
        if view.request.is_some() || !self.online { return; }
        let id = self.next_request;
        self.next_request += 1;
        self.in_flight.insert(id);
        self.backend.request(id, "GET".into(), path, serde_json::Value::Null);
        view.request = Some((id, child));
    }

    fn session_subagents(&mut self, ui: &mut egui::Ui, index: usize, height: f32) -> bool {
        let tab = &self.tabs[index];
        let Some(command) = self.snapshot.as_ref().filter(|s| server_supports(s, factory_protocol::subagents::CAPABILITY))
            .and_then(|s| viewed_execution(s, tab.root, tab.selected_execution))
            .filter(|c| c.kind == CommandKind::RunAgent && c.state != CommandState::Pending).map(|c| c.id) else { return false; };
        let owner = (self.server.to_string(), command);
        let mut view = std::mem::take(&mut self.subagents);
        // Keep at most one page per read type, and never apply a response to a different command.
        if let Some((id, child)) = view.request {
            if let Some(result) = self.responses.remove(&id) {
                view.request = None;
                if view.owner.as_ref() == Some(&owner) {
                    match result {
                        Ok(value) if child => view.page = serde_json::from_value(value).ok(),
                        Ok(value) => view.list = serde_json::from_value(value).ok(),
                        Err(_) => self.project_notice(crate::app::ToastKind::Error, Some(self.tabs[index].project),
                            crate::tr!("Subagent-Verlauf konnte nicht geladen werden.")),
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
        if view.request.is_none() && view.list.as_ref().is_none_or(|page| page.count == 0)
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
                            egui::ScrollArea::vertical().id_salt((command, child)).show(ui, |ui| {
                                if page.history.more_newer && ui.button(crate::tr!("Neueste Einträge anzeigen")).clicked() { latest=true; }
                                if let Some(cursor) = page.history.next_before {
                                    if ui.button(crate::tr!("Ältere Einträge laden...")).clicked() { older = Some(cursor); }
                                }
                                let rows = conversation::transcript_rows(page.history.entries.iter().cloned()
                                    .map(|entry| (command, std::sync::Arc::new(entry))).collect(), None, command, None);
                                for row in conversation::display_rows(&rows, false) {
                                    conversation::show_display_row(ui, self, &row, false, true);
                                }
                                for asset in &page.files {
                                    if design::button(ui,egui::Button::new(crate::tr!("Anhang speichern: {}",asset.file.name)),design::offline(self.online)).clicked() {
                                        self.backend.save_subagent_file(asset.root_command_id,asset.file.clone());
                                    }
                                }
                            });
                            if latest { self.subagent_read(&mut view, true, format!("{path}/{child}")); }
                            else if let Some(cursor) = older { self.subagent_read(&mut view, true, format!("{path}/{child}?before={cursor}")); }
                        } else if view.request.is_some() { ui.spinner(); }
                        else if ui.button(crate::tr!("Erneut versuchen")).clicked() {
                            self.subagent_read(&mut view, true, format!("{path}/{child}"));
                        }
                    } else { self.session_body_contents(ui, index, available); }
                });
            });
            if let Some(url) = list_page { self.subagent_read(&mut view, false, url); }
            if let Some(selection) = next.filter(|_| view.request.is_none()) {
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
        crate::project_sync_view::poll_status(self, ctx);
        crate::tab_activity::poll(self, ctx);
        if !self.online {
            self.enter_offline_mode();
            if !self.available_projects().iter().any(|p| Some(p.id) == self.settings.project) {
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
        if matches!(self.page(), Page::Questions | Page::Notifications) && crate::inbox_view::supported(self) {
            // These saved destinations predate the Inbox dialog.
            let active_tab = self.active_tab;
            self.set_page(Page::Tasks);
            self.active_tab = active_tab;
        }
        let snapshot = self.snapshot.clone();
        let projects = self.available_projects().to_vec();
        egui::TopBottomPanel::top("tabs")
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(17, 20, 26))
                    .inner_margin(egui::Margin {
                        bottom: 0,
                        ..egui::Margin::same(HEADER_PADDING)
                    }),
            )
            .show(ctx, |ui| self.header_tabs(ui));
        if self.active_tab == 0 {
            egui::SidePanel::left("sidebar")
                .exact_width(300.0)
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(19, 22, 28))
                        .inner_margin(18),
                )
                .show(ctx, |ui| {
                    let viewport_height = ui.available_height();
                    let _menu = egui::ScrollArea::vertical()
                        .id_salt("sidebar-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = design::MAIN_MENU_ITEM_GAP;
                            let page = self.page();
                            let reveal_selected = ui.ctx().data_mut(|data| {
                                let id = egui::Id::new("sidebar-last-page");
                                let changed = data.get_temp::<Page>(id) != Some(page);
                                data.insert_temp(id, page);
                                changed
                            });
                            ui.colored_label(MUTED, crate::tr!("PROJEKT"));
                            let mut selected_project = self.settings.project;
                            ui.horizontal(|ui| {
                                let width =
                                    (ui.available_width() - 36.0 - ui.spacing().item_spacing.x)
                                        .max(60.0);
                                let _selector = egui::ComboBox::from_id_salt("project-select")
                                    .width(width)
                                    .wrap_mode(egui::TextWrapMode::Truncate)
                                    .selected_text(
                                        self.project().map_or_else(||crate::tr!("Projekt auswählen").into(),|p|
                                            if p.key.is_empty(){p.name.clone()}else{format!("{} · {}",p.key,p.name)}),
                                    )
                                    .show_ui(ui, |ui| {
                                            for project in &projects {
                                                ui.selectable_value(
                                                    &mut selected_project,
                                                    Some(project.id),
                                                    if project.key.is_empty(){project.name.clone()}
                                                    else{format!("{} · {}",project.key,project.name)},
                                                );
                                            }
                                     });
                                _selector.response.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
                                self.set_project(selected_project);
                                let menu = ui
                                    .add_enabled_ui(self.online, |ui| {
                                        ui.spacing_mut().button_padding = egui::vec2(6.0, 6.0);
                                        ui.menu_button(
                                            RichText::new(
                                                egui_phosphor::regular::DOTS_THREE_VERTICAL,
                                            )
                                            .size(20.0),
                                            |ui| self.project_menu(ui),
                                        )
                                    })
                                    .inner
                                    .response;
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
                                        (_selector.response.rect, menu.rect),
                                    )
                                });
                                design::disabled_tooltip(menu, design::offline(self.online))
                                    .on_hover_text(crate::tr!("Projektmenü"));
                            });
                            ui.add_space(8.0);
                            let project_logo = snapshot.as_ref().and_then(|s|
                                s.projects.iter().find(|p| Some(p.id) == self.settings.project))
                                .and_then(|p| p.logo.as_ref());
                            if crate::project_logo::intent_button(ui, project_logo, self.settings.project.is_some()).clicked()
                            {
                                self.new_task();
                            }
                            ui.add_space(10.0);
                              for page in [
                                  Page::Tasks, Page::Questions,
                                  Page::Sessions, Page::Releases, Page::ProjectActivity, Page::Synchronization,
                               ] {
                                   if page==Page::Questions&&crate::inbox_view::supported(self) {continue;}
                                  let release_running = page == Page::Releases && self.online
                                      && self.settings.project.is_some_and(|project| crate::releases::is_running(self, project));
                                  let (badges, hint) = if page == Page::Tasks && !self.online {
                                     let queue = self.settings.offline_tasks.iter().filter(|t|
                                         t.draft.server == self.server && Some(t.draft.project) == self.settings.project).count();
                                      (vec![(queue, BLUE)], crate::tr!("{queue} lokal vorbereitet", queue = queue))
                                  } else if page == Page::Sessions && !self.online {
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
                                      let blocked = design::offline(self.online || page.available_offline());
                                    let row = ui.add_enabled_ui(blocked.is_none(), |ui| {
                                       let selected = self.page() == page;
                                       if page == Page::Sessions {
                                           let row = design::navigation_row_with_badges(ui, Some(page.icon()), page.title(), selected, &[]);
                                           let rect = egui::Rect::from_center_size(
                                               egui::pos2(row.rect.right() - 23.0, row.rect.center().y),
                                               egui::Vec2::splat(design::ICON_BUTTON_SIZE));
                                           let reason = blocked.or(snapshot.as_deref().and_then(|s| crate::directs::create_blocked(self, s)))
                                               .or(self.settings.project.is_none().then_some(crate::tr!("Kein Projekt ausgewählt")));
                                           let add = ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui|
                                                design::navigation_icon_button(ui, egui_phosphor::regular::PLUS, crate::tr!("Neue manuelle Session"), reason)).inner;
                                           if add.clicked() {
                                               if let Some(project) = self.settings.project { crate::directs::create(self, project); }
                                           }
                                           row
                                       } else if page == Page::Synchronization && blocked.is_none() {
                                           crate::project_sync_view::navigation(ui, self, selected)
                                       } else if release_running {
                                           design::navigation_row_with_activity(ui, page.icon(), page.title(), selected,
                                               self.factory_flow.motion, crate::tr!("Release läuft"))
                                       } else {
                                           design::navigation_row_with_badges(ui, Some(page.icon()), page.title(), selected, &badges)
                                       }
                                   }).inner;
                                  let row = design::disabled_tooltip(row, blocked);
                                 let row = if hint.is_empty() { row } else { row.on_hover_text(hint) };
                                  #[cfg(test)]
                                  ui.ctx().data_mut(|d| {
                                      d.insert_temp(egui::Id::new(("test-project-navigation", page)), row.rect);
                                      d.insert_temp(egui::Id::new(("test-project-navigation-badges", page)), badges.clone());
                                  });
                                if reveal_selected && self.page() == page {
                                    row.scroll_to_me(Some(egui::Align::Center));
                                }
                                if row.clicked() {
                                    self.set_page(page);
                                }
                            }
                            ui.add_space(16.0);
                            ui.separator();
                              ui.add_space(10.0);
                              ui.colored_label(MUTED, "FACTORY");
                                let attention = self.online.then(|| {
                                    if snapshot.as_ref().is_some_and(|s| server_supports(s,
                                        factory_protocol::desktop_reads::CAPABILITY)) {
                                        self.navigation_counts.as_ref().and_then(|n| n.overview_attention).map(|state| {
                                            use factory_protocol::desktop_reads::OverviewAttention as A;
                                            use crate::overview::FactoryAttention as B;
                                            match state { A::Completed=>B::Completed, A::Waiting=>B::Waiting,
                                                A::Working=>B::Working, A::Questions=>B::Questions, A::Blocked=>B::Blocked }
                                        })
                                    } else {
                                        snapshot.as_deref().and_then(|s| crate::overview::factory_attention(s, &self.factory_flow, self.settings.project))
                                    }
                                }).flatten();
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-overview-navigation-attention"), attention));
                              for page in [
                                Page::Overview,
                                Page::Notifications,
                                Page::Infrastructure,
                                Page::Diagnostics,
                             ] {
                                   if page==Page::Notifications&&crate::inbox_view::supported(self) {continue;}
                                  let blocked = design::offline(self.online || page.available_offline());
                                  let row = ui.add_enabled_ui(blocked.is_none(), |ui| {
                                     let selected = self.page() == page;
                                       if page == Page::Overview {
                                           match attention {
                                               Some(crate::overview::FactoryAttention::Working) =>
                                                   design::navigation_row_with_activity(ui, page.icon(), page.title(), selected,
                                                       self.factory_flow.motion, crate::tr!("Factory arbeitet")),
                                              Some(crate::overview::FactoryAttention::Blocked) =>
                                                  design::navigation_row_with_status_icon(
                                                      ui, page.icon(), page.title(), selected,
                                                       egui_phosphor::regular::WARNING_CIRCLE, RED,
                                                       crate::tr!("Blockierte oder fehlgeschlagene Intents"),
                                                  ),
                                              Some(crate::overview::FactoryAttention::Waiting) =>
                                                  design::navigation_row_with_status_icon(
                                                      ui, page.icon(), page.title(), selected,
                                                        egui_phosphor::regular::CLOCK, crate::app::PURPLE,
                                                      crate::tr!("Wartende Intents"),
                                                  ),
                                               Some(crate::overview::FactoryAttention::Questions) =>
                                                   design::navigation_row_with_status_icon(
                                                       ui, page.icon(), page.title(), selected,
                                                       egui_phosphor::regular::QUESTION, AMBER,
                                                        crate::tr!("Antwort oder Entscheidung erforderlich"),
                                                   ),
                                               Some(crate::overview::FactoryAttention::Completed) =>
                                                   design::navigation_row_with_status_icon(
                                                       ui, page.icon(), page.title(), selected,
                                                        egui_phosphor::regular::CHECK_CIRCLE, GREEN,
                                                       crate::tr!("Nur erledigte Intents"),
                                                   ),
                                               None => design::navigation_row_with_icon(
                                                  ui, Some(page.icon()), page.title(), selected, None,
                                              ),
                                          }
                                      } else {
                                         let unread = (page == Page::Notifications).then(|| (
                                              usize::try_from(if crate::inbox_view::supported(self) {
                                                  self.inbox.badge.unwrap_or(0)
                                              } else {self.visible_unread_notifications(&self.notification_reads_pending())}).unwrap_or(usize::MAX),
                                              BLUE,
                                         ));
                                         design::navigation_row_with_icon(ui, Some(page.icon()), page.title(), selected, unread)
                                     }
                                 }).inner;
                                 let row = design::disabled_tooltip(row, blocked);
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(
                                        egui::Id::new(("test-factory-navigation", page)),
                                        row.rect,
                                    )
                                });
                                if reveal_selected && self.page() == page {
                                    row.scroll_to_me(Some(egui::Align::Center));
                                }
                                if row.clicked() {
                                    self.set_page(page);
                                }
                            }
                            let version = egui::WidgetText::from(RichText::new(
                                concat!("YoloForge GUI ", env!("CARGO_PKG_VERSION")),
                            ).color(MUTED))
                            .into_galley(ui, None, ui.available_width(), egui::TextStyle::Body);
                            // Round the available space down so egui's layout rounding
                            // can't introduce overflow. With no spare room, scroll the
                            // version together with the menu.
                            let used_height = ui.next_widget_position().y - ui.min_rect().top();
                            let extra = (viewport_height - used_height - version.size().y.round_ui())
                                .floor_ui();
                            if extra > 0.0 {
                                ui.add_space(extra);
                            }
                            let _version = ui.label(version);
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| d.insert_temp(
                                egui::Id::new("test-sidebar-version"), _version.rect,
                            ));
                        });
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("test-sidebar-viewport"), _menu.inner_rect);
                        d.insert_temp(
                            egui::Id::new("test-sidebar-content-height"), _menu.content_size.y,
                        );
                    });
                });
        }
        let session_index = self.active_tab.checked_sub(1).filter(|&index| index < self.tabs.len());
        let header_padding = if session_index.is_some() { 4 } else { 12 };
        egui::TopBottomPanel::top("breadcrumb")
            .show_separator_line(session_index.is_none())
            .frame(
                egui::Frame::new()
                    .fill(if session_index.is_some() {
                        design::SESSION_HEADER_FILL
                    } else {
                        Color32::TRANSPARENT
                    })
                    .inner_margin(egui::Margin {
                        bottom: if session_index.is_some() { 0 } else { header_padding },
                        ..egui::Margin::symmetric(22, header_padding)
                    }),
            )
            .show(ctx, |ui| {
                if let Some(index) = session_index {
                    self.session_header(ui, index, header_padding);
                } else {
                    let project = (!self.page().global()).then(|| self.project()).flatten();
                    let name = project.map_or("Factory", |p| p.name.as_str());
                    ui.label(RichText::new(format!("{name}  ›  {}", self.page().title())).size(20.0));
                }
            });
        {
            use factory_protocol::desktop_reads::{Bucket,ViewQuery};
            self.retain_indexed_contexts();
            let mut query=ViewQuery { project:self.settings.project,navigation_project:self.settings.project,
                independent_sync_status:self.snapshot.as_ref().is_some_and(|snapshot|
                    crate::model::server_supports(snapshot,factory_protocol::project_sync::STATUS_CAPABILITY)),
                overview_project:self.factory_flow.project_filter(self.settings.project),..Default::default() };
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
                    Page::Overview=>"overview",
                    Page::Infrastructure=>"infrastructure",
                    Page::Questions=>"questions",
                    Page::Sessions|Page::ProjectActivity|Page::Orchestrator|Page::Reviewer|
                        Page::Supervisor|Page::Memorizer|Page::Merger=>"sessions",
                    _=>"metadata",
                }.into();
                if matches!(query.view.as_str(),"tasks"|"sessions"|"questions") { query.q=self.query.clone(); }
                if query.view=="tasks" {
                    query.bucket=match self.task_filter { 1=>Bucket::Draft,2=>Bucket::Archive,_=>Bucket::Active };
                }
                if query.view=="sessions" {
                    query.closed=self.sessions_closed;
                    query.archived=self.settings.archived_orchestrator_failures.iter().copied().collect();
                    let role = if self.page() == Page::ProjectActivity {
                        ctx.data(|data| data.get_temp(egui::Id::new(("project-activity-role", &self.server, self.settings.project))))
                            .unwrap_or(Page::ProjectActivity)
                    } else { self.page() };
                    query.role=match role {
                        Page::Sessions=>"directs",Page::ProjectActivity=>"activity",Page::Orchestrator=>"orchestrator",Page::Reviewer=>"reviewer",
                        Page::Supervisor=>"supervisor",Page::Memorizer=>"memorizer",Page::Merger=>"merger",_=>"",
                    }.into();
                }
                if query.view=="questions" {
                    query.closed=self.show_answered;
                    query.inbox=match self.inbox_filter {
                        InboxFilter::All=>"all",InboxFilter::Questions=>"questions",InboxFilter::Problems=>"problems",
                    }.into();
                }
                if query.view=="overview" && !self.factory_flow.project_only { query.project=None; }
            }
            self.backend.set_desktop_scope(query);
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(22, 25, 31))
                    .inner_margin(if session_index.is_some() && self.online { 0 } else { 24 }),
            )
            .show(ctx, |ui| {
                if self.active_tab == 0 && self.page() == Page::Synchronization && self.settings.project.is_some() {
                    crate::project_sync_view::show(ui, self);
                    return;
                }
                if !self.online && self.page() != Page::Diagnostics {
                    crate::offline::show(ui, self);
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
                if self.page() == Page::Overview {
                    let toolbar = egui::Rect::from_min_size(
                        ui.available_rect_before_wrap().min,
                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                    );
                    crate::overview_layout::show(ui, self);
                    if let Some(reason) = design::no_project(self.settings.project.is_none()) {
                        overview_filter_tooltip(ui, toolbar, reason);
                    }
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
                            self.dialog = Some(Dialog::connection(self.server.clone()));
                        }
                    });
                    return;
                }
                if !self.page().global() && self.settings.project.is_none() {
                    ui.heading(crate::tr!("Noch kein Projekt"));
                    ui.label(crate::tr!("Lege ein Projekt an, um Aufgaben zu verwalten."));
                    if ui.button(crate::tr!("Projekt anlegen …")).clicked() {
                        self.project_editor(None);
                    }
                    return;
                }
                match self.page() {
                     Page::Tasks => self.tasks(ui),
                     Page::Releases => {},
                     Page::Synchronization => {},
                    Page::Questions => self.questions(ui),
                    Page::Sessions | Page::ProjectActivity | Page::Orchestrator | Page::Reviewer | Page::Supervisor | Page::Memorizer | Page::Merger => {
                        self.session_list(ui, self.page())
                    }
                    Page::Diagnostics => self.diagnostics(ui),
                    Page::Notifications => self.notifications_view(ui),
                    Page::Settings => {}
                    Page::Overview | Page::Infrastructure => {}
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
            } else if let Some(target) = self.clipboard_image_target() {
                self.backend.load_attachments(target, paths);
                let project = self.session_prompts.values().find(|task| task.id == target).map(|task| task.draft.project);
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
            (crate::tr!("Offline").into(), AMBER)
        }
    }

    fn header_actions(&mut self, ui: &mut egui::Ui, budget: f32) {
        use crate::connection_info::{header_factory, header_personal, header_runners, HeaderItem};
        let gap = ui.spacing().item_spacing.x;
        let show_inbox=crate::inbox_view::supported(self);
        let button_count=if show_inbox {3.0} else {2.0};
        let buttons = button_count * design::ICON_BUTTON_SIZE + (button_count+1.0) * gap;
        let available = (budget - buttons).max(2.0 * HeaderItem::MIN_WIDTH);
        let (status, color) = self.header_connection_status();
        let factory = header_factory(ui, self, &status, color, (available - HeaderItem::MIN_WIDTH).min(320.0));
        let personal = header_personal(ui, self, (available - factory.width()).min(155.0));
        let mut width = buttons + factory.width() + personal.width();
        let runners = header_runners(ui, self);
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
        let about = design::flat_icon_button(
            &mut actions, egui_phosphor::regular::INFO, crate::tr!("About"), None,
        );
        let settings = design::flat_icon_button(
            &mut actions, egui_phosphor::regular::GEAR,
            crate::tr!("Factory-Einstellungen"), design::offline(self.online),
        );
        if show_inbox {
            let inbox=crate::inbox_view::header(self,&mut actions);
            if inbox.clicked() {self.dialog = Some(Dialog::Inbox);}
        }
        let local = actions.push_id("local-copy", |ui| personal.show(ui)).inner;
        let mut runner_clicked = None;
        if show_runners {
            for (id, runner) in runners.iter().rev() {
                let response = actions.push_id(id, |ui| runner.show(ui)).inner;
                if response.clicked() { runner_clicked = Some((*id, runner.tooltip())); }
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-header-runner", *id)), response.rect));
            }
        }
        let connection = actions.push_id("factory", |ui| factory.show(ui)).inner;
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("test-header-about"), about.rect);
            d.insert_temp(egui::Id::new("test-header-settings"), settings.rect);
            d.insert_temp(egui::Id::new("test-header-connect"), connection.rect);
            d.insert_temp(egui::Id::new("test-header-local-copy"), local.rect);
        });
        if about.clicked() {
            self.dialog = Some(Dialog::About);
        } else if settings.clicked() {
            self.dialog = Some(Dialog::FactorySettings);
        } else if connection.clicked() {
            self.dialog = Some(Dialog::ConnectionInfo);
        } else if let Some((id, metadata)) = runner_clicked {
            let runners = self.header_presence.as_ref().map(|presence| &presence.runners)
                .or_else(|| self.snapshot.as_ref().map(|snapshot| &snapshot.runners));
            if let Some(name) = runners.and_then(|runners| runners.iter().find(|r| r.id == id)).map(|r| r.name.clone()) {
                crate::dialogs::RunnerEditor::open(self, id, name, metadata.to_owned());
            }
        } else if local.clicked() {
            if self.online && self.project().is_some() {
                self.set_page(Page::Synchronization);
            } else {
                self.dialog = Some(Dialog::ConnectionInfo);
            }
        }
    }

    fn header_tabs(&mut self, ui: &mut egui::Ui) {
        use egui_phosphor::regular::{CARET_LEFT, CARET_RIGHT};

        const TAB_WIDTH: f32 = 188.0;
        const LOGO_GAP: f32 = 8.0;
        let state_id = ui.id().with("session-tab-strip-state");
        let delta_id = state_id.with("pending-scroll");
        let logo_size = egui::vec2(HEADER_LOGO_HEIGHT * (1540.0 / 558.0), HEADER_LOGO_HEIGHT);
        let tab_count = self.tabs.len();
        // Keep the tab strip below the actions at every width, even when it is empty.
        let tab_row_height = design::SECTION_TAB_HEIGHT.max(design::ICON_BUTTON_SIZE);
        let row_height = (logo_size.y + HEADER_PADDING as f32).max(
            design::ICON_BUTTON_SIZE + ui.spacing().item_spacing.y + tab_row_height,
        );
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), row_height),
            egui::Layout::left_to_right(egui::Align::Max),
            |ui| {
            self.header_actions(ui, ui.available_width() - logo_size.x.ceil() - LOGO_GAP);
            let (logo_id, logo_slot) = ui.allocate_space(egui::vec2(logo_size.x, row_height));
            let logo_rect = egui::Rect::from_min_size(
                egui::pos2(logo_slot.left(), logo_slot.center().y - (logo_size.y + HEADER_PADDING as f32) / 2.0),
                logo_size,
            );
            let logo = ui.interact(logo_rect, logo_id, egui::Sense::click());
            // Keep the tab strip steady while the image loader decodes the PNG.
            egui::Image::from_bytes(
                "bytes://yoloforgelogo.png",
                include_bytes!("../../../yoloforgelogo.png").as_slice(),
            )
            .paint_at(ui, logo_rect);
            logo.widget_info(|| egui::WidgetInfo::labeled(
                egui::WidgetType::Button, true, crate::tr!("Zurück zur Factory"),
            ));
            if logo.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(crate::tr!("Zurück zur Factory")).clicked()
            {
                self.active_tab = 0;
            }
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-header-logo"), logo_rect));
            ui.add_space(LOGO_GAP);

            ui.add_enabled_ui(self.online, |ui| {
            let gap = ui.spacing().item_spacing.x;
            let remaining = ui.available_width();
            let content_width = (tab_count as f32 * (TAB_WIDTH + gap) - gap).max(0.0);
            let overflow = content_width > remaining;
            let viewport_width = (remaining - if overflow {
                2.0 * (design::ICON_BUTTON_SIZE + gap)
            } else { 0.0 }).max(1.0);
            let active_index = self.active_tab.checked_sub(1).filter(|&i| i < self.tabs.len());
            let active_root = active_index.map(|i| self.tabs[i].root);
            let (previous_offset, previous_active, previous_width) = ui.ctx().data_mut(|d| {
                d.get_temp::<(f32, Option<CommandId>, f32)>(state_id).unwrap_or_default()
            });
            let reveal_active = active_root != previous_active || (viewport_width - previous_width).abs() > 1.0;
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
                                 ui.push_id(tab.root, |ui| {
                                     let title = tab.display_title(self.snapshot.as_deref());
                                     let (response, closed) = design::session_tab(
                                          ui, status, &title, self.active_tab == index + 1, TAB_WIDTH, design::offline(self.online),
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
            ui.ctx().data_mut(|d| d.insert_temp(state_id, (scroll.state.offset.x, active_root, viewport_width)));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(
                egui::Id::new("test-header-tab-scroll"),
                (scroll.inner_rect, scroll.content_size.x, scroll.state.offset.x),
            ));
            });
        });
    }

    pub(crate) fn top_tab_status(&self, index: usize) -> design::SessionTabStatus {
        use egui_phosphor::regular::TERMINAL_WINDOW;
        let mut status = self.header_tab_status(index);
        let tab = &self.tabs[index];
        if let Some(working) = crate::tab_activity::working(self, tab.root) {
            if working || self.online && self.session_prompt_pending(index) {
                if !status.working {
                    status = design::SessionTabStatus {
                        label: Some(crate::tr!("In Bearbeitung")), glyph: TERMINAL_WINDOW, color: BLUE, working: true,
                    };
                }
            } else if status.working {
                // The selected view can lag behind the independent observation.
                status = design::SessionTabStatus { label: None, glyph: TERMINAL_WINDOW, color: MUTED, working: false };
            }
        }
        status
    }

    fn header_tab_status(&self, index: usize) -> design::SessionTabStatus {
        use egui_phosphor::regular::{ARROW_RIGHT, CHECK, CLOCK, QUESTION, TERMINAL_WINDOW, WARNING};

        let tab = &self.tabs[index];
        let mut status = design::SessionTabStatus {
            label: None, glyph: TERMINAL_WINDOW, color: MUTED, working: false,
        };
        let Some(s) = self.snapshot.as_deref() else { return status; };
        let execution = viewed_execution(s, tab.root, tab.selected_execution);
        let execution_status = execution.map(|command| session_status(s, command));
        let label = tab.title_intent(s).map(|ticket| task_display_status(s, ticket)).or(execution_status);
        status.label = label;
        status.color = tab.title_intent(s).map_or_else(
            || label.map_or(MUTED, pill_status_color), |ticket| intent_pill_color(ticket.status));
        status.working = self.online && execution.is_some_and(|command| crate::overview::agent_running(s, command))
            && self.session_working(index, s.questions.iter().filter(|q| question_blocks_prompt(q) && tab.has_question(s, q)));
        if let Some(ticket) = tab.title_intent(s) {
            status.working &= ticket.status.pill_status() == "working";
            status.glyph = design::status_icon(status.color);
            return status;
        }
        let question = [crate::tr!("Braucht Antwort"), crate::tr!("Diskussion: Antwort benötigt")];
        status.glyph = if !status.working && (label.is_some_and(|s| question.contains(&s))
            || execution_status.is_some_and(|s| question.contains(&s))) {
            if !label.is_some_and(|s| question.contains(&s)) {
                status.label = execution_status;
            }
            status.color = AMBER;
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
        if let Dialog::Task(task) = &mut dialog {
            task.draft.include_project_knowledge = self.settings.task_include_project_knowledge;
        }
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
        ui.set_width(310.0);
        let create = design::navigation_row(ui, crate::tr!("Neues Projekt …"), false, None);
        if create.clicked() {
            self.project_editor(None);
            ui.close();
        }
        let project = self.project().cloned();
        ui.add_enabled_ui(project.is_some(),|ui| {
        let blocked = design::no_project(project.is_none());
        let settings=design::disabled_tooltip(design::navigation_row(ui,crate::tr!("Projekteinstellungen …"),false,None), blocked);
        let merger=design::disabled_tooltip(design::navigation_row(ui,crate::tr!("Projekt-Merger öffnen"),false,None),
            blocked.or(design::offline(self.online)).or(self.snapshot.as_ref().is_none_or(|s|
                !server_supports(s,factory_protocol::project_sync::TARGETS_CAPABILITY))
                .then_some(crate::tr!("Factory-Server für GUI-eigene lokale Kopien aktualisieren."))));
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
        if merger.clicked() {
            crate::project_merger_view::open(self,p.id);
            ui.close();
        }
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
            query.project!=Some(project) || query.bucket.as_str()!=match self.task_filter {
                1=>"draft",2=>"archive",_=>"active"
            } || query.q!=self.query) {
            ui.spinner();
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
                    .map(|t| (t.id, &t.key, t.revision.0, task_display_status(&s, t), task_tokens(&s, t), retryable_task(&s, t)))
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
                list.list.ui_custom_layout(ui, tasks.len(), |ui, index| {
                    let t = tasks[index];
                    let start=ui.next_widget_position().y;
                    ui.push_id(t.id, |ui| {
                         let (color, border, working) = crate::overview::intent_card_appearance(&s, t);
                         let gear_angle = working.then(|| if intent_analyzing(t) {
                             analysis_gear_angle(ui, self.online && self.factory_flow.motion)
                         } else { 0.0 });
                           let draft = t.status == TicketState::Draft;
                           let editable = t.status.permits("edit")
                               && (draft || s.editable_tasks.contains_key(&t.id));
                           let clickable = if draft { editable && self.online } else { current_intent_run(&s, t).is_some() };
                          let mut disabled_delete = None;
                          let card = design::intent_list_card(ui, border, clickable, |ui| {
                             let prompt = task_intent_source(t);
                             let status = task_display_status(&s, t);
                              let tokens = (t.status != TicketState::Draft)
                                  .then(|| design::token_label(task_tokens(&s, t)));
                             ui.horizontal_top(|ui| {
                                 if !t.key.is_empty() { design::intent_card_pill(ui, &t.key, None, None); }
                                 let status = design::flow_status_text(status);
                                  let pills_width = design::badge_width(ui, status)
                                      + tokens.as_deref().map_or(0.0, |label| design::badge_width(ui, label))
                                     + if gear_angle.is_some() { 15.0 } else { 0.0 };
                                  let action_width = if t.status.permits("accept") {
                                       design::FLOW_PILL_ACTION_SIZE.x + ui.spacing().item_spacing.x
                                  } else { 0.0 };
                                  let width = (ui.available_width() - pills_width - action_width).max(1.0);
                                 let summary = task_intent_text(t);
                                  let _title = design::intent_list_title(ui, &summary, width);
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-row-title", t.id)), _title.rect));
                                 let _pills = ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                     self.intent_accept_button(ui, &s, t);
                                     design::intent_card_pill(ui, status, Some(color), gear_angle);
                                      if let Some(label) = &tokens {
                                          design::intent_card_pill(ui, label, Some(MUTED), None);
                                      }
                                });
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-row-pills", t.id)), _pills.response.rect));
                            });
                             let _preview = design::intent_list_preview(ui, prompt, 3);
                             #[cfg(test)]
                             if let Some(preview) = _preview {
                                 ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-row-prompt", t.id)), preview.rect));
                             }
                                  let retryable = retryable_task(&s, t);
                                  let cancellable = t.status.permits("cancel")
                                      && server_supports(&s, CANCEL_INTENT_CAPABILITY);
                                  let full_delete = s.server_capabilities.iter().any(|cap| cap == DELETE_TASK_CAPABILITY);
                                  let inactive_delete = s.server_capabilities.iter().any(|cap| cap == DELETE_INACTIVE_TASK_CAPABILITY);
                                  let deletable = if full_delete {
                                      true
                                  } else if inactive_delete {
                                      task_command(&s, t).is_none_or(|c| matches!(c.state, CommandState::Succeeded | CommandState::Failed))
                                  } else {
                                      t.execution_command.is_some() && task_command(&s, t).is_some_and(|c|
                                          c.state == CommandState::Failed && matches!(c.kind, CommandKind::PrepareWorkspace | CommandKind::RunAgent | CommandKind::TargetGit))
                                          && matches!(t.status.lifecycle(), TicketState::InProgress | TicketState::Blocked) && t.status != TicketState::Draft
                                          && s.server_capabilities.iter().any(|cap| cap == DELETE_FAILED_TASK_CAPABILITY)
                                  };
                                  let show_delete = deletable || retryable && task_command(&s, t).is_some_and(|c| c.state == CommandState::Failed);
                                 let attachment_count=self.desktop_attachments.get(&t.id).copied()
                                     .unwrap_or(t.images.len()+t.files.len());
                                 let mut actions = |ui: &mut egui::Ui| {
                                         if retryable {
                                              let path = format!("/v1/tasks/{}/retry", t.id);
                                              let delete_path = format!("/v1/tasks/{}", t.id);
                                              let pending = self.settings.pending.iter().any(|r| r.server == self.server
                                                  && (r.path == path || (r.method == "DELETE" && r.path == delete_path)));
                                             if design::button(ui, egui::Button::new(crate::tr!("Erneut einreihen")),
                                                 design::offline(self.online).or(design::pending(pending))).clicked() {
                                                 self.requeue_task(t);
                                             }
                                         }
                                          if editable {
                                            let action = design::button(
                                                ui,
                                                egui::Button::new(crate::tr!("Bearbeiten")),
                                                design::offline(self.online),
                                            );
                                            #[cfg(test)]
                                            ui.ctx().data_mut(|d| {
                                                d.insert_temp(
                                                    egui::Id::new(("test-task-row-action", t.id)),
                                                    (action.rect, crate::tr!("Bearbeiten")),
                                                )
                                            });
                                            if action.clicked() {
                                                self.edit_task(t.id);
                                            }
                                         }
                                            if draft {
                                              if self.settings.task_drafts.iter().any(|d| d.server == self.server
                                                  && d.ticket == Some(t.id) && d.queue_resolution == Some(crate::persistence::DraftQueueResolution::Conflict))
                                              {
                                                  let separate = design::button(ui, egui::Button::new(crate::tr!("Lokale Änderungen separat sichern")), None);
                                                  #[cfg(test)]
                                                  ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-row-separate", t.id)), separate.rect));
                                                  if separate.clicked() { self.separate_conflicting_draft(t.id); }
                                              }
                                              let queue = design::button(ui, egui::Button::new(crate::tr!("Einreihen")), design::offline(self.online));
                                             #[cfg(test)]
                                             ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-row-queue", t.id)), queue.rect));
                                             if queue.clicked() {
                                                 self.enqueue_draft(t.id);
                                                 ui.ctx().request_repaint();
                                             }
                                        } else {
                                         let view = ui.button(crate::tr!("Anzeigen")).on_hover_cursor(egui::CursorIcon::PointingHand);
                                        #[cfg(test)]
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(
                                                egui::Id::new(("test-task-row-view", t.id)),
                                                view.rect,
                                            )
                                        });
                                          if view.clicked() {
                                               self.view_intent(t.id);
                                          }
                                        }
                                          if cancellable && design::icon_button(ui, egui_phosphor::regular::X_CIRCLE,
                                              crate::tr!("Intent abbrechen"), design::offline(self.online)
                                                  .or(design::pending(s.draft_resets.iter().any(|r| r.ticket_id == t.id)
                                                      || self.settings.pending.iter().any(|r| r.server == self.server
                                                      && r.path == format!("/v1/tickets/{}", t.id))))).clicked()
                                          {
                                              self.confirm_intent_state(t, TicketState::Cancelled);
                                          }
                                         if show_delete {
                                             let retry_path = format!("/v1/tasks/{}/retry", t.id);
                                             let path = format!("/v1/tasks/{}", t.id);
                                             let delete_path = if full_delete { format!("{path}/intent") }
                                                 else if inactive_delete { format!("{path}/inactive") } else { path.clone() };
                                             let busy = self.settings.pending.iter().any(|r| r.server == self.server && (r.path == retry_path || (r.method == "DELETE" && r.path == delete_path)));
                                              let delete = design::icon_button(ui, egui_phosphor::regular::TRASH, crate::tr!("Intent löschen"),
                                                  design::offline(self.online).or(design::incompatible(!deletable)).or(design::pending(busy)))
                                                      .on_hover_cursor(egui::CursorIcon::PointingHand);
                                              #[cfg(test)]
                                              ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-row-delete", t.id)), delete.rect));
                                              disabled_delete = (!delete.enabled()).then_some(delete.interact_rect);
                                             if delete.clicked() {
                                                 let request_id = RequestId::new();
                                                 let body = if full_delete {
                                                     json!(DeleteTask { request_id })
                                                 } else if inactive_delete {
                                                     json!(DeleteInactiveTask { request_id, expected_revision: t.revision, execution_command: t.execution_command })
                                                 } else {
                                                     json!(DeleteFailedTask { request_id, expected_revision: t.revision, failed_command: t.execution_command.expect("Legacy delete requires execution") })
                                                 };
                                                 self.dialog = Some(Dialog::form(
                                                     crate::tr!("Intent löschen"),
                                                     &if full_delete {
                                                         crate::tr!("Intent „{}“ löschen? Die Factory fordert bei einem laufenden Intent einen Stopp an. Geteilte Arbeit, OpenCode-Verlauf und Dateien bleiben erhalten.", task_intent_text(t))
                                                     } else {
                                                         crate::tr!("Intent „{}“ löschen? Der OpenCode-Verlauf und Dateien bleiben erhalten.", task_intent_text(t))
                                                     },
                                                     "DELETE", delete_path, body,
                                                 ));
                                             }
                                         }
                                };
                                let footer_size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
                                ui.allocate_ui_with_layout(footer_size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    // Place the real buttons first so the metadata uses exactly the space left over.
                                    actions(ui);
                                    let size = egui::vec2(ui.available_width(), footer_size.y);
                                    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                         let attachments = attachment_count;
                                        let unit = if attachments == 1 { crate::tr!("Anhang") } else { crate::tr!("Anhänge") };
                                        let metadata = format!("{attachments} {unit} · {}", timestamp(t.created_unix_ms));
                                        let galley = ui.painter().layout_job(design::elided_text_job(
                                             metadata, egui::FontId::proportional(design::FLOW_CARD_META_SIZE),
                                            MUTED, size.x.max(1.0), 1,
                                        ));
                                         ui.add(egui::Label::new(galley).selectable(false));
                                     });
                                 });
                         });
                         #[cfg(test)]
                         ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-card", t.id)), card.rect));
                          // egui passes clicks on a disabled button through to the card.
                          // Clicking the trash icon must never open the Intent instead.
                          let clicked_disabled_delete = card.interact_pointer_pos().is_some_and(|pos|
                              disabled_delete.is_some_and(|rect| rect.contains(pos)));
                           if clickable && card.clicked() && !clicked_disabled_delete {
                               if draft { self.edit_task(t.id); } else { self.view_intent(t.id); }
                           }
                    });
                    scroll.record(&t.id.to_string(),start,ui.next_widget_position().y-start);
                    1
                });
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
            self.task_filter,self.sessions_closed,self.show_answered,self.inbox_filter as u8,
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
        let output=area.show_rows(ui,112.0,rows.len(),|ui,range| {
            for index in range {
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
        if self.intent_archive.rows.is_empty() {
            if self.intent_archive.pending.is_some() || self.intent_archive.debounce_remaining(now).is_some() {
                ui.vertical_centered(|ui| { ui.spinner(); });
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
        let tokens = row.execution_command.and_then(|id| snapshot.token_totals.by_execution.get(&id).copied());
        let clickable = row.execution_command.is_some();
        let color = intent_pill_color(row.status);
        let card = design::intent_list_card(&mut inner, color.gamma_multiply(0.8), clickable, |ui| {
            ui.set_min_height(84.0);
            ui.horizontal_top(|ui| {
                if !row.key.is_empty() { design::intent_card_pill(ui, &row.key, None, None); }
                let status = design::flow_status_text(status);
                let reserved = design::badge_width(ui, status) + design::badge_width(ui, &design::token_label(tokens));
                 let width = ui.available_width() - reserved;
                 design::intent_list_title(ui, &title, width);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    design::intent_card_pill(ui, status, Some(color), None);
                    design::intent_card_pill(ui, &design::token_label(tokens), Some(MUTED), None);
                });
            });
             let _ = design::intent_list_preview(ui, &row.preview, 1);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let pending = self.opening_archived_intent.is_some_and(|open| open.1 == row.id);
                let blocked = design::pending(pending).or(design::offline(self.online));
                if design::button(ui, egui::Button::new(crate::tr!("Anzeigen")), blocked).clicked() {
                    if snapshot.server_capabilities.iter().any(|c|c==factory_protocol::desktop_reads::CAPABILITY) {
                        self.view_intent(row.id);
                    } else {self.open_intent_archive_row(project, row.id);}
                }
                if server_supports(snapshot, DELETE_TASK_CAPABILITY) {
                    let path = format!("/v1/tasks/{}/intent", row.id);
                    let busy = self.settings.pending.iter().any(|r| r.server == self.server && r.method == "DELETE" && r.path == path);
                    if design::icon_button(ui, egui_phosphor::regular::TRASH, crate::tr!("Intent löschen"),
                        design::offline(self.online).or(design::pending(busy))).clicked()
                    {
                        self.dialog = Some(Dialog::form(crate::tr!("Intent löschen"),
                            &crate::tr!("Intent „{}“ löschen? Die Factory fordert bei einem laufenden Intent einen Stopp an. Geteilte Arbeit, OpenCode-Verlauf und Dateien bleiben erhalten.", title),
                            "DELETE", path, json!(DeleteTask { request_id: RequestId::new() })));
                    }
                }
                let attachments = row.attachment_count;
                let unit = if attachments == 1 { crate::tr!("Anhang") } else { crate::tr!("Anhänge") };
                let text = format!("{attachments} {unit} · {}", timestamp(row.created_unix_ms));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(text).size(design::FLOW_CARD_META_SIZE).color(MUTED)).truncate().selectable(false));
                });
            });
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
            intent_status_badge(ui, &s, t, self.online && self.factory_flow.motion);
            design::token_pill(ui, task_tokens(&s, t));
            if t.status.permits("accept") {
                ui.menu_button(crate::tr!("Weitere Intent-Aktionen"), |ui| self.intent_accept_menu(ui, &s, t));
            }
            if t.status.permits("edit") && (t.status == TicketState::Draft || s.editable_tasks.contains_key(&t.id))
                && ui.button(crate::tr!("Bearbeiten …")).clicked() { self.edit_task(t.id); }
            if t.status != TicketState::Draft && t.status.permits("enqueue") && s.editable_tasks.contains_key(&t.id)
                && design::button(ui, egui::Button::new(crate::tr!("Aus der Queue nehmen")), design::offline(self.online)).clicked()
            { self.take_out_of_queue(t.id); }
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
                    ui.colored_label(intent_pill_color(t.status), note);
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
    fn questions(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.snapshot.clone() else {
            return;
        };
        let Some(project) = self.settings.project else {
            return;
        };
        let (current, archived): (Vec<_>, Vec<_>) = question_task_groups(&s, project, false)
            .into_iter().chain(question_task_groups(&s, project, true))
            .filter_map(|mut group| {
                group.questions.retain(|q| !question_under_automation(q));
                (!group.questions.is_empty()).then_some(group)
            }).partition(|group| group.questions.iter().any(inbox_question));
        let mut selected = usize::from(self.show_answered);
        let filter = self.inbox_filter;
        let discussions = inbox_discussions(&s, project);
        // A confirmed cache base does not prove that the local checkouts have
        // caught up. Never hide failed sync behind an older usable base.
        let sync_conflict = crate::project_sync_view::state(self, project)
            .filter(|state| state.head.is_none() || !state.conflict.is_empty() || !state.blocked.is_empty()).cloned();
        let tabs = [
            (crate::tr!("Offen"), if filter == InboxFilter::Problems { 0 } else { current.len() + discussions.iter().filter(|d| d.open).count() }
                + if filter == InboxFilter::Questions { 0 } else { inbox_problems(&s, project).count() + usize::from(sync_conflict.is_some()) }),
            (crate::tr!("Archiv"), if filter == InboxFilter::Problems { 0 } else { archived.len() + discussions.iter().filter(|d| !d.open).count() }
                + if filter == InboxFilter::Questions { 0 } else { inbox_problems_for_tab(&s, project, true).count() }),
        ];
        design::section_toolbar_extras(
            ui,
            "question",
            &mut self.query,
            match filter {
                InboxFilter::All => crate::tr!("Inbox durchsuchen …"),
                InboxFilter::Questions => crate::tr!("Fragen durchsuchen …"),
                InboxFilter::Problems => crate::tr!("Probleme durchsuchen …"),
            },
            &tabs,
            &mut selected,
            |_| {},
            design::SECTION_FILTER_WIDTH,
            |ui| {
                let _filter = design::section_filter(ui, crate::tr!("Inbox filtern"), &mut self.inbox_filter,
                    &[(InboxFilter::All, crate::tr!("Alle")), (InboxFilter::Questions, crate::tr!("Fragen")),
                        (InboxFilter::Problems, crate::tr!("Probleme"))]);
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-inbox-filter"), _filter.rect));
            },
        );
        self.show_answered = selected == 1;
        let needle = if s.server_capabilities.iter().any(|c|c==factory_protocol::desktop_reads::CAPABILITY) {
            String::new()
        } else { self.query.to_lowercase() };
        let mut groups = if self.show_answered {
            archived
        } else {
            current
        };
        groups.retain(|group| {
            needle.is_empty()
                || group.task.to_lowercase().contains(&needle)
                || group.ticket_key.to_lowercase().contains(&needle)
                || group.command.session_id().to_lowercase().contains(&needle)
                || group.questions.iter().any(|q| {
                    q.external
                        .payload
                        .to_string()
                        .to_lowercase()
                        .contains(&needle)
                        || q.orchestration_note.to_lowercase().contains(&needle)
                        || s.commands
                            .iter()
                            .find(|c| c.id == q.command_id)
                            .is_some_and(|c| session_title(&s, c).to_lowercase().contains(&needle))
                })
        });
        let problems: Vec<_> = inbox_problems_for_tab(&s, project, self.show_answered).filter(|(problem, ticket)|
            needle.is_empty() || [&ticket.key, &ticket.title, &problem.reason]
                .into_iter().any(|text| text.to_lowercase().contains(&needle))).collect();
        let show_problems = self.inbox_filter != InboxFilter::Questions;
        // State-only blockers need no synthetic command or historical event.
        // The server pages these entries under unresolved/<Intent ID>.
        let state_blockers:Vec<_>=s.tickets.iter().filter(|ticket|show_problems && !self.show_answered
            && ticket.status.requires_attention()
            && self.desktop_inbox_order.contains_key(&format!("unresolved/{}",ticket.id))).collect();
        let sync_conflict = sync_conflict.filter(|state| show_problems && !self.show_answered
            && (needle.is_empty() || crate::tr!("Projektstand nicht synchronisiert").to_lowercase().contains(&needle)
                || crate::tr!("Projekt kann noch nicht starten").to_lowercase().contains(&needle)
                || state.blocked.values().any(|reason| reason.to_lowercase().contains(&needle))));
        let discussions: Vec<_> = discussions.into_iter().filter(|d| {
            self.inbox_filter != InboxFilter::Problems && d.open != self.show_answered
                && (needle.is_empty() || crate::tr!("Diskussion").to_lowercase().contains(&needle)
                    || session_title(&s, d.command).to_lowercase().contains(&needle)
                    || d.ticket.is_some_and(|t| [&t.key, &t.title].iter().any(|text| text.to_lowercase().contains(&needle))))
        }).collect();
        if self.inbox_filter == InboxFilter::Problems {
            groups.clear();
        }
        if groups.is_empty() && discussions.is_empty() && state_blockers.is_empty() && sync_conflict.is_none() && (!show_problems || problems.is_empty()) {
            if self.inbox_filter == InboxFilter::Problems {
                design::list_empty_state(ui, Page::Questions.icon(), if needle.is_empty() {
                    if self.show_answered { crate::tr!("Keine archivierten Probleme") }
                    else { crate::tr!("Keine offenen Probleme") }
                } else { crate::tr!("Keine passenden Probleme") });
                return;
            }
            let message = if !needle.is_empty() {
                crate::tr!("Keine passenden Fragen")
            } else if self.show_answered {
                crate::tr!("Keine beantworteten Fragen")
            } else {
                crate::tr!("Keine Fragen")
            };
            design::list_empty_state(ui, egui_phosphor::regular::CHAT_CIRCLE_TEXT, message);
            return;
        }
        enum Row<'a> {
            StateBlocker(&'a Ticket),
            Problem((&'a IntentProblem,&'a Ticket)),
            Discussion(DiscussionInboxEntry<'a>),
            Question(QuestionTaskGroup<'a>),
        }
        impl Row<'_> {
            fn key(&self) -> String {
                match self {
                    Self::StateBlocker(t)=>format!("unresolved/{}",t.id),
                    Self::Problem((p,_))=>format!("problem/{}",p.ticket_id),
                    Self::Discussion(d)=>format!("discussion/{}",d.command.id),
                    Self::Question(g)=>format!("question/{}",g.command.id),
                }
            }
        }
        let mut items=Vec::new();
        items.extend(state_blockers.into_iter().map(Row::StateBlocker));
        if show_problems {items.extend(problems.into_iter().map(Row::Problem));}
        items.extend(discussions.into_iter().map(Row::Discussion));
        items.extend(groups.into_iter().map(Row::Question));
        if s.server_capabilities.iter().any(|c|c==factory_protocol::desktop_reads::SCROLL_CAPABILITY) {
            items.retain(|row|self.desktop_inbox_order.contains_key(&row.key()));
            items.sort_by_key(|row|self.desktop_inbox_order[&row.key()]);
        }
        let mut keys=Vec::new();
        if sync_conflict.is_some() {keys.push("project-sync".to_string());}
        keys.extend(items.iter().map(Row::key));
        let mut scroll=crate::list_scroll::Scroll::prepare(ui,self.desktop_scroll_scope(),keys);
        let mut area=egui::ScrollArea::vertical()
            .id_salt(("inbox", project, self.inbox_filter as u8, self.show_answered)).animated(false);
        if let Some(offset)=scroll.offset {area=area.vertical_scroll_offset(offset);}
        let output=area.show(ui, |ui| {
                if let Some(state) = sync_conflict {
                    let start=ui.next_widget_position().y;
                    design::task_row_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.heading(if state.head.is_none() { crate::tr!("Projekt kann noch nicht starten") }
                            else { crate::tr!("Projektstand nicht synchronisiert") });
                        for (runner, reason) in &state.blocked {
                            let name = s.runners.iter().find(|r| r.id.to_string() == *runner)
                                .map(|r| r.name.as_str()).unwrap_or("Runner");
                            ui.label(format!("{name}: {reason}"));
                        }
                        if server_supports(&s, factory_protocol::project_sync::INTEGRATION_CAPABILITY) {
                            if !state.conflict.is_empty() {
                                ui.label(crate::tr!("Zuerst einen Projektstand auswählen. Andere Commits bleiben gespeichert."));
                            } else if state.head.is_none() {
                                ui.label(crate::tr!("Runner mit Zugriff auf die bisherige Git-Quelle verbinden, damit die Factory den Stand prüfen kann."));
                            }
                            if ui.link(crate::tr!("Zu Sync")).clicked() { self.set_page(Page::Synchronization); }
                        } else if !state.conflict.is_empty() {
                            ui.label(crate::tr!("Die Projektstände sind gesichert. Führe sie zusammen; bei Git-Dateikonflikten löse die Konflikte im Projektordner und committe den Merge."));
                            let merge = design::button(ui, egui::Button::new(crate::tr!("Stände zusammenführen")), design::offline(self.online));
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-sync-blocker-merge"), merge.rect));
                            if merge.clicked() {
                                self.write(crate::tr!("Stände zusammenführen"), "POST", format!("/v1/projects/{project}/sync-resolution"),
                                    json!({"revision": state.revision}));
                            }
                        }
                        ui.label(crate::tr!("Nach dem Beheben wird automatisch erneut synchronisiert. Lokale Änderungen werden nicht überschrieben."));
                    });
                    scroll.record("project-sync",start,ui.next_widget_position().y-start);
                }
                for item in items {
                    match item {
                    Row::StateBlocker(ticket)=>{
                        let start=ui.next_widget_position().y;
                        design::task_row_frame().show(ui,|ui|{
                            ui.set_width(ui.available_width());
                            design::ticket_title(ui,design::ListEntryKind::Problem,&ticket.key,&ticket.title,
                                egui::FontId::proportional(18.0),ui.available_width()).on_hover_text(&ticket.title);
                             crate::app::status_badge(ui,task_display_status(&s,ticket),intent_pill_color(ticket.status));
                            ui.label(crate::tr!("Original-Runner verbinden und fehlende Projekt- oder Modellkonfiguration korrigieren. Bei ungeklärtem Altzustand den Originalverlauf prüfen; erst nach bestätigtem Ausführungsende ausdrücklich neu einreihen oder abbrechen. Keine automatische Wiederholung."));
                            if ui.button(crate::tr!("Intent anzeigen")).clicked(){self.view_intent(ticket.id);}
                        });
                        scroll.record(&format!("unresolved/{}",ticket.id),start,ui.next_widget_position().y-start);
                    }
                    Row::Problem(pair)=>{
                        let start=ui.next_widget_position().y;
                        let key=format!("problem/{}",pair.0.ticket_id);
                        self.intent_problems(ui,&s,vec![pair]);
                        scroll.record(&key,start,ui.next_widget_position().y-start);
                    }
                    Row::Discussion(entry)=>{
                    let start=ui.next_widget_position().y;
                    let root = entry.command.session_root();
                    let key = entry.ticket.map_or("", |t| t.key.as_str());
                    let title = entry.ticket.map(task_intent_text)
                        .unwrap_or_else(|| session_title(&s, entry.command));
                    ui.push_id(("discussion-inbox", root), |ui| {
                        design::task_row_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            design::ticket_title(ui, design::ListEntryKind::Question, key, &title,
                                egui::FontId::proportional(18.0), ui.available_width()).on_hover_text(&title);
                             if entry.open {
                                let status = entry.ticket.map(|t| task_display_status(&s, t))
                                    .unwrap_or(crate::tr!("Diskussion: Antwort benötigt"));
                                 crate::app::status_badge(ui, status, AMBER);
                                if status == crate::tr!("Diskussion: Antwort benötigt") {
                                    ui.label(crate::tr!("Antworte in der Session, um die Diskussion fortzusetzen. Eine Umsetzung braucht deine ausdrückliche Freigabe."));
                                } else if status == crate::tr!("Diskussion: Entscheidung benötigt") {
                                    ui.label(crate::tr!("Wähle in der Session „Umsetzen“ oder „Abschließen“, oder setze die Diskussion mit „Senden“ fort."));
                                }
                            } else {
                                ui.colored_label(MUTED, crate::tr!("Diskussion"));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                let button = ui.button(crate::tr!("OpenCode anzeigen"))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-discussion-inbox-open", root)), button.rect));
                                if button.clicked() {
                                    self.open_question_session(project, root);
                                }
                            });
                        });
                    });
                    scroll.record(&format!("discussion/{}",entry.command.id),start,ui.next_widget_position().y-start);
                    }
                    Row::Question(group)=>{
                    let start=ui.next_widget_position().y;
                    let command = group.command;
                    let aggregate=self.desktop_question_counts.get(&command.id);
                    let (total, answered) = aggregate.map(|count|(count.total,count.answered))
                        .unwrap_or_else(||question_group_progress(&group));
                    let queued=aggregate.map(|count|count.queued>0 && count.needs_answer==0)
                        .unwrap_or_else(||group.questions.iter().any(|q|q.state==QuestionState::AnswerQueued)
                            && !group.questions.iter().any(needs_answer));
                    let (status, color) = if queued
                    {
                        (question_status(QuestionState::AnswerQueued), BLUE)
                    } else {
                        question_group_pill(total, answered)
                    };
                    ui.push_id(command.id, |ui| {
                        let row = design::task_row_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = design::TASK_METADATA_LINE_GAP;
                            ui.horizontal_top(|ui| {
                                let width = (ui.available_width() - 220.0).max(80.0);
                                let title = ui.allocate_ui_with_layout(egui::vec2(width,0.0),
                                    egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                    let full = crate::tr!("Fragen zu: {}", group.task);
                                     design::ticket_title(ui,design::ListEntryKind::Question,&group.ticket_key,&full,
                                        egui::FontId::proportional(18.0),width).on_hover_text(full);
                                }).response;
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                    let pill = ui.scope(|ui| crate::app::status_badge(ui,status,color)).response;
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-question-heading",command.id)),(title.rect,pill.rect)));
                                    #[cfg(not(test))]
                                    let _ = (title,pill);
                                });
                            });
                            ui.colored_label(MUTED, crate::tr!("{} offen · {} beantwortet", total-answered,answered));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                let button = ui.button(crate::tr!("OpenCode anzeigen"))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                #[cfg(test)]
                                ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-question-open",command.id)),button.rect));
                                if button.clicked() {
                                    self.open_question_session(project, command.session_root());
                                }
                            });
                        });
                        #[cfg(test)]
                        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-question-row",command.id)),row.response.rect));
                        #[cfg(not(test))]
                        let _ = row;
                    });
                    scroll.record(&format!("question/{}",command.id),start,ui.next_widget_position().y-start);
                    }
                    }
                }
            });
        let edge=scroll.finish(ui,&output);
        self.load_scroll_edge(edge);
    }
    fn intent_problems(&mut self, ui: &mut egui::Ui, s: &Snapshot,
        problems: Vec<(&IntentProblem, &Ticket)>,
    ) {
        let inactive_delete = s.server_capabilities.iter().any(|cap| cap == DELETE_INACTIVE_TASK_CAPABILITY);
            for (problem, ticket) in problems {
                ui.push_id((ticket.id, problem.command_id), |ui| {
                    design::task_row_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                         design::ticket_title(ui, design::ListEntryKind::Problem, &ticket.key, &ticket.title,
                            egui::FontId::proportional(18.0), ui.available_width())
                            .on_hover_text(&ticket.title);
                        ui.label(RichText::new(&problem.reason).color(MUTED));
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
                        if let Some(mcp) = problem.mcp.as_ref().filter(|_| !self.show_answered) {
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
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            let path = format!("/v1/tasks/{}", ticket.id);
                            let delete_path = format!("{path}/inactive");
                            let retry_path = format!("{path}/retry");
                            let accept_path = format!("{path}/accept-solution");
                            let reset_path = format!("{path}/return-to-draft");
                            let state_path = format!("/v1/tickets/{}", ticket.id);
                            let busy = resetting || self.settings.pending.iter().any(|r| r.server == self.server
                                && (r.path == delete_path || r.path == retry_path || r.path == accept_path
                                    || r.path == reset_path || r.path == state_path));
                            if ui.button(crate::tr!("Anzeigen")).clicked() {
                                self.view_intent(ticket.id);
                            }
                            if self.show_answered {
                                return;
                            }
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
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-inbox-complete", ticket.id)), confirm.rect));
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
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-inbox-accept", ticket.id)), accept.rect));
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
    fn session_list(&mut self, ui: &mut egui::Ui, page: Page) {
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
        // The indexed project activity response only contains one page of one bucket.
        // Neither the current page length nor the absence of the other bucket is a total.
        let show_counts = !(indexed && page == Page::ProjectActivity);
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
            let manual_closed = manual.iter().filter(|d| manual_archived(d)).count();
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
                crate::tr!("Sessions durchsuchen …"),
                &[
                      (crate::tr!("Offen"), show_counts.then(|| sessions.len() - closed + awaiting_review.len() + manual.len() - manual_closed)),
                      (if page == Page::Sessions { crate::tr!("Archiviert") } else if controllers { crate::tr!("Archiv") } else { crate::tr!("Geschlossen") }, show_counts.then(|| closed + manual_closed)),
                ],
                &mut selected,
                |ui| {
                    if page == Page::Sessions {
                        let height = ui.text_style_height(&egui::TextStyle::Body)
                            + f32::from(design::INPUT_MARGIN.top + design::INPUT_MARGIN.bottom);
                        ui.allocate_ui_with_layout(
                            egui::vec2(design::ICON_BUTTON_SIZE, height.max(design::ICON_BUTTON_SIZE)),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                let add = design::icon_button(ui, egui_phosphor::regular::PLUS, crate::tr!("Neue manuelle Session"), create_blocked);
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-session-add-manual"), (add.rect, add.enabled())));
                                 create = add.clicked();
                            },
                        );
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
             let needle = if indexed {
                String::new()
            } else { self.query.to_lowercase() };
            awaiting_review.retain(|t| !self.sessions_closed && task_summary(&s, t).to_lowercase().contains(&needle));
            sessions.retain(|c| {
                session_archived_for_page(
                    &s, c, page, now, &self.settings.archived_orchestrator_failures,
                ) == self.sessions_closed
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
                    || crate::tr!("Manuelle Session").to_lowercase().contains(&needle)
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
                               self.manual_session_row(ui, &s, d, &session_index);
                               scroll.record(&d.id.to_string(),start,ui.next_widget_position().y-start);
                              return 1;
                         }
                     };
                    ui.push_id(c.session_root(), |ui| {
                        let _row=design::task_row_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y=4.0;
                            ui.horizontal_top(|ui| {
                                let (status, color) = session_list_pill(&s, page, &c, session_index.last_task(c));
                                let color = if self.sessions_closed { MUTED } else { color };
                                let tokens=s.token_totals.by_session.get(&c.session_root()).copied();
                                 let role = (page == Page::Sessions).then(|| intent_run_role(c));
                                 let badges_width=design::badge_width(ui,status)+design::badge_width(ui,&design::token_label(tokens))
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
                                     design::token_pill(ui, tokens);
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
                                     } else if page == Page::ProjectActivity {
                                         ui.colored_label(MUTED, intent_run_role(&c));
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
                  #[cfg(test)]
                 ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-session-list-range"), visible_rows.item_range));
                 #[cfg(not(test))]
                  let _ = visible_rows;
              });
        let edge=scroll.finish(ui,&output);
        self.load_scroll_edge(edge);
    }
    fn manual_session_row(&mut self, ui: &mut egui::Ui, s: &Snapshot, direct: &factory_protocol::directs::Direct,
        session_index: &SessionListIndex<'_>) {
        ui.push_id(("manual-session", direct.id), |ui| design::task_row_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            let (status, color) = crate::directs::status(s, direct);
            let tokens = direct.root_command_id.and_then(|id| s.token_totals.by_session.get(&id).copied());
            ui.horizontal_top(|ui| {
                let role = crate::tr!("Manuell");
                let badges = design::badge_width(ui, status) + design::badge_width(ui, &design::token_label(tokens))
                    + design::badge_width(ui, role) + ui.spacing().item_spacing.x;
                let width = (ui.available_width() - badges.max(185.0)).max(1.0);
                let title = crate::directs::title(s, direct);
                ui.allocate_ui_with_layout(egui::vec2(width, 0.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    design::ticket_title(ui, design::ListEntryKind::Session, "", &title,
                        egui::FontId::proportional(18.0), width).on_hover_text(title);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    crate::app::status_badge(ui, status, color);
                    design::token_pill(ui, tokens);
                    badge(ui, role, MUTED);
                });
            });
            ui.horizontal_top(|ui| {
                let width = (ui.available_width() - 230.0).max(100.0);
                let details = ui.allocate_ui_with_layout(egui::vec2(width, 0.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = design::TASK_METADATA_LINE_GAP;
                    ui.colored_label(MUTED, crate::tr!("Zuletzt aktiv {}", timestamp(session_index.direct_activity(direct))));
                });
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), details.response.rect.height()),
                    egui::Layout::right_to_left(egui::Align::Max), |ui| {
                        let open = ui.button(crate::tr!("OpenCode anzeigen"));
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-manual-session-open", direct.id)), open.rect));
                        if open.clicked() { self.open_direct(direct); }
                    });
            });
        }));
    }
    fn diagnostics(&mut self, ui: &mut egui::Ui) {
        self.log_contents(ui);
    }

    fn log_contents(&mut self, ui: &mut egui::Ui) {
        let events = self.events.clone();
        let mut runners = std::collections::BTreeMap::new();
        if let Some(snapshot) = &self.snapshot {
            runners.extend(snapshot.runners.iter().map(|r| (r.id, r.name.clone())));
        }
        for event in &events {
            if let LogSource::Runner(id) = log_event_source(event) {
                runners.entry(id).or_insert_with(|| id.to_string());
            }
        }
        for (_, id, _, _) in &self.runner_log {
            runners.entry(*id).or_insert_with(|| id.to_string());
        }
        let source_name = |source: LogSource| match source {
            LogSource::Gui => "GUI".into(),
            LogSource::Factory => "Factory".into(),
            LogSource::Runner(id) => format!("Runner · {}", runners.get(&id).cloned().unwrap_or_else(|| id.to_string())),
        };
        ui.horizontal(|ui| {
            if self.log_source != Some(LogSource::Gui) && self.event_before.is_some()
                && design::button(ui, egui::Button::new(crate::tr!("Ältere Einträge laden")), design::offline(self.online)
                    .or(self.events_loading.then_some(crate::tr!("Ältere Einträge werden gerade geladen.")))).clicked()
            {
                self.events_loading = true;
                self.backend.history(self.event_before);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let source_filter = egui::ComboBox::from_id_salt("log-source")
                    .selected_text(self.log_source.map_or_else(|| crate::tr!("Alle Komponenten").into(), source_name))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.log_source, None, crate::tr!("Alle Komponenten"));
                        for source in [LogSource::Gui, LogSource::Factory].into_iter()
                            .chain(runners.keys().copied().map(LogSource::Runner))
                        {
                            ui.selectable_value(&mut self.log_source, Some(source), source_name(source));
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
        });
        use crate::diagnostics::Severity;
        let mut rows: Vec<_> = self.action_errors.iter()
            .map(|(time, message)| (*time, LogSource::Gui, Severity::Error, message.clone())).collect();
        rows.extend(self.connection_log.iter().map(|(time, level, message)| (*time, LogSource::Gui, *level, message.clone())));
        rows.extend(self.runner_log.iter().map(|(time, id, level, message)| (*time, LogSource::Runner(*id), *level, message.clone())));
        rows.extend(self.client_error.iter().chain(&self.instance_error).map(|error| (0, LogSource::Gui, Severity::Error, error.clone())));
        rows.extend(self.tabs.iter().flat_map(|tab| tab.archive_errors.values().map(|error|
            (0, LogSource::Gui, Severity::Error, format!("OpenCode · {}: {error}", tab.title)))));
        rows.extend(self.task_errors.iter().map(|(id, (_, error))| (0, LogSource::Gui, Severity::Error, format!("{id}: {error}"))));
        rows.extend(events.iter().map(|e| (e.created_unix_ms, log_event_source(e), crate::diagnostics::event_severity(e), log_event_message(e))));
        rows.sort_by_key(|row| std::cmp::Reverse(row.0));
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-log-area"), ui.available_rect_before_wrap()));
        egui::Frame::new().fill(egui::Color32::BLACK).inner_margin(10).show(ui, |ui| {
            ui.style_mut().override_font_id = Some(egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE));
            egui::ScrollArea::vertical()
                .id_salt(("component-log", self.log_source, self.log_severity))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let mut visible = false;
                    for (time, source, severity, message) in rows.into_iter().filter(|r|
                        self.log_source.is_none_or(|source| source == r.1) && self.log_severity.includes(r.2)) {
                        visible = true;
                        let time = if time == 0 { "—".into() } else { timestamp(time) };
                        let prefix = format!("{time}  [{}]  [{}]  ", severity.label(), source_name(source));
                        let line = format!("{prefix}{}", message.replace('\n', &format!("\n{prefix}")));
                        let color = match severity {
                            Severity::Error => RED, Severity::Warn => AMBER,
                            Severity::Debug => MUTED, Severity::Info => ui.visuals().text_color(),
                        };
                        ui.add(egui::Label::new(egui::RichText::new(line).color(color)).wrap().selectable(true));
                    }
                    if !visible {
                        ui.colored_label(MUTED, crate::tr!("Keine Logeinträge für diese Auswahl."));
                    }
                });
        });
    }
    fn notifications_view(&mut self, ui: &mut egui::Ui) {
        let changed = ui.horizontal(|ui| {
            ui.selectable_value(&mut self.show_unread_notifications, false, crate::tr!("Alle"));
            ui.selectable_value(&mut self.show_unread_notifications, true,
                crate::tr!("Ungelesen ({count})", count = self.unread)).changed()
        }).inner;
        if changed && self.show_unread_notifications && !self.unread_notifications_loading {
            self.unread_notifications_loading = true;
            self.backend.unread_notifications(None);
        }
        let pending = self.notification_reads_pending();
        let has_unread = self.unread>0;
        let has_actionable = !self.settings.pending.iter().any(|r| r.server==self.server
            && r.path=="/v1/notifications/read-all");
        let blocked = design::offline(self.online)
            .or((!has_unread).then_some(crate::tr!("Keine ungelesenen Benachrichtigungen vorhanden.")))
            .or(design::pending(!has_actionable));
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let label = crate::tr!("Alles als gelesen markieren");
                let button = design::button(ui, egui::Button::new(format!(
                    "{}  {label}", egui_phosphor::regular::CHECK,
                )), blocked);
                button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, button.enabled(), label));
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-notifications-mark-all"), button.rect));
                if button.on_hover_text(crate::tr!("Alle Benachrichtigungen als gelesen markieren, auch noch nicht geladene.")).clicked() {
                    self.write(crate::tr!("Alles als gelesen markieren"),"POST","/v1/notifications/read-all".into(),
                        serde_json::json!(MarkAllNotifications {request_id:RequestId::new()}));
                }
            },
        );
        let notifications = (if self.show_unread_notifications { &self.unread_notifications } else { &self.notifications }).clone();
        if self.show_unread_notifications && self.unread_notifications_loading {
            ui.spinner();
        }
        if notifications.is_empty() && !self.unread_notifications_loading {
            ui.label(crate::tr!("Noch keine Benachrichtigungen vorhanden. Der serverseitige Verlauf erfasst neue Fragen, Abschlüsse und Fehler ab dem GUI-Backend-Update."));
        }
        let snapshot = self.snapshot.clone();
        egui::ScrollArea::vertical().id_salt("notification-list").auto_shrink([false, false]).show(ui, |ui| {
            for n in notifications {
                if self.show_unread_notifications && (n.read || pending.contains(&n.id)) { continue; }
                let read = n.read || pending.contains(&n.id);
                let target = self.notification_target(&n);
                ui.push_id(n.id, |ui| {
                    let _row = design::task_row_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let project = n.project_id.and_then(|id| snapshot.as_ref()?.projects.iter().find(|p| p.id == id))
                            .map_or("Factory", |p| p.name.as_str());
                        let key = snapshot.as_ref().and_then(|s| s.tickets.iter().find(|ticket| {
                            Some(ticket.id) == n.ticket_id
                                || n.command_id.is_some_and(|id| ticket.execution_command == Some(id))
                        })).map_or("", |ticket| ticket.key.as_str());
                        ui.horizontal_top(|ui| {
                            let width = (ui.available_width() - if read { 0.0 } else { 70.0 }).max(1.0);
                            ui.allocate_ui_with_layout(egui::vec2(width, 0.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                let publication = self.publication_notification_status(&n);
                                let title = publication.unwrap_or(&n.title);
                                let level = if n.kind == "scheduler.blocked" || publication == Some(crate::tr!("Übernahme blockiert")) {
                                    TaskHistoryLevel::Error
                                } else if publication.is_some() {
                                    TaskHistoryLevel::Warning
                                } else {
                                    task_routing_level(title)
                                };
                                ui.visuals_mut().override_text_color = Some(design::history_color(level, ui.visuals().text_color()));
                                 let kind = if n.question_id.is_some() {
                                     Some(design::ListEntryKind::Question)
                                 } else if n.kind == INTENT_ATTENTION_EVENT || n.kind == "scheduler.blocked"
                                     || publication == Some(crate::tr!("Übernahme blockiert"))
                                 {
                                     Some(design::ListEntryKind::Problem)
                                 } else if n.ticket_id.is_some() || !key.is_empty() {
                                     Some(design::ListEntryKind::Intent)
                                 } else {
                                     None
                                 };
                                 design::ticket_title(ui, kind, key, title, egui::FontId::proportional(18.0), width)
                                    .on_hover_text(title);
                            });
                            if !read {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                    badge(ui, crate::tr!("Neu"), AMBER);
                                });
                            }
                        });
                        let footer_height = ui.spacing().interact_size.y.max(
                            2.0 * ui.text_style_height(&egui::TextStyle::Body) + design::TASK_METADATA_LINE_GAP,
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), footer_height),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                            let target = target.unwrap_or(Target::Diagnose(n.project_id));
                            let _open = ui.button(target.notification_label());
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-notification-open", n.id)), _open.rect));
                            if _open.clicked() {
                                self.open_notification(n.id, target);
                            }
                            if !read {
                                let _check = design::icon_button(ui, egui_phosphor::regular::CHECK, crate::tr!("Als gelesen markieren"), design::offline(self.online));
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-notification-check", n.id)), _check.rect));
                                if _check.clicked() {
                                    self.mark_notifications_read([n.id]);
                                }
                            }
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = design::TASK_METADATA_LINE_GAP;
                                    let _project = ui.add(egui::Label::new(RichText::new(project).color(MUTED)).truncate())
                                        .on_hover_text(project);
                                    let _time = ui.colored_label(MUTED, timestamp(n.created_unix_ms));
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d| d.insert_temp(
                                        egui::Id::new(("test-notification-metadata", n.id)),
                                        (_project.rect, _time.rect),
                                    ));
                                });
                            });
                            },
                        );
                    });
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-notification-row", n.id)), _row.response.rect));
                });
            }
            let before = if self.show_unread_notifications { self.unread_notifications_before } else { self.notification_before };
            if let Some(before) = before {
                let blocked = design::offline(self.online).or(design::pending(self.unread_notifications_loading));
                if design::button(ui, egui::Button::new(crate::tr!("Ältere Meldungen laden")), blocked).clicked() {
                    if self.show_unread_notifications {
                        self.unread_notifications_loading = true;
                        self.backend.unread_notifications(Some(before));
                    } else { self.backend.notifications(before); }
                }
            }
        });
    }
    fn session_sidebar(&mut self, ctx: &egui::Context) {
        let index = self.active_tab - 1;
        let max_width = (ctx.content_rect().width() * 0.8).max(1.0);
        let _panel = egui::SidePanel::left("session-activity-sidebar")
            .default_width(500.0_f32.min(max_width))
            .width_range(240.0_f32.min(max_width)..=max_width)
            .resizable(true)
            .frame(egui::Frame::new()
                .fill(egui::Color32::from_rgb(19, 22, 28))
                .inner_margin(18))
            .show(ctx, |ui| self.session_sidebar_intents(ui, index));
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(
            egui::Id::new("test-session-sidebar-width"),
            (_panel.response.rect, max_width),
        ));
    }

    fn session_sidebar_intents(&mut self, ui: &mut egui::Ui, index: usize) {
        let root = self.tabs[index].root;
        let Some(snapshot) = self.snapshot.clone() else { return };
        let intents = session_intents(&snapshot, root, None);
        let active = session_active_intent(&snapshot, root);
        ui.strong(Page::Tasks.title());
        ui.add_space(10.0);
        egui::ScrollArea::vertical().id_salt(("session-activities", root)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if intents.is_empty() {
                ui.colored_label(MUTED, crate::tr!("Noch keine Intents in dieser Session."));
            }
            for ticket in intents {
                let id = ticket.id;
                let title = task_text(&snapshot, ticket);
                let current = active.filter(|(active_id, _)| *active_id == id);
                let status = task_display_status(&snapshot, ticket);
                let color = if current.is_some() { intent_pill_color(ticket.status) } else { MUTED };
                let kind = crate::tr!("Intent");
                let action = crate::tr!("Anzeigen");
                ui.push_id(id, |ui| {
                    let row = design::clickable_list_row(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_top(|ui| {
                            let _kind = ui.small(kind);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                let _pill = design::compact_status_pill(ui, status, color, ui.available_width());
                                #[cfg(test)]
                                ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-session-intent-pill", id)),
                                    (_pill.rect, _kind.rect, status.to_string(), color)));
                            });
                        });
                        design::ticket_title(ui, design::ListEntryKind::Intent, &ticket.key, &title,
                            egui::FontId::proportional(16.0), ui.available_width())
                            .on_hover_text(task_preview_source(&snapshot, ticket));
                    }).response.on_hover_text(action);
                    row.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button,
                        ui.is_enabled(), format!("{kind}: {title} – {status} – {action}")));
                    #[cfg(test)]
                    ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-session-intent-row", id)), row.rect));
                    if row.clicked() {
                        self.view_task(id);
                    }
                });
            }
        });
    }

    fn session_tab(&mut self, ui: &mut egui::Ui) {
        let index = self.active_tab - 1;
        if index >= self.tabs.len() {
            self.active_tab = 0;
            return;
        }
        if self.tabs[index].merger && self.tabs[index].awaiting_session {
            if self.tabs[index].merger_blocker.is_some() {
                crate::project_merger_view::blocker(ui,self,index);
            } else if self.tabs[index].merger_preparing {
                ui.horizontal(|ui| {ui.spinner();ui.label(crate::tr!("Projekt-Merger wird vorbereitet."));});
            } else if self.tabs[index].merger_integration.is_none() {
                ui.label(crate::tr!("Der Merger ist bereit. Er startet bei einer Integration oder deinem Prompt."));
            }
        } else if self.tabs[index].merger {
            crate::project_merger_view::blocker(ui,self,index);
        }
        let intent=self.tabs[index].intent;
        let root=self.tabs[index].root;
        if let Some((id,before))=intent.and_then(|id|self.intent_context_next.get(&id).map(|before|(id,*before))) {
            if design::button(ui,egui::Button::new(crate::tr!("Ältere Läufe laden")),
                self.intent_context_pending.contains(&id).then_some(crate::tr!("Wird bereits geladen."))).clicked() {
                self.intent_context_pending.insert(id);
                self.backend.intent_context(id,Some(before));
            }
        } else if let Some(before)=self.session_context_next.get(&root).copied() {
            if design::button(ui,egui::Button::new(crate::tr!("Ältere Läufe laden")),
                self.session_context_loading.contains(&root).then_some(crate::tr!("Wird bereits geladen."))).clicked() {
                self.session_context_loading.insert(root);
                self.backend.session_context(root,Some(before));
            }
        }
        self.session_body(ui, index, ui.available_height());
    }

    fn session_header(&mut self, ui: &mut egui::Ui, index: usize, title_only_padding: i8) {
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
            crate::project_sync_view::state(self, tab.project).map(|state| {
                let activity=&state.integration;
                let (label,color)=if activity.working && activity.blocked {
                    (crate::tr!("Synchronisieren · Eingriff nötig"),AMBER)
                } else if activity.working {(crate::tr!("Synchronisieren"),BLUE)}
                else if activity.blocked {(crate::tr!("Blockiert"),RED)}
                else if activity.waiting>0 {(crate::tr!("Warte auf Sync"),MUTED)}
                else {(crate::tr!("Bereit"),GREEN)};
                (std::borrow::Cow::Borrowed(label),color)
            })
        } else {
            intent.map(|(s, ticket)| (
                crate::overview::intent_status_label(s, ticket), intent_pill_color(ticket.status),
            ))
        };
        let status = status.as_ref().map(|(label, color)| (label.as_ref(), *color));
        let more_action = (egui_phosphor::regular::DOTS_THREE, crate::tr!("Weitere OpenCode-Aktionen"));
        let title = tab.display_title(snapshot.as_deref());
        let project = snapshot.as_ref().and_then(|s| s.projects.iter().find(|p| p.id == tab.project));
        let controls = ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), design::ICON_BUTTON_SIZE),
            egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if let Some(project) = project {
                    if project.logo.as_ref().and_then(|logo| crate::project_logo::show_image(ui, logo, 24.0)).is_none() {
                        let key = if project.key.is_empty() { &project.name } else { &project.key };
                        ui.add(egui::Label::new(RichText::new(key).size(16.0)).truncate())
                            .on_hover_text(&project.name);
                    }
                    ui.label(RichText::new(egui_phosphor::regular::CARET_RIGHT).color(MUTED));
                }
                if tab.direct_id.is_none() {
                    let (_, controls) = design::content_header(ui, &title, [more_action], status, true, false);
                    Some(controls)
                } else {
                    design::content_header(ui, &title, [], status, true, false);
                    None
                }
            }).inner;
        if let Some([more]) = controls {
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(egui::Id::new("test-session-more"), more.rect));
            let menu = egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(220.0);
                self.session_more_menu(ui, index, intent)
            });
            if menu.is_some_and(|menu| menu.inner) { return; }
        }
        let tab = &self.tabs[index];
        if let Some((s, ticket)) = intent {
            let mut runs = intent_runs(s, ticket);
            for command in tab.phase_commands.values() {
                if !runs.iter().any(|c|c.id==command.id) {runs.push(command);}
            }
            runs.sort_by_key(|c|(c.created_unix_ms,c.id));
            let only_current_discussion = runs.iter().all(|run|
                intent_run_stage(run) == "Discussion" && run.session_root() == tab.root);
            let shows_phases = runs.len() > 1 || runs.iter().any(|run|
                matches!(intent_run_stage(run), "Discussion" | "Implementer" | "Reviewer" | "Git Merge" | "Merger"));
            if shows_phases && !only_current_discussion {
                if let Some(run) = self.session_run_controls(ui, s, ticket, &runs, index).cloned() {
                    self.switch_intent_run(index, s, ticket.id, &run);
                }
                return;
            }
        }
        // A rendered phase row already reaches the frame edge, even if it wraps.
        ui.expand_to_include_y(ui.min_rect().bottom() + f32::from(title_only_padding));
    }

    fn session_run_controls<'a>(&self, ui: &mut egui::Ui, snapshot: &Snapshot, ticket: &Ticket,
        runs: &[&'a RunnerCommand], tab_index: usize,
    ) -> Option<&'a RunnerCommand> {
        let tab = &self.tabs[tab_index];
        let (root, selected) = (tab.root, tab.selected_execution);
        let working_color = self.header_tab_status(tab_index).color;
        let mut choice = None;
        ui.horizontal_wrapped(|ui| {
            for role in ["Orchestrator", "Discussion", "Implementer", "Reviewer", "Git Merge", "Merger"] {
                let group: Vec<_> = runs.iter().copied().filter(|run| intent_run_stage(run) == role).collect();
                let Some(latest) = group.last() else { continue; };
                let active = group.iter().any(|run| Some(run.id) == selected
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
                let selected_key = group.iter().find(|run| Some(run.id) == selected
                    || (selected.is_none() && run.session_root() == root)).map(|run| key(run));
                let index = attempts.iter().position(|run| Some(key(run)) == selected_key)
                    .unwrap_or_else(|| attempts.iter().position(|run| key(run) == key(latest)).unwrap());
                let label = |index: usize| match role {
                    "Discussion" => format!("{} · {}", crate::tr!("Diskussion"), timestamp(attempts[index].created_unix_ms)),
                    "Implementer" => crate::tr!("Implementierung").into(),
                    "Reviewer" => "Reviewer".into(),
                    "Git Merge" => crate::tr!("Git Merge").into(),
                    "Merger" => crate::tr!("Merger Versuch {}", index + 1),
                    _ => crate::tr!("Versuch {}", index + 1),
                };
                let run = attempts[index];
                let title = match role {
                    "Discussion" => crate::tr!("Diskussion").into(),
                    "Implementer" | "Git Merge" | "Merger" => label(index),
                    _ => role.into(),
                };
                let status = self.run_tab_status(snapshot, ticket.project_id, run, &group, working_color);
                let id = ui.make_persistent_id(("intent-stage-tab", ticket.id, role));
                let (tab, menu) = design::run_tab(ui, id, &title, active, status, attempts.len() > 1, self.factory_flow.motion);
                #[cfg(test)]
                ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-session-role", role)), tab.rect));
                if tab.clicked() && !active {
                    choice = Some(run);
                }
                if let Some(menu) = menu {
                    let popup = egui::Popup::menu(&menu).show(|ui| {
                            for (option_index, run) in attempts.iter().copied().enumerate() {
                                let title = if matches!(role, "Implementer" | "Reviewer" | "Git Merge") {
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
        choice
    }

    fn run_tab_status(&self, snapshot: &Snapshot, project: ProjectId, run: &RunnerCommand,
        group: &[&RunnerCommand], working_color: egui::Color32) -> design::RunTabStatus {
        use design::RunTabStatus::*;
        if !self.online { return Idle; }
        // A live attempt still belongs to this phase while an older attempt is being read.
        if group.iter().any(|c| c.state == CommandState::Accepted
            && !runner_offline_for_command(snapshot, c)
            && [crate::tr!("Wird gestartet"), crate::tr!("In Bearbeitung"), crate::tr!("Wird abgeschlossen")]
                .contains(&session_status(snapshot, c))
            && (c.agent_progress.as_ref().is_none_or(|p| p.phase == AgentPhase::Finalizing)
                || !self.tabs.iter().filter(|tab| tab.root == c.session_root()).any(|tab|
                    tab.statuses.get(&c.id).is_some_and(|status| status.final_scan_complete)
                        || tab.archives.get(&c.id).is_some_and(|entries| conversation::current_turn_ended(entries)))))
        {
            return Working(working_color);
        }
        let root = run.session_root();
        let prompt_blocked = snapshot.questions.iter().any(|q| question_blocks_prompt(q)
            && snapshot.commands.iter().any(|c| c.id == q.command_id && c.session_root() == root));
        let prompt = self.session_prompt_state(project, root, prompt_blocked);
        if prompt.show_composer && prompt.send_blocked.is_none() { Promptable } else { Idle }
    }

    fn session_body(&mut self, ui: &mut egui::Ui, index: usize, height: f32) {
        if !self.session_subagents(ui, index, height) { self.session_body_contents(ui, index, height); }
    }

    fn session_body_contents(&mut self, ui: &mut egui::Ui, index: usize, height: f32) {
        let width = ui.available_width();
        let (_, session_bounds) = ui.allocate_space(egui::vec2(width, height));
        let mut session = ui.new_child(egui::UiBuilder::new().id_salt("session-body").max_rect(session_bounds));
        session.shrink_clip_rect(session_bounds);
        session.painter().rect_filled(session_bounds, 0, egui::Color32::BLACK);
        self.session_content(&mut session, index);
    }

    fn intent_list(&mut self, ui: &mut egui::Ui, index: usize) {
        let tab = &self.tabs[index];
        let selected = tab.intent;
        let root = tab.root;
        let Some(snapshot) = self.snapshot.clone() else { return };
        let selected_detail = selected.and_then(|id| self.task_payloads.get(&id)).cloned();
        let mut tickets = session_intents(&snapshot, root, selected);
        if let Some(ticket) = selected_detail.as_deref().filter(|ticket| !tickets.iter().any(|t| t.id == ticket.id)) {
            tickets.push(ticket);
        }
        let active = session_active_intent(&snapshot, root);
        egui::ScrollArea::vertical().id_salt(("intent-view-list", root)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for ticket in tickets {
                let id = ticket.id;
                let is_selected = selected == Some(id);
                let result = snapshot.task_result_summary(ticket).and_then(|summary| {
                    // Publication receipts are not conversation previews.
                    let preview = if summary.starts_with("[yoloforge:") {
                        summary.split_once("\nAgentenergebnis:\n")?.1.trim()
                    } else {
                        summary
                    };
                    (!preview.is_empty() && !preview.starts_with("[yoloforge:")).then_some(preview)
                });
                let title = task_intent_text(ticket);
                let question = active.filter(|(active_id, _)| *active_id == id).and_then(|(_, question)| question);
                let status = task_display_status(&snapshot, ticket);
                let color = if is_selected || question.is_some() { intent_pill_color(ticket.status) } else { MUTED };
                let row = ui.push_id(id, |ui| {
                    design::selectable_list_row(ui, is_selected, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_top(|ui| {
                            ui.small(crate::tr!("Intent"));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                design::compact_status_pill(ui, status, color, ui.available_width());
                            });
                        });
                        design::ticket_title(ui, design::ListEntryKind::Intent, &ticket.key, &title,
                            egui::FontId::proportional(16.0), ui.available_width())
                            .on_hover_text(result.unwrap_or_else(|| task_intent_source(ticket)));
                    }).response
                }).inner;
                row.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel,
                    ui.is_enabled(), is_selected, format!("{} {title} – {status}", ticket.key)));
                #[cfg(test)]
                ui.data_mut(|data| {
                    data.insert_temp(egui::Id::new(("test-session-intent-sidebar-row", id)), row.rect);
                    data.insert_temp(egui::Id::new(("test-session-intent-sidebar-pill-color", id)), color);
                });
                if row.clicked() && !is_selected {
                    let execution = task_session_command(&snapshot, ticket)
                        .filter(|command| command.session_root() == root).map(|command| command.id);
                    self.tabs[index].select_intent(id, execution);
                }
            }
        });
    }

    fn intent_accept_blocker(&self, snapshot: &Snapshot, ticket: &Ticket) -> Option<&'static str> {
        let path = format!("/v1/tasks/{}/action", ticket.id);
        design::offline(self.online)
            .or(design::incompatible(!server_supports(snapshot, INTENT_ACTION_CAPABILITY)))
            .or(design::pending(self.settings.pending.iter().any(|r| r.server == self.server && r.path == path)))
    }

    fn accept_intent(&mut self, ticket: &Ticket) {
        self.write(intent_action_label(IntentAction::Accept), "POST", format!("/v1/tasks/{}/action", ticket.id),
            json!(RunIntentAction { request_id: RequestId::new(), expected_revision: ticket.revision,
                action: IntentAction::Accept }));
    }

    pub(crate) fn intent_accept_button(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot, ticket: &Ticket) {
        if !ticket.status.permits("accept") { return; }
        let response = design::intent_card_pill_action(ui, egui_phosphor::regular::CHECK,
            intent_action_label(IntentAction::Accept), self.intent_accept_blocker(snapshot, ticket));
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-intent-accept", ticket.id)), response.rect));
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

    fn session_more_menu(&mut self, ui: &mut egui::Ui, index: usize, intent: Option<(&Snapshot, &Ticket)>) -> bool {
        let root = self.tabs[index].root;
        let project = self.tabs[index].project;
        if let Some(direct) = self.tabs[index].direct_id.and_then(|id|self.snapshot.as_ref()?.directs.iter().find(|d|d.id==id)).cloned() {
            crate::directs::finish_menu(ui,self,&direct);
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
            self.intent_accept_menu(ui, s, ticket);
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
                        IntentAction::Accept => unreachable!("handled as a separate menu item"),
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
        if let Some(ticket) = discussion {
            if intent.is_some() { ui.separator(); }
            self.discussion_menu_actions(ui, root, ticket);
        } else if takeover || manual {
            if intent.is_some() { ui.separator(); }
            self.manual_session_action(ui, root, manual);
        } else if intent.is_none() {
            ui.label(crate::tr!("Keine weiteren Aktionen verfügbar."));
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
        if active_questions.into_iter().any(|q| selected.is_none_or(|id| q.command_id == id)
            && needs_answer(q) && !question_under_automation(q) && !self.question_answer_pending(q)) {
            return false;
        }
        if self.session_prompt_pending(index) || tab.discussion_after.is_some() { return true; }
        if tab.direct_id.and_then(|id| s.directs.iter().find(|d| d.id == id)).is_some_and(|d|
            d.root_command_id.is_none() && d.current_command_id.is_some() && !d.preparation_failed) {
            return true;
        }
        if s.session_closures.iter().any(|closure| closure.root_command_id == tab.root) { return false; }
        let Some(command) = s.deferred_manual_turns.iter().rev().chain(s.commands.iter().rev()).find(|c|
            c.kind == CommandKind::RunAgent && c.session_root() == tab.root && selected.is_none_or(|id| c.id == id))
        else { return false; };
        if s.runtime_terminations.iter().any(|t| t.command_id == command.id && t.state == TerminationState::Stopped) {
            return false;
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
            Some(AgentPhase::WaitingInput) if !s.questions.iter().any(|q| q.command_id == command.id) => return false,
            _ => {}
        }
        if tab.statuses.get(&command.id).is_some_and(|status| status.final_scan_complete) { return false; }
        // A native follow-up may be accepted while the same command still shows
        // the previous turn's terminal archive event.
        let queued_followup = selected.is_none() && self.queued_session_prompts
            .range((tab.root, 0)..=(tab.root, u64::MAX)).any(|(_, (_, execution, prompt))| {
                *execution == Some(command.id) && prompt.native_message_id.as_ref()
                    .is_some_and(|id| !tab.message_positions.contains_key(id))
            });
        queued_followup || tab.archives.get(&command.id).is_none_or(|entries| !conversation::current_turn_ended(entries))
    }

    fn session_content(&mut self, ui: &mut egui::Ui, index: usize) {
        let root = self.tabs[index].root;
        let project = self.tabs[index].project;
        let direct_id = self.tabs[index].direct_id;
        let direct = direct_id.and_then(|id|
            self.snapshot.as_ref()?.directs.iter().find(|d| d.id == id)).cloned();
        let active_questions = self.snapshot.as_ref().map(|s| s.questions.iter().filter(|q|
            question_blocks_prompt(q) && self.tabs[index].has_question(s, q)
        ).map(|q| self.tabs[index].question_details.get(&q.id)
            .filter(|full| full.update_seq == q.update_seq && full.state == q.state)
            .unwrap_or(q).clone()).collect::<Vec<_>>()).unwrap_or_default();
        // The single composer answers one question at a time; don't let a queued
        // answer prevent the user from answering the next open question.
        let composer_question = active_questions.iter()
            .filter(|q| crate::dialogs::session_question_fields(q).is_some())
            .min_by_key(|q| (!needs_answer(q), q.id));
        let prompt_blocked = !active_questions.is_empty();
        let awaiting_session = self.tabs[index].awaiting_session;
        let implementation_wait=self.tabs[index].implementation_after.is_some();
        let waiting_intent = self.tabs[index].intent.filter(|_| awaiting_session||implementation_wait).and_then(|id| {
            let s = self.snapshot.as_deref()?;
            Some((s, self.ticket_for_view(s, id)?))
        });
        let target_started=implementation_wait&&waiting_intent.is_some_and(|(s,ticket)|
            ticket.execution_command.and_then(|id|s.commands.iter().find(|c|c.id==id))
                .is_some_and(|c|c.kind==CommandKind::RunAgent&&c.state==CommandState::Accepted));
        let transition_note=if self.queued_session_prompts.range((root, 0)..=(root, u64::MAX))
            .any(|(_, (intent, _, _))| intent.is_some()) && implementation_wait {
            crate::tr!("Folgeprompt eingereiht. Warte auf die Implementer-Session …")
        } else if target_started {
            crate::tr!("Der Implementierungsverlauf wird geladen. Die Diskussion bleibt sichtbar.")
        } else {crate::tr!("Die Umsetzung wird vorbereitet. Der Diskussionsverlauf bleibt sichtbar.")};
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
        let initial_prompt = waiting_intent.filter(|_|awaiting_session).map(|(_, ticket)| conversation::SubmittedPrompt::new(
            task_intent_source(ticket), ticket.images.iter().map(|i| i.name.as_str())
                .chain(ticket.files.iter().map(|f| f.name.as_str()))));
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
            conversation::execution_outcome(shown, &archived, published)
        });
        let mut footer = crate::dialogs::SessionPromptFooter::default();
        let discussion_decision=self.discussion_ticket(root).filter(|id|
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
        // A second layout pass must not replay interaction with the question or composer.
        let passive_frame = ui.input(|input| !input.pointer.any_down()
            && input.events.iter().all(|e| matches!(e, egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_))));
        let merger_tab=self.tabs[index].merger;
        let panel_id = ui.make_persistent_id(("session-prompt", root));
        let footer_height = crate::dialogs::SessionPromptFooter::ROW_HEIGHT + conversation::SURFACE_INSET.sum().y + 8.0;
        let previous_height = egui::containers::panel::PanelState::load(ui.ctx(), panel_id)
            .map_or(footer_height, |state| state.rect.height());
        let _panel = egui::TopBottomPanel::bottom(panel_id)
                .default_height(footer_height)
                .show_separator_line(false)
                .frame(egui::Frame::new().inner_margin(egui::Margin { bottom: 8, ..egui::Margin::ZERO }))
                .show_inside(ui, |ui| {
                    let direct_prompt = direct.as_ref().and_then(|direct|
                        crate::directs::tab_controls(ui, self, index, direct, prompt_blocked, &mut footer));
                       if let Some(question) = composer_question {
                           ui.push_id(root, |ui| crate::dialogs::session_question_prompt(ui, self, root, question, &mut footer));
                      } else if merger_tab {
                          return crate::project_merger_view::composer(ui,self,index,&mut footer);
                      } else if awaiting_session && !show_composer {
                         let blocked = design::offline(self.online)
                             .unwrap_or(crate::tr!("Senden ist erst nach dem Start der OpenCode-Session möglich."));
                         ui.push_id(root, |ui| crate::dialogs::waiting_session_prompt(ui, root, &mut footer, blocked));
                      } else if direct_id.is_none() {
                        let mut composer = self.session_prompts.remove(&root)
                            .unwrap_or_else(|| crate::dialogs::TaskDialog::session(self, project, root));
                        let submitted = ui.push_id(root, |ui| composer.show_session_prompt(ui, self, send_blocked, &mut footer)).inner;
                        self.session_prompts.insert(root, composer);
                        return submitted;
                    }
                    footer.ensure_visible(ui);
                    direct_prompt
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
        let working = starting || self.session_working(index, &active_questions)
            || self.tabs[index].merger && self.tabs[index].merger_prompt_request.is_some();
        let jump_to_end = std::mem::take(&mut self.tabs[index].scroll_to_end);
        let history_prepended = std::mem::take(&mut self.tabs[index].history_prepended);
        let tab = &self.tabs[index];
        if implementation_wait {
            ui.colored_label(MUTED,transition_note);
        }
        let mut entries = conversation::ordered_messages(tab.archives.iter()
            .filter(|(id,_)|tab.archive_in_phase(self.snapshot.as_deref(),**id))
            .flat_map(|(id, values)| values.iter().map(move |entry| (*id, entry.clone()))),
            tab.show_versions, Some(&tab.message_positions));
        if !tab.show_versions {
            conversation::fold_turn_outcomes(&mut entries);
            conversation::fold_publication_into_footer(&mut entries, self.snapshot.as_deref());
            if let Some(snapshot) = self.snapshot.as_deref() {
                conversation::restore_manual_prompt_history(&mut entries, snapshot, root);
            }
        }
        if let Some((command, ticket)) = self.snapshot.as_ref().and_then(|s| {
            let command = viewed_execution(s, root, tab.selected_execution)?;
            let ticket = s.tickets.iter().find(|t| t.execution_command == Some(command.id)
                || tab.intent == Some(t.id))?;
            Some((command, ticket))
        }).filter(|(c, _)| c.state == CommandState::Failed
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
        let follow = tab.follow && !awaiting_session;
        let show_versions = tab.show_versions;
        let archive_loading = tab.loading.values().any(|(_, mode)| *mode == crate::backend::ArchiveRead::Latest);
        let archive_failed = !tab.archive_errors.is_empty();
        let loading_older = tab.loading.values().any(|(_, mode)| matches!(mode, crate::backend::ArchiveRead::Older(_)));
        let older = self.snapshot.as_ref().and_then(|s| tab.older_archive(s));
        let older_blocked = design::offline(self.online).or(older.filter(|(id, _)| tab.loading.contains_key(id))
            .map(|_| crate::tr!("OpenCode-Verlauf wird geladen …")));
        let mut rows = conversation::transcript_rows_with_history(entries, self.snapshot.as_deref(), root, None,
            &tab.question_details);
        rows.retain(|row| !matches!(row, conversation::TranscriptRow::Question(q) if question_blocks_prompt(q)));
        if merger_tab {
            rows=conversation::interleave_factory_steps(rows,crate::project_merger_view::timeline_steps(tab));
        }
        let mut submitted = self.submitted_session_prompts(index);
        if self.tabs[index].merger {submitted.extend(crate::project_merger_view::pending_entries(self,index));}
        let restored = if submitted.is_empty() {
            self.queued_session_entries(index)
        } else {
            vec![]
        };
        let tab = &self.tabs[index];
        for id in std::iter::once(tab.root).chain(tab.direct_id.filter(|id| *id != tab.root)) {
            for (&(_, request), prompt) in self.rejected_session_prompts.range((id, 0)..=(id, u64::MAX)) {
                submitted.insert(request, (prompt.clone(), RED));
            }
        }
        let empty = !awaiting_session && self.online && !prompt_blocked && rows.is_empty() && !working
            && (direct_id.is_none() || direct.as_ref().is_some_and(|d| d.state == factory_protocol::directs::DirectState::Open))
            && outcome.is_none() && submitted.is_empty() && restored.is_empty();
        let list_key = format!("archive/{root}");
        let mut list = self.take_list(
            &list_key,
            hash_of(
                rows
                    .iter()
                    .map(conversation::TranscriptRow::key)
                    .collect::<Vec<_>>(),
            ),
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
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("session-archive", root))
            .scroll_source(egui::scroll_area::ScrollSource {
                drag:false,mouse_wheel:!history_prepended,..Default::default()
            })
            // egui applies the stored offset even on a disabled scroll axis.
            .horizontal_scroll_offset(0.0)
            .auto_shrink([false, false])
            .animated(!history_prepended && !jump_to_end && !selecting)
            .stick_to_bottom(follow && !selecting);
        let mut display_rows = conversation::display_rows(&rows, show_versions);
        if matches!(display_rows.last(), Some(conversation::DisplayRow::Thinking(_)))
            && (!submitted.is_empty() || !restored.is_empty() || !active_questions.is_empty()
                || outcome.is_some() && !working && !prompt_blocked)
        {
            display_rows.pop();
        }
        let anchor_id = ui.make_persistent_id(("session-history-anchor", root));
        let prior_anchor = if history_prepended && !jump_to_end {
            ui.data(|data| data.get_temp::<Option<(egui::Id, f32)>>(anchor_id)).flatten()
        } else { None };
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
                load_older = conversation::older_history_control(ui, loading_older, older_blocked);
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
                prompt.show(ui, conversation::PENDING_PROMPT_MARKER);
                let height = conversation::line_height(ui);
                ui.add_space(height);
            }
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
                    next_anchor = Some((display_rows[index].anchor_key(show_versions), top - visible.top()));
                }
                1
            });
            let has_tail = outcome.is_some() || !submitted.is_empty() || !restored.is_empty();
            let outcome = outcome.filter(|_| !working && !prompt_blocked);
            // A completed turn belongs before any subsequently submitted input.
            if let Some(outcome) = outcome {
                outcome.show(ui, self);
            }
            for (id, (prompt, color)) in submitted {
                let height = conversation::line_height(ui);
                ui.add_space(height);
                let response = ui.push_id(("submitted-prompt", id), |ui| prompt.show(ui, color)).inner;
                if Some(id) == new_prompt { response.scroll_to_me(Some(egui::Align::BOTTOM)); }
            }
            for (prompt, color) in restored {
                let height = conversation::line_height(ui);
                ui.add_space(height);
                prompt.show(ui, color);
            }
            for question in &active_questions {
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
        footer.paint(starting || self.session_working(index, &active_questions)
            || merger_tab && self.tabs[index].merger_prompt_request.is_some());
        // Status lives inside the empty viewport without reserving layout space.
        // Background polls must not move the transcript or change its height.
        // After a failure the toast reports the retry. Don't flash the initial
        // loading indicator on and off on each automatic retry.
        let direct_loading = direct_id.is_some() && direct.is_none();
        if direct_loading || (empty && !archive_failed) {
            let mut status = ui.new_child(egui::UiBuilder::new()
                .max_rect(scroll.inner_rect.shrink(12.0)));
            status.set_clip_rect(ui.clip_rect().intersect(scroll.inner_rect));
            if archive_loading || direct_loading {
                status.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.colored_label(MUTED, crate::tr!("OpenCode-Verlauf wird geladen …"));
                });
            } else {
                status.centered_and_justified(|ui| {
                    ui.colored_label(MUTED, crate::tr!("Starte mit prompten ..."));
                });
            }
        }
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-opencode-scroll"), (scroll.id, scroll.inner_rect)));
        if toggled_activity {
            // Keep the clicked group in view instead of following a new bottom.
            self.tabs[index].follow = false;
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
        if !awaiting_session && !toggled_activity && over_transcript && wheel != 0.0 {
            self.tabs[index].follow = scroll.state.offset.y + scroll.inner_rect.height()
                >= scroll.content_size.y - 4.0;
        }
        // egui updates the sticky offset after laying out the transcript. When a
        // background refresh changes its height, don't present the pass drawn at
        // the old offset (which can briefly push the open question out of view).
        let end = (scroll.content_size.y - scroll.inner_rect.height()).max(0.0);
        if follow && passive_frame && !history_prepended && !toggled_activity && new_prompt.is_none()
            && (scroll.state.offset.y - end).abs() <= 0.5
            && (scroll.state.offset.y - scroll.inner).abs() > 0.5
        {
            ui.ctx().request_discard("keep the OpenCode transcript pinned to the end");
            if !ui.ctx().will_discard() { ui.ctx().request_repaint(); }
        }
        self.put_list(list_key, list);
        ui.data_mut(|data| data.insert_temp(anchor_id, next_anchor));
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-opencode-row-positions"), row_positions));
        if load_older { self.load_older_archive(index); }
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

    fn manual_session_action(&mut self, ui: &mut egui::Ui, root: CommandId, manual: bool) {
        let path = format!("/v1/commands/{root}/manual");
        let supported = self.snapshot.as_ref().is_some_and(|s| server_supports(s, MANUAL_SESSION_CAPABILITY));
        let pending = self.settings.pending.iter().any(|r| r.server == self.server && r.path == path);
        let has_snapshot = self.snapshot.as_ref().and_then(|s| s.commands.iter().rev().find(|c| c.session_root() == root))
            .is_some_and(|c| c.state == CommandState::Succeeded
                && matches!(&c.result, Some(CommandOutput::Agent { agent })
                    if agent.summary.lines().next() == Some(PUBLICATION_PREPARED_PREFIX)));
        let label = if manual { crate::tr!("An Factory übergeben") } else { crate::tr!("Session übernehmen") };
        let state_blocked = self.snapshot.as_ref().and_then(|s| s.tickets.iter().find(|t|
            t.execution_command.is_some_and(|id| s.commands.iter().any(|c| c.id == id && c.session_root() == root))))
            .filter(|t| !t.status.permits(if manual { "handoff" } else { "manual" }))
            .map(|_| crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."));
        let blocked = design::offline(self.online).or(design::incompatible(!supported)).or(design::pending(pending))
            .or(state_blocked)
            .or_else(|| self.session_chat_blocker(root))
            .or((manual && !self.manual_session_idle(root)).then_some(crate::tr!("In dieser Session läuft noch ein Auftrag.")))
            .or((manual && !has_snapshot).then_some(crate::tr!("Für die Übergabe muss ein OpenCode-Prompt erfolgreich abgeschlossen sein.")));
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
                let names = ticket.images.iter().map(|image| image.name.as_str())
                    .chain(ticket.files.iter().map(|file| file.name.as_str()));
                let failed = ticket.status == TicketState::Cancelled || ticket.execution_command.is_some_and(|id|
                    self.snapshot.as_ref().is_some_and(|s| s.commands.iter().any(|c| c.id == id && c.state == CommandState::Failed)));
                rows.insert(request, (conversation::SubmittedPrompt::new(ticket.prompt.as_deref().unwrap_or_default(), names),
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
                let Some(spec) = cmd.agent_spec.as_ref().filter(|spec| spec.manual_turn) else { continue; };
                let id = agent_message_id(cmd.id);
                if !archived.contains(id.as_str()) {
                    result.push((conversation::SubmittedPrompt::from_agent(spec), conversation::PENDING_PROMPT_MARKER));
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
                    .button(crate::tr!("Ungeklärte Container-Steuerung wiederholen …"))
                    .clicked()
                {
                    self.dialog = Some(Dialog::form(crate::tr!("Container-Steuerung abgleichen"), crate::tr!("Nur die bereits bestätigte Containeridentität verwenden. Kein blinder Neustart und kein Umgehen ungeklärter Ausführung."), "POST", format!("/v1/streams/{}/control/retry", w.id), json!(RetryControl { request_id: RequestId::new(), expected_revision: w.revision, previous_request: control.request_id, expected_proof: proof.clone(), reason: String::new() })));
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
        Page::Tasks=>vec![(n.intents,BLUE,TaskBucket::Current.title()),(n.drafts,MUTED,TaskBucket::Draft.title())],
        Page::Questions=>vec![(n.questions,AMBER,crate::tr!("Fragen")),
            (n.problems,AMBER,crate::tr!("Probleme")),(n.discussions,AMBER,crate::tr!("Diskussion")),
            (usize::from(n.sync_attention),AMBER,crate::tr!("Projektstand nicht synchronisiert"))],
        Page::Sessions=>vec![(n.working_sessions,BLUE,crate::tr!("Arbeitende Sessions"))],
        Page::ProjectActivity=>vec![(n.activity_working,BLUE,"Working"),(n.activity_open,AMBER,crate::tr!("Offen"))],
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

fn project_navigation_badges_with_archive(
    s: &Snapshot, project: ProjectId, page: Page,
    manually_archived: &std::collections::BTreeSet<CommandId>,
    archived_intents: &std::collections::BTreeSet<TicketId>,
) -> (Vec<(usize, egui::Color32)>, String) {
    let now = crate::overview::now_ms();
    let mut badges = [GREEN, BLUE, crate::app::PURPLE, AMBER, RED, MUTED].map(|color| (0, color));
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
            .filter_map(|t| match task_bucket(s, t) {
                bucket @ TaskBucket::Current => Some((bucket.title(), BLUE)),
                bucket @ TaskBucket::Draft => Some((bucket.title(), MUTED)),
                TaskBucket::Archive => None,
            }).for_each(&mut count),
        Page::Questions => {
            if s.project_sync.get(&project).is_some_and(|state| !state.conflict.is_empty() || !state.blocked.is_empty()) {
                count((crate::tr!("Projektstand nicht synchronisiert"), AMBER));
            }
            for _ in inbox_discussions(s, project).iter().filter(|d| d.open) {
                count((crate::tr!("Diskussion"), AMBER));
            }
            for _ in question_task_groups(s, project, false).iter()
                .filter(|group| group.questions.iter().any(inbox_question)) {
                count((crate::tr!("Fragen"), AMBER));
            }
            for _ in inbox_problems(s, project) {
                count((crate::tr!("Probleme"), AMBER));
            }
        }
        Page::Sessions => {
            let working = |c: &RunnerCommand| {
                working_session_command(s, c.session_root(), Some(c.id)).is_some()
            };
            for _ in sessions_for_page(s, project, page).iter()
                .filter(|c| !session_archived_for_page(s, c, page, now, manually_archived) && working(c))
            {
                count((crate::tr!("Arbeitende Sessions"), BLUE));
            }
            for _ in s.directs.iter()
                .filter(|d| d.project_id == project && !d.release_agent && d.state != factory_protocol::directs::DirectState::Archived)
                .filter(|d| d.current_command_id.and_then(|id| s.commands.iter().find(|c| c.id == id))
                    .is_some_and(working))
            {
                count((crate::tr!("Arbeitende Sessions"), BLUE));
            }
        }
        Page::ProjectActivity | Page::Orchestrator | Page::Supervisor | Page::Reviewer | Page::Memorizer | Page::Merger => {
            sessions_for_page(s, project, page).iter()
                .filter(|c| !session_archived_for_page(s, c, page, now, manually_archived))
                .map(|c| session_list_pill(s, page, c, None))
                .for_each(&mut count);
        }
        _ => {}
    }
    let hint = statuses.into_iter().map(|(status, n)| format!("{n} × {status}"))
        .collect::<Vec<_>>().join("\n");
    (badges.into_iter().filter(|(n, _)| *n > 0).collect(), hint)
}

fn question_group_progress(group: &QuestionTaskGroup<'_>) -> (usize, usize) {
    group.questions.iter().fold((0, 0), |(total, answered), q| {
        let fields = question_field_count(q).max(1);
        (total + fields, answered + if q.state == QuestionState::Answered { fields } else { 0 })
    })
}

fn question_group_pill(total: usize, answered: usize) -> (&'static str, egui::Color32) {
    if answered == total { (crate::tr!("Beantwortet"), GREEN) }
    else if answered > 0 { (crate::tr!("Teilweise beantwortet"), AMBER) }
    else { (crate::tr!("Unbeantwortet"), AMBER) }
}

fn session_list_pill(s: &Snapshot, page: Page, c: &RunnerCommand, last_task: Option<&Ticket>) -> (&'static str, egui::Color32) {
    let page = if page == Page::Sessions { session_role_page(c) } else { page };
    if page == Page::Sessions && !session_closed(s, c) {
        if let Some(ticket) = last_task {
            let status = task_display_status(s, ticket);
            return (status, intent_pill_color(ticket.status));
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
    let status = task_display_status(snapshot, ticket);
    let color = intent_pill_color(ticket.status);
    let angle = analysis_gear_angle(ui, animate && color == BLUE);
    design::badge_frame(color.gamma_multiply(0.15)).show(ui, |ui| {
        ui.spacing_mut().interact_size.y = 0.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (_, rect) = ui.allocate_space(egui::vec2(12.0, 12.0));
            design::paint_status_icon(ui, rect.center(), 12.0, color, Some(angle));
            ui.label(RichText::new(status).color(color).strong());
        });
    });
}

pub(crate) fn intent_pill_color(state: TicketState) -> egui::Color32 {
    match state.pill_status() {
        "ready" => GREEN,
        "working" => BLUE,
        "technical" => crate::app::PURPLE,
        "user" => AMBER,
        "error" => RED,
        "inactive" => MUTED,
        status => unreachable!("Invalid pill status: {status}"),
    }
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
        crate::tr!("Wartet auf Ausführungsumgebung")].contains(&status) { crate::app::PURPLE }
    else if [crate::tr!("Offen"),crate::tr!("Braucht Antwort"),
        crate::tr!("Antwort erforderlich"),crate::tr!("Unbeantwortet"),crate::tr!("Teilweise beantwortet"),
        crate::tr!("Diskussion: Antwort benötigt"),crate::tr!("Diskussion: Entscheidung benötigt"),
        crate::tr!("Diskussion: Umsetzung einreihen"),crate::tr!("Warten auf Abnahme")].contains(&status) { AMBER }
    else if [crate::tr!("Bereit"),crate::tr!("Fertig"),crate::tr!("Abgeschlossen"),
        crate::tr!("Beantwortet"),crate::tr!("Synchron"),crate::tr!("Verbunden")].contains(&status) { GREEN }
    else { BLUE }
}

pub(crate) fn status_color(status: &str) -> egui::Color32 {
    if [crate::tr!("Fehlgeschlagen"), crate::tr!("Git Merge fehlgeschlagen"), crate::tr!("Abgebrochen"), crate::tr!("Übernahme blockiert")].contains(&status) { RED }
    else if [
        crate::tr!("Braucht Antwort"), crate::tr!("Diskussion: Antwort benötigt"), crate::tr!("Diskussion: Entscheidung benötigt"), crate::tr!("Diskussion: Umsetzung einreihen"), crate::tr!("Blockiert"), crate::tr!("Factory prüft den OpenCode-Lauf"),
        crate::tr!("Wartet auf OpenCode"), crate::tr!("OpenCode-Modell prüfen"), crate::tr!("Wartet auf Ausführungsumgebung"),
        crate::tr!("Runner offline"), crate::tr!("Orchestrator · Runner offline"),
        crate::tr!("Unterbrochen"), crate::tr!("Pause angefordert – wartet auf Runner"),
        crate::tr!("Stopp nicht nachgewiesen – Runner-Verbindung prüfen"), crate::tr!("Beendigung ungeklärt"),
        crate::tr!("Offen"), crate::tr!("Abgelehnt"), crate::tr!("Ungeklärt"),
        crate::tr!("Antwort erforderlich"), crate::tr!("Antwort abgelehnt · erneut prüfen"),
        crate::tr!("Wartet auf Wiederholung"), crate::tr!("Orchestrator wartet"), crate::tr!("Zustellung ungeklärt"),
        crate::tr!("Merger-Wiederaufnahme braucht einen neueren Runner"),
        crate::tr!("Runner unterstützt Merger nicht"), crate::tr!("Runner unterstützt Git Merge nicht"),
        crate::tr!("Projekt pausiert"), crate::tr!("Verteilung pausiert"),
    ].contains(&status) { AMBER }
    else if [
        crate::tr!("In Bearbeitung"), crate::tr!("Wird gestartet"), crate::tr!("Abgeschlossen"),
        crate::tr!("Fertig"),
        crate::tr!("Wartend"), crate::tr!("Wartet auf Runner"), crate::tr!("Wartet auf Session"),
        crate::tr!("Wartet auf Start"), crate::tr!("Merger wartet auf Runner"), crate::tr!("Git Merge wartet auf Runner"), crate::tr!("Warten auf Session"),
    ].contains(&status) { GREEN }
    else if [
        crate::tr!("Eingereiht"), crate::tr!("Antwort gespeichert – wartet auf OpenCode"), crate::tr!("Merger eingereiht"), crate::tr!("Git Merge eingereiht"),
        crate::tr!("Wird vorbereitet"), crate::tr!("Orchestrator prüft"), crate::tr!("Wird abgeschlossen"),
        crate::tr!("Wird fortgesetzt"), crate::tr!("In Validierung"), crate::tr!("Review"),
        crate::tr!("Dispatching"), crate::tr!("Initialisiere OpenCode"), crate::tr!("Implementieren"),
        crate::tr!("Mergen"), crate::tr!("Git Merge läuft"), crate::tr!("Warten auf Merger"),
    ].contains(&status) { BLUE }
    else { MUTED }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LogSource {
    Gui,
    Factory,
    Runner(RunnerId),
}

fn log_event_source(event: &FactoryEvent) -> LogSource {
    let payload = &event.payload;
    // Pending/created commands show Factory scheduling, not runner activity.
    if event.kind == "command.updated" && matches!(payload["state"].as_str(), Some("accepted" | "succeeded" | "failed")) {
        if let Some(id) = payload.get("runner_id").and_then(|value| serde_json::from_value(value.clone()).ok()) {
            return LogSource::Runner(id);
        }
    }
    LogSource::Factory
}

fn log_event_message(event: &FactoryEvent) -> String {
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
