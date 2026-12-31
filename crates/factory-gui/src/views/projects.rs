use super::*;

impl App {
    pub fn new_task(&mut self) {
        if let Some(project) = self.settings.project {
            self.new_task_in(project);
        }
    }

    pub(super) fn new_task_in(&mut self, p: ProjectId) {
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

    pub(super) fn project_menu(&mut self, ui: &mut egui::Ui) {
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
        if self.models.needs_setup()
            || (self.models.managed() && self.models.factory.value.is_none())
        {
            crate::model_settings::open_setup(self);
        } else {
            self.project_editor(None);
        }
    }

    pub(crate) fn project_editor(&mut self, project: Option<&Project>) {
        let dialog = if let Some(p) = project {
            Dialog::form(
                crate::tr!("Allgemein"),
                "",
                "PATCH",
                format!("/v1/projects/{}", p.id),
                json!(UpdateProject {
                    cross_project_logs: Some(p.cross_project_logs),
                    logo: Some(ProjectLogoUpdate {
                        image: p.logo.clone()
                    }),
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
                crate::tr!("Neues Projekt"),
                "",
                "POST",
                "/v1/projects".into(),
                json!(CreateProject {
                    logo: None,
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
}
