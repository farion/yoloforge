use super::*;

impl TaskDialog {
    pub(super) fn dependency_picker(&mut self, ui: &mut egui::Ui, app: &mut App, editable: bool) {
        let mut path = format!("/v1/projects/{}/dependencies", self.draft.project);
        if let Some(id) = self.draft.ticket {
            path.push_str(&format!("?intent={id}"));
        }
        self.choices.settle(app);
        let mut selected = self.draft.depends_on.clone().unwrap_or_default();
        if !selected.is_empty() {
            self.choices.load(app, &path);
        }
        ui.add_enabled_ui(editable, |ui| {
            ui.horizontal_wrapped(|ui| {
                egui::containers::menu::MenuButton::new("Abhängigkeiten")
                    .config(
                        egui::containers::menu::MenuConfig::new()
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                    )
                    .ui(ui, |ui| {
                        self.choices.load(app, &path);
                        ui.set_max_width(450.);
                        ui.text_edit_singleline(&mut self.dependency_search);
                        if let Some(error) = &self.choices.error {
                            ui.label(error);
                            if ui.button("Erneut laden").clicked() {
                                self.choices.fetch(app, &path);
                            }
                        }
                        let query = self.dependency_search.to_lowercase();
                        egui::ScrollArea::vertical()
                            .max_height(280.)
                            .show(ui, |ui| {
                                for item in self.choices.value.iter().flatten() {
                                    let label = format!(
                                        "{} · {} · {}",
                                        item.key,
                                        item.title,
                                        intent_status_label(item.status)
                                    );
                                    if !label.to_lowercase().contains(&query) {
                                        continue;
                                    }
                                    let mut checked = selected.contains(&item.id);
                                    let reason = if Some(item.id) == self.draft.ticket {
                                        "Selbstbezug"
                                    } else {
                                        "Zyklische Abhängigkeit"
                                    };
                                    let text = if item.cycle {
                                        format!("{label} – {reason}")
                                    } else {
                                        label
                                    };
                                    if ui
                                        .add_enabled(
                                            !item.cycle,
                                            egui::Checkbox::new(&mut checked, text),
                                        )
                                        .changed()
                                    {
                                        if checked {
                                            selected.push(item.id);
                                        } else {
                                            selected.retain(|id| *id != item.id);
                                        }
                                    }
                                }
                            });
                    });
                selected.retain(|id| {
                    let key = self
                        .choices
                        .value
                        .iter()
                        .flatten()
                        .find(|row| row.id == *id)
                        .map_or_else(|| id.to_string(), |row| row.key.clone());
                    !ui.small_button(format!("{key} ×")).clicked()
                });
            });
        });
        if selected.as_slice() != self.draft.depends_on.as_deref().unwrap_or_default() {
            self.draft.depends_on = Some(selected);
            self.dirty = true;
        }
    }
}
