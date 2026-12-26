use super::*;

impl App {
    pub(super) fn subagent_read(&mut self, view: &mut SubagentView, child: bool, path: String) {
        if view.request.is_some() || !self.online { return; }
        let id = self.next_request;
        self.next_request += 1;
        self.in_flight.insert(id);
        self.backend.request(id, "GET".into(), path.clone(), serde_json::Value::Null);
        view.request = Some((id, child, path));
    }

    pub(super) fn session_subagents(&mut self, ui: &mut egui::Ui, index: usize, height: f32) -> bool {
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
        if view.retry.is_some() && self.online {
            if let Some(at)=view.refresh_after.filter(|at|*at>now) {ui.ctx().request_repaint_after(at-now);}
        }
        if view.request.is_none() && self.online && view.refresh_after.is_none_or(|t| t <= now) {
            if let Some((child, path)) = view.retry.take() {
                self.subagent_read(&mut view, child, path);
            }
        }
        if view.request.is_none() && view.retry.is_none() && !view.read_failed
            && (view.list.is_none() || view.list_dirty) && self.online {
            view.list_dirty=false;
            self.subagent_read(&mut view, false, path.clone());
        }
        if view.request.is_none() && view.retry.is_none() && !view.read_failed && view.page_dirty && self.online {
            view.page_dirty=false;
            if let Some(child)=view.selected.clone() {
                self.subagent_read(&mut view,true,format!("{path}/{child}"));
            }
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
}
