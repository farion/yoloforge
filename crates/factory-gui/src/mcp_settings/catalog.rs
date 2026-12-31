use super::*;

pub fn show_catalog(ui: &mut egui::Ui, app: &mut App, bottom: f32) {
    let mut state = std::mem::take(&mut app.mcp_settings);
    if state.catalog.refresh(ui, app, CATALOG) {
        match state.modal.take() {
            Some(CatalogDialog::Add) => {
                state.new_local = None;
                state.new_remote = state.remote.draft.take();
            }
            Some(CatalogDialog::EditLocal) => state.edit_local = None,
            _ => {}
        }
        state.invalidate_choices(app);
    }
    if state.remote.update(ui, app) {
        if matches!(state.modal, Some(CatalogDialog::Add)) {
            state.new_remote = None;
        }
        state.remote.draft = None;
        state.modal = None;
        state.invalidate_choices(app);
    }
    if let Some((request, id)) = state.delete_remote.as_ref() {
        if let Some(result) = app.responses.remove(request) {
            let id = id.clone();
            state.delete_remote = None;
            match result {
                Ok(value) if value == Value::Bool(true) => {
                    if let Some(entries) = &mut state.remote.entries.saved {
                        entries.retain(|entry| entry.reference.id != id);
                    }
                    state.edit_remote.remove(&id);
                    state.modal = None;
                    state.invalidate_choices(app);
                    app.notice_success(crate::tr!("MCP gelöscht."));
                }
                Err(error) => app.notice_error(error.message),
                _ => app.notice_error(crate::tr!("MCP konnte nicht gelöscht werden.")),
            }
        }
    }
    state.local_probe.update(ui, app);
    let blocked = design::offline(app.online).or(design::pending(state.busy()));
    let has_catalog = state.catalog.saved.is_some() || state.remote.entries.saved.is_some();
    design::section_heading(ui, crate::tr!("MCPs hinzufügen"));
    let add = design::button(
        ui,
        egui::Button::new(crate::tr!("MCP hinzufügen")),
        blocked.or((!has_catalog).then_some(crate::tr!("Lade zuerst den MCP-Katalog."))),
    );
    #[cfg(test)]
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::new("test-mcp-add"), add.rect));
    if add.clicked() {
        state.modal = Some(CatalogDialog::Add);
        state.remote.draft = state.new_remote.take();
        state.remote.status = None;
        state.remote.verified_attempt = None;
    }
    ui.add_space(16.0);
    design::section_heading(ui, crate::tr!("Vorhandene MCPs"));
    let local = state.catalog.saved.clone();
    let remote = state.remote.entries.saved.clone();
    if let Some(entries) = &remote {
        let references: Vec<_> = entries
            .iter()
            .map(|entry| entry.reference.clone())
            .collect();
        state.remote.connections.update(ui, app, &references);
    }
    egui::ScrollArea::vertical()
        .id_salt("existing-mcps")
        .max_height((bottom - ui.cursor().top()).max(0.0))
        .show(ui, |ui| {
            if local.as_ref().is_some_and(|items| items.entries.is_empty())
                && remote.as_ref().is_some_and(Vec::is_empty)
            {
                ui.label(crate::tr!("Noch keine MCPs vorhanden."));
            }
            if let Some(catalog) = local {
                for entry in &catalog.entries {
                    let (edit, delete) = mcp_row(
                        ui,
                        &entry.id,
                        &entry.name,
                        crate::tr!("Lokal"),
                        None,
                        blocked,
                    );
                    if edit {
                        if state
                            .edit_local
                            .as_ref()
                            .is_none_or(|(id, _, _)| id != &entry.id)
                        {
                            let (rev, draft) = state
                                .local_drafts
                                .remove(&entry.id)
                                .unwrap_or_else(|| (catalog.revision, entry.clone()));
                            state.edit_local = Some((entry.id.clone(), rev, draft));
                        }
                        state.modal = Some(CatalogDialog::EditLocal);
                    }
                    if delete {
                        state.modal = Some(CatalogDialog::Delete {
                            id: entry.id.clone(),
                            name: entry.name.clone(),
                            revision: catalog.revision,
                            remote: false,
                        });
                    }
                }
            }
            for entry in remote.into_iter().flatten() {
                let reference = &entry.reference;
                let status = state.remote.connections.status(reference);
                let (edit, delete) = mcp_row(
                    ui,
                    &reference.id,
                    &reference.name,
                    "Remote",
                    Some(status),
                    blocked,
                );
                if edit {
                    state.remote.status = None;
                    state.remote.verified_attempt = None;
                    state.remote.draft = state
                        .edit_remote
                        .remove(&reference.id)
                        .or_else(|| Some(RemoteDraft::from_entry(&entry)));
                    state.modal = Some(CatalogDialog::EditRemote);
                }
                if delete {
                    state.modal = Some(CatalogDialog::Delete {
                        id: reference.id.clone(),
                        name: reference.name.clone(),
                        revision: reference.revision,
                        remote: true,
                    });
                }
            }
        });
    state.show_modal(ui.ctx(), app);
    app.mcp_settings = state;
}

pub(crate) fn settings_modal<R>(
    ctx: &egui::Context,
    id: &'static str,
    title: &str,
    body: impl FnOnce(&mut egui::Ui, f32) -> R,
) -> (R, bool) {
    let size = design::dialog_content_size(ctx.content_rect().size());
    let modal = egui::Modal::new(egui::Id::new(id))
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx, |ui| {
            ui.set_width(size.x.min(560.0));
            let top = ui.cursor().top();
            let close = design::dialog_header(ui, title).clicked();
            ui.separator();
            (
                body(ui, (top + size.y - ui.cursor().top() - 62.0).max(34.0)),
                close,
            )
        });
    let close = modal.should_close() || modal.inner.1;
    #[cfg(test)]
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::new(("test-settings-modal", id)),
            modal.response.rect,
        )
    });
    (modal.inner.0, close)
}

pub(super) fn dialog_actions(ui: &mut egui::Ui, label: &str, blocked: Option<&str>) -> bool {
    ui.separator();
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), design::SETTINGS_FOOTER_HEIGHT),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            if label == crate::tr!("Speichern") {
                design::settings_save_button(ui, blocked).clicked()
            } else {
                design::button(ui, egui::Button::new(label), blocked).clicked()
            }
        },
    )
    .inner
}

pub(super) fn new_mcp_id() -> String {
    format!("mcp-{}", RequestId::new())
}

pub(super) fn dropdown<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    selected: &mut T,
    options: &[(T, &str)],
) {
    let label = options
        .iter()
        .find(|(value, _)| value == selected)
        .map_or("", |(_, label)| *label);
    let selector = egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .width(ui.available_width().clamp(132.0, 420.0))
        .show_ui(ui, |ui| {
            for &(value, label) in options {
                if design::navigation_row(ui, label, *selected == value, None).clicked() {
                    *selected = value;
                    ui.close();
                }
            }
        })
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    design::action_tooltip(ui, selector, None);
}

impl Settings {
    pub(super) fn invalidate_choices(&mut self, app: &mut App) {
        if let Some((request, _)) = self.choices.pending.take() {
            app.responses.remove(&request);
        }
        self.choices = Default::default();
    }

    pub(super) fn busy(&self) -> bool {
        self.catalog.pending.is_some_and(|(_, writing)| writing)
            || self.remote.busy()
            || self.delete_remote.is_some()
    }

    pub(super) fn show_modal(&mut self, ctx: &egui::Context, app: &mut App) {
        let Some(mode) = self.modal.clone() else {
            return;
        };
        let title = match mode {
            CatalogDialog::Add => crate::tr!("MCP hinzufügen"),
            CatalogDialog::EditLocal | CatalogDialog::EditRemote => crate::tr!("MCP bearbeiten"),
            CatalogDialog::Delete { .. } => crate::tr!("MCP löschen"),
        };
        let busy = self.busy();
        let blocked = design::offline(app.online).or(design::pending(busy));
        let (_, close) = settings_modal(ctx, "mcp-catalog-dialog", title, |ui, max_height| {
            match &mode {
                CatalogDialog::Delete {
                    id,
                    name,
                    revision,
                    remote,
                } => {
                    egui::ScrollArea::vertical().max_height(max_height).show(ui, |ui| {
                        ui.label(crate::tr!("„{name}“ aus dem Factory-Katalog löschen?", name = name));
                        ui.label(crate::tr!("Ist der MCP in einem Projekt freigegeben, muss die Freigabe zuerst entfernt werden."));
                    });
                    if dialog_actions(ui, crate::tr!("Löschen"), blocked) {
                        if *remote {
                            let body = RemoveRemoteMcp {
                                request_id: RequestId::new(),
                                expected_revision: *revision,
                            };
                            self.delete_remote = Some((
                                ephemeral(app, "DELETE", format!("{REMOTE}/{id}"), json!(body)),
                                id.clone(),
                            ));
                        } else if let Some(mut catalog) = self.catalog.saved.clone() {
                            catalog.revision = *revision;
                            catalog.entries.retain(|entry| &entry.id != id);
                            self.catalog.save(
                                app,
                                CATALOG,
                                json!(SetLocalMcpCatalog {
                                    request_id: RequestId::new(),
                                    catalog
                                }),
                            );
                        }
                    }
                }
                _ => {
                    let is_new = matches!(mode, CatalogDialog::Add);
                    let revision = if is_new {
                        self.catalog
                            .saved
                            .as_ref()
                            .map_or(Revision(0), |catalog| catalog.revision)
                    } else {
                        self.edit_local
                            .as_ref()
                            .map_or(Revision(0), |(_, revision, _)| *revision)
                    };
                    let remote = egui::ScrollArea::vertical()
                        .id_salt("mcp-form")
                        .auto_shrink([true, true])
                        .max_height(max_height)
                        .show(ui, |ui| {
                            let mut remote = matches!(mode, CatalogDialog::EditRemote)
                                || (is_new && self.add_remote);
                            design::action_scope(
                                ui,
                                blocked.or((!is_new).then_some(crate::tr!(
                                    "Der Typ eines bestehenden MCPs kann nicht geändert werden."
                                ))),
                                |ui| {
                                    design::settings_field(ui, crate::tr!("Typ"), |ui| {
                                        dropdown(
                                            ui,
                                            "mcp-type",
                                            &mut remote,
                                            &[(false, crate::tr!("Lokal")), (true, "Remote")],
                                        );
                                    });
                                },
                            );
                            if is_new {
                                self.add_remote = remote;
                            }
                            if remote {
                                self.remote.draft.get_or_insert_with(RemoteDraft::new);
                                self.remote.fields(ui, app);
                            } else {
                                let entry = if is_new {
                                    Some(self.new_local.get_or_insert_with(|| LocalMcp {
                                        id: new_mcp_id(),
                                        name: String::new(),
                                        command: vec![String::new()],
                                        runners: vec![],
                                        all_runners: true,
                                        excluded_runners: vec![],
                                    }))
                                } else {
                                    self.edit_local.as_mut().map(|(_, _, draft)| draft)
                                };
                                if let Some(entry) = entry {
                                    design::action_scope(ui, blocked, |ui| {
                                        entry_fields(ui, app, entry, blocked);
                                        if !is_new {
                                            let saved = self
                                                .catalog
                                                .saved
                                                .as_ref()
                                                .is_some_and(|s| s.entries.contains(entry));
                                            self.local_probe
                                                .show(ui, app, entry, revision, saved, blocked);
                                        }
                                    });
                                }
                            }
                            remote
                        })
                        .inner;
                    if remote {
                        if dialog_actions(
                            ui,
                            crate::tr!("Speichern"),
                            blocked
                                .or(self
                                    .remote
                                    .entries
                                    .saved
                                    .is_none()
                                    .then_some(crate::tr!("Lade zuerst den MCP-Katalog.")))
                                .or(self.remote.draft.as_ref().map_or(
                                    Some(crate::tr!("Öffne zuerst einen MCP-Entwurf.")),
                                    RemoteDraft::invalid_reason,
                                ))
                                .or((self.remote.status != Some(true)).then_some(crate::tr!(
                                    "Prüfe zuerst erfolgreich die Authentifizierung."
                                ))),
                        ) {
                            self.remote.submit(app);
                        }
                    } else {
                        let entry = if is_new {
                            self.new_local.as_ref()
                        } else {
                            self.edit_local.as_ref().map(|(_, _, draft)| draft)
                        };
                        let Some(entry) = entry else { return };
                        let valid = !entry.name.trim().is_empty()
                            && entry
                                .command
                                .first()
                                .is_some_and(|path| factory_core::absolute_runner_path(path));
                        if dialog_actions(
                            ui,
                            crate::tr!("Speichern"),
                            blocked
                                .or(self
                                    .catalog
                                    .saved
                                    .is_none()
                                    .then_some(crate::tr!("Lade zuerst den MCP-Katalog.")))
                                .or((!valid).then_some(crate::tr!(
                                    "Gib einen Namen und einen absoluten Programmpfad ein."
                                ))),
                        ) {
                            if let Some(mut catalog) = self.catalog.saved.clone() {
                                catalog.revision = revision;
                                if !is_new {
                                    catalog.entries.retain(|item| item.id != entry.id);
                                }
                                catalog.entries.push(entry.clone());
                                self.catalog.save(
                                    app,
                                    CATALOG,
                                    json!(SetLocalMcpCatalog {
                                        request_id: RequestId::new(),
                                        catalog
                                    }),
                                );
                            }
                        }
                    }
                }
            }
        });
        if close && !self.busy() {
            match mode {
                CatalogDialog::Add => self.new_remote = self.remote.draft.take(),
                CatalogDialog::EditLocal => {
                    if let Some((id, revision, entry)) = self.edit_local.take() {
                        self.local_drafts.insert(id, (revision, entry));
                    }
                }
                CatalogDialog::EditRemote => {
                    if let Some(draft) = self.remote.draft.take() {
                        self.edit_remote.insert(draft.id.clone(), draft);
                    }
                }
                CatalogDialog::Delete { .. } => {}
            }
            self.modal = None;
        }
    }
}

pub(super) fn mcp_row(
    ui: &mut egui::Ui,
    id: &str,
    name: &str,
    kind: &str,
    connection: Option<ConnectionStatus>,
    blocked: Option<&str>,
) -> (bool, bool) {
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_width(ui.available_width());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let delete = design::icon_button(
                    ui,
                    egui_phosphor::regular::TRASH,
                    crate::tr!("MCP löschen"),
                    blocked,
                )
                .clicked();
                let edit = design::icon_button(
                    ui,
                    egui_phosphor::regular::PENCIL_SIMPLE,
                    crate::tr!("MCP bearbeiten"),
                    blocked,
                )
                .clicked();
                if let Some(connection) = connection {
                    connection.label(ui);
                }
                ui.label(kind);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(name).truncate())
                        .on_hover_text(name);
                });
                (edit, delete)
            })
            .inner
        })
        .inner
    })
    .inner
}
