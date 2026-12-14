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
}

impl View {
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
        let base = project.map_or_else(
            || "/v1/factory/values".into(),
            |id| format!("/v1/projects/{id}/values"),
        );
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
            let mut delete = false;
            let mut cancel = false;
            design::settings_footer(ui, bottom, |ui| {
                delete = ui.button(crate::tr!("Löschen")).clicked();
                cancel = ui.button(crate::tr!("Abbrechen")).clicked();
            });
            if delete {
                self.request(app, "DELETE", format!("{base}/{key}"), Value::Null);
            }
            if cancel {
                self.delete = None;
            }
        } else if let Some(edit) = &mut self.edit {
            egui::ScrollArea::vertical()
                .id_salt((project, "values-edit"))
                .max_height((bottom - ui.cursor().top() - 70.0).max(0.0))
                .show(ui, |ui| {
                    design::settings_field(ui, crate::tr!("Key"), |ui| {
                        ui.add(design::singleline(&mut edit.input.key))
                    });
                    design::settings_field(ui, crate::tr!("Beschreibung"), |ui| {
                        ui.add(design::singleline(&mut edit.input.description))
                    });
                    let secret = edit.input.kind == Kind::Secret;
                    if secret && edit.old.is_some() {
                        let mut replace = edit.input.value.is_some();
                        if ui
                            .checkbox(&mut replace, crate::tr!("Secret ersetzen"))
                            .changed()
                        {
                            edit.input.value = replace.then(String::new);
                        }
                    }
                    if let Some(value) = &mut edit.input.value {
                        design::settings_field(
                            ui,
                            if secret { "Secret" } else { crate::tr!("Wert") },
                            |ui| ui.add(design::multiline(value).desired_rows(3).password(secret)),
                        );
                    }
                    if project.is_none() {
                        ui.strong(crate::tr!("Projekte"));
                        for option in &catalog.projects {
                            toggle(ui, &option.name, option.id, &mut edit.input.grants.projects);
                        }
                    }
                    ui.strong(crate::tr!("Agenten"));
                    for role in &catalog.agents {
                        toggle(ui, role, role.clone(), &mut edit.input.grants.agents);
                    }
                    ui.strong(crate::tr!("Workflows"));
                    for workflow in &catalog.workflows {
                        toggle(
                            ui,
                            workflow,
                            workflow.clone(),
                            &mut edit.input.grants.workflows,
                        );
                    }
                });
            let ready = valid_key(&edit.input.key)
                && !edit.input.description.trim().is_empty()
                && !(edit.input.kind == Kind::Secret
                    && edit.input.value.as_ref().is_some_and(String::is_empty));
            let mut save = false;
            let mut cancel = false;
            design::settings_footer(ui, bottom, |ui| {
                save = ui
                    .add_enabled(
                        ready && app.online,
                        egui::Button::new(crate::tr!("Speichern")),
                    )
                    .clicked();
                cancel = ui.button(crate::tr!("Abbrechen")).clicked();
            });
            if save {
                let method = if edit.old.is_some() { "PUT" } else { "POST" };
                let path = edit
                    .old
                    .as_ref()
                    .map_or_else(|| base.clone(), |key| format!("{base}/{key}"));
                let body = json!(&edit.input);
                if edit.input.kind == Kind::Secret {
                    edit.input.value.as_mut().map(String::clear);
                }
                self.request(app, method, path, body);
            }
            if cancel {
                self.edit = None;
                self.error = None;
            }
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
}

fn toggle<T: Ord + Clone>(
    ui: &mut egui::Ui,
    label: &str,
    value: T,
    set: &mut std::collections::BTreeSet<T>,
) {
    let mut selected = set.contains(&value);
    if ui.checkbox(&mut selected, label).changed() {
        if selected {
            set.insert(value);
        } else {
            set.remove(&value);
        }
    }
}
