use super::*;
use factory_protocol::subagents::*;

fn merge_window(
    root: CommandId,
    old: Option<SubagentWindow>,
    mut page: SubagentWindow,
    older: bool,
) -> SubagentWindow {
    if let Some(old) = old {
        page.history.positions.extend(old.history.positions);
        let entries = old
            .history
            .entries
            .into_iter()
            .chain(page.history.entries)
            .map(|entry| (root, std::sync::Arc::new(entry)))
            .collect::<Vec<_>>();
        let positions = entries
            .iter()
            .filter_map(|(_, entry)| {
                Some((
                    entry.message["id"].as_str()?.to_owned(),
                    page.history
                        .positions
                        .get(&entry.sequence)
                        .copied()
                        .unwrap_or(entry.sequence),
                ))
            })
            .collect();
        page.history.entries =
            conversation::ordered_messages(entries.into_iter(), false, Some(&positions))
                .into_iter()
                .map(|(_, entry)| (*entry).clone())
                .collect();
        if !older {
            page.history.next_before = old.history.next_before;
        }
        page.files.extend(old.files);
        page.files.sort_by(|a, b| {
            (&a.file.message_id, &a.file.uri).cmp(&(&b.file.message_id, &b.file.uri))
        });
        page.files
            .dedup_by(|a, b| a.file.message_id == b.file.message_id && a.file.uri == b.file.uri);
    }
    page
}

impl App {
    pub(crate) fn navigation_command(&self, index: usize) -> Option<CommandId> {
        let tab = &self.tabs[index];
        let snapshot = self.snapshot.as_deref()?;
        if !server_supports(snapshot, CAPABILITY) {
            return None;
        }
        if let Some(direct) = tab
            .direct_id
            .and_then(|id| snapshot.directs.iter().find(|d| d.id == id))
        {
            return direct.root_command_id;
        }
        let current = tab
            .intent
            .and_then(|id| {
                snapshot
                    .tickets
                    .iter()
                    .find(|t| t.id == id)?
                    .execution_command
            })
            .and_then(|id| snapshot.commands.iter().find(|c| c.id == id))
            .or_else(|| viewed_execution(snapshot, tab.root, tab.selected_execution))?;
        (current.kind == CommandKind::RunAgent && current.state != CommandState::Pending)
            .then(|| current.session_root())
    }

    pub(super) fn subagent_read(&mut self, view: &mut SubagentView, child: bool, path: String) {
        if view.request.is_some() || !self.online {
            return;
        }
        let id = self.next_request;
        self.next_request += 1;
        self.in_flight.insert(id);
        self.backend
            .request(id, "GET".into(), path.clone(), serde_json::Value::Null);
        view.request = Some((id, child, path));
    }

    pub(super) fn session_subagents(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        height: f32,
    ) -> bool {
        let Some(command) = self.navigation_command(index) else {
            return false;
        };
        let owner = (self.server.to_string(), command);
        let mut view = std::mem::take(&mut self.subagents);
        if let Some((id, child, path)) = view.request.clone() {
            if let Some(result) = self.responses.remove(&id) {
                view.request = None;
                if view.owner.as_ref() == Some(&owner) {
                    let result = result.map_err(|e| e.message).and_then(|value| {
                        if child {
                            serde_json::from_value::<SubagentWindow>(value).map(|page| {
                                let id = path
                                    .split("/subagents/")
                                    .nth(1)
                                    .unwrap_or("")
                                    .split('?')
                                    .next()
                                    .unwrap_or("")
                                    .to_owned();
                                let old = view.pages.remove(&id).or_else(|| {
                                    (view.selected.as_ref() == Some(&id))
                                        .then(|| view.page.take())
                                        .flatten()
                                });
                                let page =
                                    merge_window(command, old, page, path.contains("?before="));
                                if view.selected.as_ref() == Some(&id) {
                                    view.page = Some(page.clone());
                                }
                                view.pages.insert(id, page);
                            })
                        } else {
                            serde_json::from_value::<SubagentPage>(value).map(|mut page| {
                                if view.list.is_some() {
                                    if let Some(old) = view.list.take() {
                                        page.entries.extend(old.entries);
                                        page.entries
                                            .sort_by(|a, b| a.session_id.cmp(&b.session_id));
                                        page.entries.dedup_by(|a, b| a.session_id == b.session_id);
                                    }
                                }
                                view.list = Some(page);
                            })
                        }
                        .map_err(|e| e.to_string())
                    });
                    match result {
                        Ok(()) => {
                            view.read_failed = false;
                            view.retry = None;
                        }
                        Err(error) => {
                            view.retry = Some((child, path));
                            view.read_failed = true;
                            view.refresh_after =
                                Some(std::time::Instant::now() + std::time::Duration::from_secs(8));
                            self.action_errors.push((crate::overview::now_ms(), error));
                            if self.action_errors.len() > 50 {
                                self.action_errors.remove(0);
                            }
                        }
                    }
                }
            }
        }
        if view.owner.as_ref() != Some(&owner) {
            let request = view.request;
            view = SubagentView {
                owner: request.is_none().then_some(owner),
                request,
                ..Default::default()
            };
        }
        let key = conversation::navigation_key(command);
        let path = format!("/v1/commands/{command}/subagents");
        let action = ui.ctx().data_mut(|d| {
            let action = d.get_temp::<conversation::NavigationAction>(key.with("action"));
            d.remove::<conversation::NavigationAction>(key.with("action"));
            action
        });
        if let Some(action) = action {
            match action {
                conversation::NavigationAction::Select(selected) => {
                    if let (Some(id), Some(page)) = (&view.selected, view.page.take()) {
                        view.pages.insert(id.clone(), page);
                    }
                    view.selected = selected;
                    view.page = view
                        .selected
                        .as_ref()
                        .and_then(|id| view.pages.get(id).cloned());
                    view.page_dirty = view.selected.is_some();
                }
                conversation::NavigationAction::Shell(id) => {
                    view.shell = view
                        .list
                        .as_ref()
                        .and_then(|p| p.shells.iter().find(|s| s.id == id).cloned());
                    view.shell_error = None;
                    view.shell_retry_after = None;
                    view.shell_dirty = view.shell.is_some();
                    self.refresh_shell(&mut view, command);
                }
                conversation::NavigationAction::More(cursor) => {
                    self.subagent_read(&mut view, false, format!("{path}?after={cursor}"))
                }
            }
        }
        if let Some((id, requested)) = view.shell_request.clone() {
            if let Some(result) = self.responses.remove(&id) {
                view.shell_request = None;
                if view.shell.as_ref().is_none_or(|s| s.id != requested) {
                    view.shell_dirty = view.shell.is_some();
                } else {
                    match result.map_err(|error| error.message).and_then(|value| {
                        serde_json::from_value::<NativeShell>(value)
                            .map_err(|error| error.to_string())
                    }) {
                        Ok(shell) => {
                            if view
                                .shell
                                .as_ref()
                                .is_some_and(|s| s.id == shell.id && s.revision <= shell.revision)
                            {
                                view.shell = Some(shell);
                            }
                            view.shell_error = None;
                            view.shell_retry_after = None;
                        }
                        Err(error) => {
                            view.shell_error = Some(error);
                            view.shell_dirty = view.shell.is_some();
                            view.shell_retry_after =
                                Some(std::time::Instant::now() + std::time::Duration::from_secs(8));
                        }
                    }
                }
            }
        }
        if view.shell_dirty {
            self.refresh_shell(&mut view, command);
        }
        let now = std::time::Instant::now();
        if view.retry.is_some() {
            if let Some(at) = view.refresh_after.filter(|at| *at > now) {
                ui.ctx().request_repaint_after(at - now);
            }
        }
        if view.request.is_none() && self.online && view.refresh_after.is_none_or(|t| t <= now) {
            if let Some((child, path)) = view.retry.take() {
                self.subagent_read(&mut view, child, path);
            }
        }
        if view.request.is_none() && view.retry.is_none() && !view.read_failed {
            if let Some(cursor) = view.list.as_ref().and_then(|page| page.next_after.clone()) {
                self.subagent_read(&mut view, false, format!("{path}?after={cursor}"));
            }
        }
        if view.request.is_none()
            && view.retry.is_none()
            && !view.read_failed
            && (view.list.is_none() || view.list_dirty)
            && self.online
        {
            view.list_dirty = false;
            self.refresh_shell(&mut view, command);
            self.subagent_read(&mut view, false, path.clone());
        }
        if view.request.is_none() && !view.read_failed && view.page_dirty {
            view.page_dirty = false;
            if let Some(child) = view.selected.clone() {
                self.subagent_read(&mut view, true, format!("{path}/{child}"));
            }
        }
        if let Some(page) = &view.list {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    key,
                    conversation::NavigationControls {
                        page: page.clone(),
                        selected: view.selected.clone(),
                    },
                )
            });
        }
        let handled = view.selected.is_some();
        if handled {
            conversation::session_surface(ui, height, |ui| {
                self.subsession_content(ui, index, command, &mut view)
            });
        }
        self.shell_dialog(ui.ctx(), &mut view);
        self.subagents = view;
        handled
    }

    fn refresh_shell(&mut self, view: &mut SubagentView, root: CommandId) {
        if !self.online || view.shell_request.is_some() {
            return;
        }
        if let Some(at) = view
            .shell_retry_after
            .filter(|at| *at > std::time::Instant::now())
        {
            self.backend
                .context()
                .request_repaint_after(at.saturating_duration_since(std::time::Instant::now()));
            return;
        }
        let Some(shell) = &view.shell else {
            return;
        };
        let id = self.next_request;
        self.next_request += 1;
        self.in_flight.insert(id);
        self.backend.request(
            id,
            "GET".into(),
            format!("/v1/commands/{root}/shells/{}", shell.id),
            serde_json::Value::Null,
        );
        view.shell_request = Some((id, shell.id.clone()));
        view.shell_dirty = false;
        view.shell_retry_after = None;
    }

    fn subsession_content(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        root: CommandId,
        view: &mut SubagentView,
    ) {
        let selected = view.selected.clone().unwrap();
        let child = view
            .list
            .as_ref()
            .and_then(|p| p.entries.iter().find(|s| s.session_id == selected))
            .cloned();
        let questions = self
            .snapshot
            .as_deref()
            .into_iter()
            .flat_map(|s| &s.questions)
            .filter(|q| q.session_id == selected && question_blocks_prompt(q))
            .map(|q| {
                self.tabs[index]
                    .question_details
                    .get(&q.id)
                    .filter(|full| full.update_seq == q.update_seq)
                    .unwrap_or(q)
                    .clone()
            })
            .collect::<Vec<_>>();
        for q in questions.iter().filter(|q| question_metadata_only(q)) {
            self.load_question_details_for_tab(index, q, false);
        }
        let composer =
            crate::intent_history_view::question_for_composer(questions.iter().filter(|q| {
                !question_metadata_only(q) && crate::dialogs::session_question_fields(q).is_some()
            }));
        egui::TopBottomPanel::bottom(egui::Id::new(("subsession-prompt", root)))
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                let mut footer = crate::dialogs::SessionPromptFooter::default();
                footer.navigation_root = Some(root);
                if self.tabs[index].question_details_failed {
                    if let Some(question) = questions.iter().find(|q| question_metadata_only(q)) {
                        ui.colored_label(
                            RED,
                            crate::tr!(
                                "Frage konnte nicht geladen werden. Bitte erneut versuchen."
                            ),
                        );
                        if ui.button(crate::tr!("Erneut versuchen")).clicked() {
                            self.load_question_details_for_tab(index, question, true);
                        }
                    }
                }
                if let Some(q) = composer {
                    crate::dialogs::session_question_prompt(ui, self, root, q, &mut footer);
                } else {
                    crate::dialogs::waiting_session_prompt(
                        ui,
                        root,
                        &mut footer,
                        crate::tr!("Subsessions können nur auf native Rückfragen antworten."),
                    );
                }
                footer.paint(
                    child
                        .as_ref()
                        .is_some_and(|c| c.status.as_deref() == Some("working")),
                );
            });
        if let Some(child) = &child {
            let (status, color, _) = conversation::native_status(child.status.as_deref());
            ui.colored_label(color, format!("{} · {status}", child.title));
            if let Some(start) = child.started_unix_ms {
                ui.label(crate::tr!("Start: {}", timestamp(start)));
            }
            if let Some(end) = child.ended_unix_ms {
                ui.label(crate::tr!("Ende: {}", timestamp(end)));
            }
        }
        let Some(page) = &view.page else {
            if view.request.is_some() {
                crate::skeleton::show(ui, crate::skeleton::Kind::History);
            } else if ui.button(crate::tr!("Erneut versuchen")).clicked() {
                view.page_dirty = true;
            }
            return;
        };
        let sources = self
            .snapshot
            .as_deref()
            .into_iter()
            .flat_map(|s| &s.commands)
            .filter(|c| c.session_root() == root)
            .map(|c| c.id)
            .collect();
        let rows = conversation::transcript_rows_for_sources(
            page.history
                .entries
                .iter()
                .cloned()
                .map(|entry| (root, std::sync::Arc::new(entry)))
                .collect(),
            self.snapshot.as_deref(),
            root,
            None,
            &self.tabs[index].question_details,
            Some(&sources),
        )
        .into_iter()
        .filter(|row| {
            !matches!(row,conversation::TranscriptRow::Question(q) if q.session_id!=selected
                    || composer.is_some_and(|c|c.id==q.id))
        })
        .collect::<Vec<_>>();
        let mut older = None;
        let _scroll = egui::ScrollArea::vertical()
            .id_salt(("native-child", root, &selected))
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: false,
                ..Default::default()
            })
            .show(ui, |ui| {
                if let Some(cursor) = page.history.next_before {
                    if ui.button(crate::tr!("Ältere Einträge laden...")).clicked() {
                        older = Some(cursor);
                    }
                }
                for row in conversation::display_rows(&rows, false) {
                    conversation::show_display_row(ui, self, &row, false, false);
                }
                for asset in &page.files {
                    if ui
                        .button(crate::tr!("Anhang speichern: {}", asset.file.name))
                        .clicked()
                    {
                        self.backend
                            .save_subagent_file(asset.root_command_id, asset.file.clone());
                    }
                }
            });
        #[cfg(test)]
        ui.data_mut(|d| {
            d.insert_temp(
                conversation::navigation_key(root).with(("scroll", &selected)),
                (_scroll.id, _scroll.state.offset.y, _scroll.inner_rect),
            )
        });
        conversation::show_tool_dialog(ui.ctx(), &rows, self.online);
        if let Some(cursor) = older {
            self.subagent_read(
                view,
                true,
                format!("/v1/commands/{root}/subagents/{selected}?before={cursor}"),
            );
        }
    }

    fn shell_dialog(&mut self, ctx: &egui::Context, view: &mut SubagentView) {
        let Some(shell) = view.shell.as_ref() else {
            return;
        };
        let size = design::wide_dialog_content_size(ctx.content_rect().size());
        let modal = egui::Modal::new(egui::Id::new("native-shell-dialog"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
            .show(ctx, |ui| {
                ui.set_width(size.x);
                ui.set_height(size.y);
                let close = design::dialog_header(ui, crate::tr!("Shell"));
                #[cfg(test)]
                ui.data_mut(|d| {
                    d.insert_temp(egui::Id::new("test-native-shell-close"), close.rect)
                });
                let close = close.clicked();
                ui.label(&shell.command);
                ui.label(crate::tr!("Status: {}", shell.status));
                let retry = if let Some(error) = &view.shell_error {
                    ui.colored_label(RED, error);
                    ui.button(crate::tr!("Erneut versuchen")).clicked()
                } else {
                    false
                };
                let output = egui::Frame::new()
                    .fill(egui::Color32::BLACK)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(("native-shell-output", &shell.id))
                            .max_height(ui.available_height())
                            .auto_shrink([false, false])
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                conversation::transcript_style(ui);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&shell.output)
                                            .monospace()
                                            .size(conversation::CLI_FONT_SIZE),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            })
                    });
                #[cfg(test)]
                ui.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new("test-native-shell-output"),
                        output.response.rect,
                    )
                });
                #[cfg(not(test))]
                let _ = output;
                (close, retry)
            });
        #[cfg(test)]
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::new("test-native-shell-dialog"),
                modal.response.rect,
            )
        });
        if modal.inner.1 {
            view.shell_retry_after = None;
            view.shell_dirty = true;
        }
        if modal.inner.0 || modal.should_close() {
            view.shell = None;
            view.shell_dirty = false;
            view.shell_error = None;
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/views/session_navigation.rs"]
mod navigation_tests;
