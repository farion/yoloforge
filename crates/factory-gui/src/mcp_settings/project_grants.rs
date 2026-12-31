use super::*;

pub(crate) fn project_draft(app: &App, project: ProjectId) -> Option<Value> {
    let editor = app.mcp_settings.projects.get(&project)?;
    let settings = editor.draft.as_ref()?;
    (editor.saved.as_ref() != Some(settings)).then(|| {
        json!(SetProjectLocalMcps {
            request_id: RequestId::new(),
            settings: settings.clone()
        })
    })
}

pub(crate) fn discard_project_draft(app: &mut App, project: ProjectId) {
    if let Some(editor) = app.mcp_settings.projects.get_mut(&project) {
        editor.draft.clone_from(&editor.saved);
    }
}

pub(crate) fn confirm_project_save(app: &mut App, project: ProjectId, value: Value) -> bool {
    let Ok(saved) = serde_json::from_value(value) else {
        return false;
    };
    let editor = app.mcp_settings.projects.entry(project).or_default();
    editor.pending = None;
    editor.accept(saved, true);
    discard_project_draft(app, project);
    true
}

pub(crate) fn show_project(ui: &mut egui::Ui, app: &mut App, id: ProjectId, bottom: f32) {
    let mut state = std::mem::take(&mut app.mcp_settings);
    let path = format!("/v1/projects/{id}/mcp/local");
    let editor = state.projects.entry(id).or_default();
    let first_load = editor.saved.is_none();
    editor.refresh(ui, app, &path);
    if editor.saved.is_some() && first_load {
        if let Some(draft) =
            crate::project_settings::saved_pane_draft::<SetProjectLocalMcps>(app, &path)
        {
            // A persisted draft must retain the revision it was edited against.
            editor.draft = Some(draft.settings);
        }
    }
    state.choices.refresh(ui, app, CHOICES);
    let admin = app
        .access
        .as_ref()
        .is_none_or(|access| access.role == DeviceRole::Admin);
    let blocked = design::offline(app.online)
        .or((!admin).then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")))
        .or(design::pending(editor.pending.is_some()));
    if let (Some(saved), Some(draft), Some(choices)) =
        (&editor.saved, &mut editor.draft, &state.choices.saved)
    {
        let references: Vec<_> = choices
            .iter()
            .filter_map(Choice::remote_reference)
            .collect();
        if admin {
            state.remote.connections.update(ui, app, &references);
        }
        egui::ScrollArea::vertical()
            .id_salt(("project-local-mcps", id))
            .max_height((bottom - ui.cursor().top()).max(0.0))
            .show(ui, |ui| {
                design::section_heading(ui, crate::tr!("Factory-MCPs freigeben"));
                if !admin {
                    ui.label(crate::tr!("Nur Factory-Admins können Freigaben ändern."));
                }
                if choices.is_empty() {
                    ui.label(crate::tr!(
                        "In den Factory-Einstellungen sind noch keine MCPs eingetragen."
                    ));
                }
                for choice in choices {
                    let connection = choice
                        .remote_reference()
                        .map(|reference| state.remote.connections.status(&reference));
                    project_grant_row(
                        ui,
                        draft,
                        choice,
                        saved.required.contains(&choice.id),
                        blocked,
                        connection,
                    );
                }
                design::action_scope(ui, blocked, |ui| {
                    let missing: Vec<_> = draft
                        .required
                        .iter()
                        .chain(&draft.optional)
                        .filter(|id| !choices.iter().any(|choice| &choice.id == *id))
                        .cloned()
                        .collect();
                    for id in missing {
                        let mut granted = true;
                        if design::action_widget(
                            ui,
                            egui::Checkbox::new(
                                &mut granted,
                                crate::tr!("{id} · nicht im Factory-Katalog", id = id),
                            ),
                            None,
                        )
                        .changed()
                        {
                            draft.required.retain(|entry| entry != &id);
                            draft.optional.retain(|entry| entry != &id);
                        }
                    }
                });
            });
    }
    app.mcp_settings = state;
}

impl Choice {
    pub(super) fn remote_reference(&self) -> Option<factory_core::RemoteMcpRef> {
        self.remote.then(|| factory_core::RemoteMcpRef {
            id: self.id.clone(),
            name: self.name.clone(),
            revision: self.revision.unwrap_or(Revision(0)),
        })
    }
}

pub(super) fn project_grant_row(
    ui: &mut egui::Ui,
    draft: &mut ProjectLocalMcps,
    choice: &Choice,
    saved_required: bool,
    blocked: Option<&str>,
    connection: Option<ConnectionStatus>,
) {
    ui.push_id(&choice.id, |ui| {
        let was_granted =
            draft.required.contains(&choice.id) || draft.optional.contains(&choice.id);
        let mut granted = was_granted;
        let has_room = was_granted || draft.required.len() + draft.optional.len() < 8;
        let grant = ui
            .horizontal(|ui| {
                ui.set_min_width(ui.available_width());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(connection) = connection {
                        connection.label(ui);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let label = format!(
                            "{} · {}",
                            choice.name,
                            if choice.remote {
                                "Remote"
                            } else {
                                crate::tr!("Lokal")
                            }
                        );
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        design::action_widget(
                            ui,
                            egui::Checkbox::new(&mut granted, &label),
                            blocked
                                .or((!has_room)
                                    .then_some(crate::tr!("Maximal acht MCPs pro Projekt."))),
                        )
                        .on_hover_text(&label)
                    })
                    .inner
                })
                .inner
            })
            .inner;
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new(("test-mcp-grant", choice.id.as_str())),
                grant.rect,
            )
        });
        if grant.changed() {
            // Rechecking before a save restores the original grant; new grants are optional.
            draft.required.retain(|id| id != &choice.id);
            draft.optional.retain(|id| id != &choice.id);
            if granted {
                let list = if saved_required {
                    &mut draft.required
                } else {
                    &mut draft.optional
                };
                list.push(choice.id.clone());
                list.sort_unstable();
            }
        }
    });
}

pub(crate) fn intent_names(ui: &mut egui::Ui, app: &mut App, ids: &[String]) -> Vec<String> {
    let mut state = std::mem::take(&mut app.mcp_settings);
    if !ids.is_empty() {
        state.choices.refresh(ui, app, CHOICES);
    }
    let names = ids
        .iter()
        .map(|id| {
            state
                .choices
                .saved
                .as_ref()
                .and_then(|choices| {
                    choices
                        .iter()
                        .find(|choice| &choice.id == id && !choice.name.trim().is_empty())
                })
                .map_or_else(|| id.clone(), |choice| choice.name.clone())
        })
        .collect();
    app.mcp_settings = state;
    names
}

pub fn task_choices(
    ui: &mut egui::Ui,
    app: &mut App,
    project: ProjectId,
    selected: &mut Option<Vec<String>>,
) -> bool {
    let mut state = std::mem::take(&mut app.mcp_settings);
    let editor = state.projects.entry(project).or_default();
    editor.refresh(ui, app, &format!("/v1/projects/{project}/mcp/local"));
    state.choices.refresh(ui, app, CHOICES);
    let mut changed = false;
    if let (Some(grants), Some(choices)) = (&editor.saved, &state.choices.saved) {
        let mut selection = selected.clone().unwrap_or_else(|| grants.optional.clone());
        let before = selection.clone();
        selection.retain(|id| grants.optional.contains(id) && !grants.required.contains(id));
        if grants.optional.is_empty() && selection.is_empty() && grants.required.is_empty() {
            ui.label(crate::tr!(
                "Für dieses Projekt sind keine MCPs freigegeben."
            ));
        }
        for choice in choices {
            if grants.required.contains(&choice.id) {
                let mut enabled = true;
                let response = ui
                    .add_enabled(
                        false,
                        egui::Checkbox::new(
                            &mut enabled,
                            crate::tr!("{} · erforderlich", choice.name),
                        ),
                    )
                    .on_disabled_hover_text(crate::tr!("Vom Projekt vorgeschrieben"));
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-task-mcp-choice", &choice.id)),
                        (response.rect, true, false),
                    )
                });
                #[cfg(not(test))]
                let _ = response;
            } else if grants.optional.contains(&choice.id) {
                let mut enabled = selection.contains(&choice.id);
                let response = ui.checkbox(&mut enabled, &choice.name);
                if response.changed() {
                    selection.retain(|id| id != &choice.id);
                    if enabled {
                        selection.push(choice.id.clone());
                        selection.sort_unstable();
                    }
                }
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-task-mcp-choice", &choice.id)),
                        (response.rect, enabled, true),
                    )
                });
            }
        }
        if selection != before {
            *selected = Some(selection);
            changed = true;
        }
    } else {
        ui.spinner();
        ui.label(crate::tr!("MCPs werden geladen …"));
    }
    app.mcp_settings = state;
    changed
}
