use super::*;

pub fn load_project(app: &mut App, id: ProjectId) {
    let mut load = app.models.projects.remove(&id).unwrap_or_default();
    load.load(app, &format!("/v1/projects/{id}/models"));
    app.models.projects.insert(id, load);
}

pub fn show_project(ui: &mut egui::Ui, app: &mut App, id: ProjectId, bottom: f32) {
    let mut pane = app.models.project_panes.remove(&id).unwrap_or_default();
    pane.show(ui, app, id, bottom);
    app.models.project_panes.insert(id, pane);
}

impl ProjectPane {
    pub fn show(&mut self, ui: &mut egui::Ui, app: &mut App, project: ProjectId, bottom: f32) {
        if !app.models.managed() {
            ui.label(crate::tr!(
                "Zentrale Modellzugänge sind für diese Factory nicht aktiv."
            ));
            return;
        }
        let had_load_error = app
            .models
            .projects
            .get(&project)
            .is_some_and(|load| load.error.is_some());
        load_project(app, project);
        let load_error = app
            .models
            .projects
            .get(&project)
            .is_some_and(|load| load.error.is_some());
        if load_error && !had_load_error {
            app.project_notice(
                crate::app::ToastKind::Error,
                Some(project),
                crate::tr!("Projektmodelle konnten nicht geladen werden."),
            );
        }
        let ready = app.models.ready_catalog();
        let Some(factory) = app.models.factory.value.as_ref() else {
            ui.label(crate::tr!("Modellkatalog lädt …"));
            return;
        };
        let Some(saved) = app
            .models
            .projects
            .get(&project)
            .and_then(|load| load.value.as_ref())
        else {
            if load_error {
                if design::button(
                    ui,
                    egui::Button::new(crate::tr!("Erneut laden")),
                    design::offline(app.online),
                )
                .clicked()
                {
                    app.models.projects.get_mut(&project).unwrap().error = None;
                }
            } else if app.online {
                ui.label(crate::tr!("Projektmodelle laden …"));
            }
            return;
        };
        let path = format!("/v1/projects/{project}/models");
        let mut draft = self
            .draft
            .clone()
            .or_else(|| {
                crate::project_settings::saved_pane_draft::<SetProjectModels>(app, &path).map(
                    |mut draft| {
                        draft.settings.revision = saved.revision;
                        draft.settings
                    },
                )
            })
            .unwrap_or_else(|| saved.clone());
        let editable = app.online;
        egui::ScrollArea::vertical()
            .id_salt(("project-models-fields", project))
            .max_height((bottom - ui.cursor().top()).max(0.0))
            .show(ui, |ui| {
                design::section_heading(ui, crate::tr!("Standardmodell"));
                let default = factory.default_model.as_ref().map_or_else(
                    || crate::tr!("Nicht eingerichtet").into(),
                    |model| label(&factory.accesses, model),
                );
                ui.label(crate::tr!("Aus der Factory: {default}", default = default));
                ui.add_space(16.0);
                design::section_heading(ui, crate::tr!("Agenten-Overrides"));
                ui.label(crate::tr!(
                    "Ohne eigene Auswahl gilt das jeweilige Rollenmodell der Factory."
                ));
                ui.add_space(6.0);
                ui.add_enabled_ui(editable, |ui| {
                    roles(
                        ui,
                        "project-models",
                        &ready,
                        &mut draft.roles,
                        &mut draft.reasoning,
                        &factory.roles,
                        factory.default_model.as_ref(),
                        design::offline(editable),
                    )
                });
            });
        self.draft = (draft != *saved).then(|| draft.clone());
    }
}

pub(crate) fn project_draft(app: &App, project: ProjectId) -> Option<Value> {
    let settings = app.models.project_panes.get(&project)?.draft.as_ref()?;
    Some(json!(SetProjectModels {
        request_id: RequestId::new(),
        settings: settings.clone()
    }))
}

pub(crate) fn discard_project_draft(app: &mut App, project: ProjectId) {
    if let Some(pane) = app.models.project_panes.get_mut(&project) {
        pane.draft = None;
    }
}

pub(crate) fn confirm_project_save(app: &mut App, project: ProjectId, value: Value) -> bool {
    let Ok(settings) = serde_json::from_value(value) else {
        return false;
    };
    app.models.projects.entry(project).or_default().value = Some(settings);
    discard_project_draft(app, project);
    true
}
