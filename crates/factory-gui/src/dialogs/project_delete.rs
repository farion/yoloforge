use super::*;

impl FormDialog {
    pub(super) fn show_delete_footer(&mut self, ui: &mut egui::Ui, app: &mut App) {
        let active = self.project_delete_blockers(app);
        let confirmed = self
            .path
            .strip_prefix("/v1/projects/")
            .and_then(|id| id.parse::<ProjectId>().ok())
            .and_then(|id| {
                app.snapshot
                    .as_ref()?
                    .projects
                    .iter()
                    .find(|project| project.id == id)
            })
            .is_some_and(|project| {
                self.body["confirm_name"].as_str() == Some(project.name.as_str())
            });
        let button = design::dialog_footer(ui, |ui| {
            let button = design::accent_button(
                ui,
                egui::Button::new(crate::tr!("Projekt löschen")),
                design::offline(app.online)
                    .or(design::pending(self.request.is_some()))
                    .or((!active.is_empty()).then_some(crate::tr!(
                        "Das Projekt hat laufende oder eingereihte Aufträge."
                    )))
                    .or((!confirmed).then_some(crate::tr!(
                        "Gib zur Bestätigung den vollständigen Projektnamen ein."
                    ))),
                RED.gamma_multiply(0.7),
            );
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new("test-project-delete-confirm"), button.rect);
                d.insert_temp(
                    egui::Id::new("test-project-delete-right"),
                    ui.max_rect().right(),
                );
            });
            if let Some(id) = self.request {
                if app.in_flight.contains(&id) {
                    ui.spinner();
                } else {
                    ui.label(crate::tr!("Die App gleicht die Zustellung automatisch ab."));
                }
            }
            button
        });
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::new("test-project-delete-button"),
                (button.rect, button.enabled()),
            )
        });
        if button.clicked() {
            self.request = Some(app.write(
                &self.title,
                &self.method,
                self.path.clone(),
                self.body.clone(),
            ));
        }
    }

    pub(super) fn project_delete_blockers(&self, app: &App) -> Vec<(String, Target)> {
        let Some(project) = self.deleting_project() else {
            return vec![];
        };
        let Some(snapshot) = &app.snapshot else {
            return vec![];
        };
        let mut blockers = Vec::new();
        for command in snapshot.commands.iter().filter(|c| {
            matches!(c.state, CommandState::Pending | CommandState::Accepted)
                && command_project(snapshot, c) == Some(project)
        }) {
            let ticket = snapshot
                .tickets
                .iter()
                .find(|t| t.execution_command == Some(command.id));
            let label = ticket.map_or_else(
                || command.id.to_string(),
                |t| {
                    if t.key.is_empty() {
                        t.title.clone()
                    } else {
                        t.key.clone()
                    }
                },
            );
            blockers.push((
                label,
                ticket.map_or(Target::RunDetails(command.id), |t| {
                    Target::Task(project, t.id)
                }),
            ));
        }
        for reset in &snapshot.draft_resets {
            if let Some(ticket) = snapshot
                .tickets
                .iter()
                .find(|t| t.id == reset.ticket_id && t.project_id == project)
            {
                blockers.push((ticket.key.clone(), Target::Task(project, ticket.id)));
            }
        }
        if let Some(releases) = app.releases.overviews.get(&project) {
            blockers.extend(
                releases
                    .history
                    .iter()
                    .filter(|run| run.status == releases::Status::Running)
                    .map(|run| (run.script.clone(), Target::Release(project, run.id))),
            );
        }
        blockers
    }
}
