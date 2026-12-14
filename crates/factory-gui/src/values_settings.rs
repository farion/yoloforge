use crate::{app::App, backend::Failure, design};
use factory_core::ProjectId;
use factory_protocol::settings_values::{valid_key, Catalog, Entry, Grants, Kind, Save};
use serde_json::{json, Value};

type Pending = tokio::sync::oneshot::Receiver<Result<Value, Failure>>;

#[derive(Default)]
pub(crate) struct View {
    catalog: Option<Catalog>,
    pending: Option<(bool, Pending)>,
    error: Option<String>,
    edit: Option<Form>,
    delete: Option<String>,
}

struct Form {
    old: Option<String>,
    input: Save,
}

impl Form {
    fn new(kind: Kind) -> Self {
        Self {
            old: None,
            input: Save {
                key: String::new(),
                kind,
                description: String::new(),
                grants: Grants::default(),
                value: Some(String::new()),
            },
        }
    }

    fn edit(entry: &Entry) -> Self {
        let key = entry.metadata.input.key.clone();
        Self {
            old: Some(key.clone()),
            input: Save {
                key,
                kind: entry.metadata.input.kind,
                description: entry.metadata.description.clone(),
                grants: entry.grants.clone(),
                value: entry.value.clone(),
            },
        }
    }

    fn ready(&self) -> bool {
        valid_key(&self.input.key)
            && !self.input.description.trim().is_empty()
            && !(self.input.kind == Kind::Secret
                && self.input.value.as_ref().is_some_and(String::is_empty))
    }

    fn show(&mut self, ui: &mut egui::Ui, catalog: &Catalog, factory: bool) {
        let mut key = |ui: &mut egui::Ui| {
            design::settings_field(ui, crate::tr!("Key"), |ui| {
                ui.add(design::singleline(&mut self.input.key).desired_width(f32::INFINITY))
            })
        };
        let mut description = |ui: &mut egui::Ui| {
            design::settings_field(ui, crate::tr!("Beschreibung"), |ui| {
                ui.add(design::singleline(&mut self.input.description).desired_width(f32::INFINITY))
            })
        };
        let (key, description) = if ui.available_width() >= 480.0 {
            ui.columns(2, |columns| {
                (key(&mut columns[0]), description(&mut columns[1]))
            })
        } else {
            (key(ui), description(ui))
        };
        let secret = self.input.kind == Kind::Secret;
        if secret && self.old.is_some() {
            let mut replace = self.input.value.is_some();
            if ui
                .checkbox(&mut replace, crate::tr!("Secret ersetzen"))
                .changed()
            {
                self.input.value = replace.then(String::new);
            }
        }
        let value = self.input.value.as_mut().map(|value| {
            design::settings_field(
                ui,
                if secret { "Secret" } else { crate::tr!("Wert") },
                |ui| {
                    ui.add(
                        design::multiline(value)
                            .desired_width(f32::INFINITY)
                            .desired_rows(1)
                            .password(secret),
                    )
                },
            )
        });
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::new("test-values-fields"),
                (key.rect, description.rect, value.as_ref().map(|v| v.rect)),
            )
        });
        let _ = (key, description, value);

        if factory {
            grant_group(
                ui,
                crate::tr!("Projekte"),
                catalog.projects.iter().map(|p| (p.name.as_str(), p.id)),
                &mut self.input.grants.projects,
            );
        }
        grant_group(
            ui,
            crate::tr!("Agenten"),
            catalog
                .agents
                .iter()
                .map(|role| (role.as_str(), role.clone())),
            &mut self.input.grants.agents,
        );
        grant_group(
            ui,
            crate::tr!("Workflows"),
            catalog
                .workflows
                .iter()
                .map(|workflow| (workflow.as_str(), workflow.clone())),
            &mut self.input.grants.workflows,
        );
    }
}

fn base_path(project: Option<ProjectId>) -> String {
    project.map_or_else(
        || "/v1/factory/values".into(),
        |id| format!("/v1/projects/{id}/values"),
    )
}

impl View {
    #[cfg(test)]
    pub(crate) fn test_editor(project: ProjectId) -> Self {
        Self {
            catalog: Some(Catalog {
                entries: vec![],
                projects: vec![factory_protocol::settings_values::ProjectChoice {
                    id: project,
                    name: "Fixture Project".into(),
                }],
                agents: [
                    "implementer",
                    "reviewer",
                    "merger",
                    "integrator",
                    "direct",
                    "memorizer",
                ]
                .map(str::to_owned)
                .to_vec(),
                workflows: ["implementation", "release"].map(str::to_owned).to_vec(),
            }),
            edit: Some(Form::new(Kind::Value)),
            ..Self::default()
        }
    }

    fn request(&mut self, app: &App, method: &'static str, path: String, body: Value) {
        self.pending = app
            .backend
            .values_request(method, path, body)
            .map(|p| (method == "GET", p));
        self.error = self
            .pending
            .is_none()
            .then(|| crate::tr!("Keine Verbindung zur Factory.").into());
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        project: Option<ProjectId>,
        bottom: f32,
    ) {
        let base = base_path(project);
        if self.catalog.is_none() && self.pending.is_none() && self.error.is_none() {
            self.request(app, "GET", base.clone(), Value::Null);
        }
        if let Some((is_read, request)) = &mut self.pending {
            let read = *is_read;
            let result = match request.try_recv() {
                Ok(result) => Some(result),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => None,
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => Some(Err(Failure {
                    message: crate::tr!("Keine Verbindung zur Factory.").into(),
                    uncertain: true,
                })),
            };
            if let Some(result) = result {
                self.pending = None;
                match result {
                    Ok(value) if read => match serde_json::from_value(value) {
                        Ok(data) => self.catalog = Some(data),
                        Err(_) => {
                            self.error = Some(
                                crate::tr!("Werte und Secrets konnten nicht geladen werden.")
                                    .into(),
                            )
                        }
                    },
                    Ok(_) => {
                        self.edit = None;
                        self.delete = None;
                        self.request(app, "GET", base.clone(), Value::Null);
                    }
                    Err(error) => {
                        self.error = Some(if !read && error.uncertain {
                            crate::tr!("Verbindung beim Speichern unterbrochen. Liste neu laden und Eintrag prüfen.").into()
                        } else {
                            error.message
                        })
                    }
                }
            }
        }
        design::section_heading(ui, crate::tr!("Werte und Secrets"));
        if let Some(error) = &self.error {
            ui.label(error);
        }
        if self.pending.is_some() {
            ui.spinner();
            return;
        }
        if self.error.is_some() && ui.button(crate::tr!("Neu laden")).clicked() {
            self.edit = None;
            self.delete = None;
            self.request(app, "GET", base.clone(), Value::Null);
            return;
        }
        let Some(catalog) = &self.catalog else {
            return;
        };
        if let Some(key) = &self.delete {
            ui.label(crate::tr!("Eintrag wirklich löschen?"));
            ui.monospace(key);
        } else if let Some(edit) = &mut self.edit {
            let _body = egui::ScrollArea::vertical()
                .id_salt((project, "values-edit"))
                .max_height((bottom - ui.cursor().top()).max(0.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    edit.show(ui, catalog, project.is_none());
                });
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    egui::Id::new("test-values-scroll"),
                    (_body.inner_rect, _body.content_size),
                )
            });
        } else {
            egui::ScrollArea::vertical()
                .id_salt((project, "values-list"))
                .max_height((bottom - ui.cursor().top()).max(0.0))
                .show(ui, |ui| {
                    for (kind, title) in [
                        (Kind::Value, crate::tr!("Werte")),
                        (Kind::Secret, "Secrets"),
                    ] {
                        ui.horizontal(|ui| {
                            ui.heading(title);
                            if ui.button(crate::tr!("Hinzufügen")).clicked() {
                                self.edit = Some(Form::new(kind));
                            }
                        });
                        egui::Grid::new((project, title, "entries"))
                            .striped(true)
                            .max_col_width((ui.available_width() / 4.0).max(70.0))
                            .show(ui, |ui| {
                                ui.strong(crate::tr!("Key"));
                                ui.strong(crate::tr!("Wert"));
                                ui.strong(crate::tr!("Beschreibung"));
                                ui.label("");
                                ui.end_row();
                                for entry in catalog
                                    .entries
                                    .iter()
                                    .filter(|e| e.metadata.input.kind == kind)
                                {
                                    ui.vertical(|ui| {
                                        ui.monospace(&entry.metadata.input.key);
                                        if entry.shadows_factory {
                                            ui.small(crate::tr!("Überschreibt Factory-Eintrag"));
                                        }
                                    });
                                    ui.label(
                                        entry
                                            .value
                                            .as_deref()
                                            .unwrap_or(crate::tr!("Gespeichert (verdeckt)")),
                                    );
                                    ui.label(&entry.metadata.description);
                                    ui.vertical(|ui| {
                                        if ui.button(crate::tr!("Bearbeiten")).clicked() {
                                            self.edit = Some(Form::edit(entry));
                                        }
                                        if ui.button(crate::tr!("Löschen")).clicked() {
                                            self.delete = Some(entry.metadata.input.key.clone());
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                        ui.separator();
                    }
                });
        }
    }

    /// Use the enclosing settings footer instead of adding a second action row in the pane.
    pub(crate) fn show_footer(
        &mut self,
        ui: &mut egui::Ui,
        app: &App,
        project: Option<ProjectId>,
        bottom: f32,
        blocked: Option<&str>,
    ) -> bool {
        let blocked = blocked.or(design::saving(
            self.pending.as_ref().is_some_and(|(read, _)| !read),
        ));
        let write_blocked = blocked.or(design::offline(app.online));
        design::settings_footer(ui, bottom, |ui| {
            let request = if let Some(key) = &self.delete {
                design::button(ui, egui::Button::new(crate::tr!("Löschen")), write_blocked)
                    .clicked()
                    .then(|| {
                        (
                            "DELETE",
                            format!("{}/{key}", base_path(project)),
                            Value::Null,
                        )
                    })
            } else if let Some(edit) = &mut self.edit {
                let disabled = write_blocked.or_else(|| {
                    (!edit.ready()).then_some(crate::tr!(
                        "Key und Beschreibung sowie ggf. ein neues Secret eingeben."
                    ))
                });
                design::settings_save_button(ui, disabled)
                    .clicked()
                    .then(|| {
                        let base = base_path(project);
                        let (method, path) = match &edit.old {
                            Some(key) => ("PUT", format!("{base}/{key}")),
                            None => ("POST", base),
                        };
                        let body = json!(&edit.input);
                        if edit.input.kind == Kind::Secret {
                            if let Some(value) = &mut edit.input.value {
                                value.clear();
                            }
                        }
                        (method, path, body)
                    })
            } else {
                return design::button(ui, egui::Button::new(crate::tr!("Schließen")), blocked)
                    .clicked();
            };
            let cancel = design::button(ui, egui::Button::new(crate::tr!("Abbrechen")), blocked);
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::new("test-values-cancel"), cancel.rect)
            });
            if let Some((method, path, body)) = request {
                self.request(app, method, path, body);
            } else if cancel.clicked() {
                self.edit = None;
                self.delete = None;
                self.error = None;
            }
            false
        })
    }
}

fn grant_group<'a, T: Ord>(
    ui: &mut egui::Ui,
    title: &str,
    options: impl Iterator<Item = (&'a str, T)>,
    set: &mut std::collections::BTreeSet<T>,
) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        ui.spacing_mut().item_spacing.y = 4.0;
        let choices = |ui: &mut egui::Ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, value) in options {
                    let mut selected = set.contains(&value);
                    if ui.checkbox(&mut selected, label).changed() {
                        if selected {
                            set.insert(value);
                        } else {
                            set.remove(&value);
                        }
                    }
                }
            });
        };
        if ui.available_width() >= 480.0 {
            ui.horizontal_top(|ui| {
                ui.add_sized(
                    [100.0, 28.0],
                    egui::Label::new(egui::RichText::new(title).strong()).halign(egui::Align::LEFT),
                );
                choices(ui);
            });
        } else {
            ui.strong(title);
            choices(ui);
        }
    });
}
