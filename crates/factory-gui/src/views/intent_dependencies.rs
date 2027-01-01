use super::*;

impl App {
    pub(super) fn intent_dependency_menu(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        ticket: &Ticket,
    ) {
        let menu = ui.menu_button(crate::tr!("Abhängigkeiten"), |ui| {
            ui.set_max_width(560.0);
            let dependencies = self
                .tabs
                .iter()
                .find(|tab| tab.intent == Some(ticket.id))
                .and_then(|tab| tab.intent_settings.value.as_ref())
                .and_then(Option::as_ref)
                .filter(|settings| settings.revision == ticket.revision)
                .map(|settings| settings.dependencies.clone());
            if let Some(dependencies) = dependencies {
                if dependencies.is_empty() {
                    ui.label(crate::tr!("Keine"));
                }
                for dependency in dependencies {
                    if ui
                        .link(format!(
                            "{} · {} · {}",
                            dependency.key,
                            dependency.title,
                            intent_status_label(dependency.status)
                        ))
                        .clicked()
                    {
                        self.open_intent_archive_row(ticket.project_id, dependency.id);
                        ui.close();
                    }
                }
            } else {
                if ticket.depends_on.is_empty() {
                    ui.label(crate::tr!("Keine"));
                }
                for id in &ticket.depends_on {
                    let label = snapshot
                        .tickets
                        .iter()
                        .find(|row| row.id == *id)
                        .map_or_else(
                            || id.to_string(),
                            |row| {
                                format!(
                                    "{} · {} · {}",
                                    row.key,
                                    task_text(snapshot, row),
                                    intent_status_label(row.status)
                                )
                            },
                        );
                    if ui.link(label).clicked() {
                        self.open_intent_archive_row(ticket.project_id, *id);
                        ui.close();
                    }
                }
            }
            ui.separator();
            let editable = ticket.status.permits("edit")
                && (ticket.status == TicketState::Draft
                    || snapshot.editable_tasks.contains_key(&ticket.id));
            let edit = design::button(
                ui,
                egui::Button::new(crate::tr!("Bearbeiten …")),
                design::offline(self.online).or((!editable).then_some(crate::tr!(
                    "Abhängigkeiten können nur vor Implementierungsbeginn und ohne laufende Bearbeitung geändert werden."
                ))),
            );
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(egui::Id::new("test-intent-dependencies-edit"), (edit.rect, edit.enabled())));
            if edit.clicked() {
                self.edit_task(ticket.id);
                ui.close();
            }
        });
        #[cfg(test)]
        ui.data_mut(|d| {
            d.insert_temp(
                egui::Id::new("test-intent-dependencies-menu"),
                menu.response.rect,
            )
        });
        let _ = menu;
    }
}

#[cfg(test)]
#[path = "../../tests/unit/views/intent_dependencies.rs"]
mod tests;
