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
                let menu = egui::containers::menu::MenuButton::new(crate::tr!("Abhängigkeiten"))
                    .config(
                        egui::containers::menu::MenuConfig::new()
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                    )
                    .ui(ui, |ui| {
                        self.choices.load(app, &path);
                        ui.set_width(560.0_f32.min(ui.ctx().content_rect().width() - 48.0));
                        ui.horizontal(|ui| {
                            ui.label(egui_phosphor::regular::MAGNIFYING_GLASS);
                            let search = ui.add(
                                design::singleline(&mut self.dependency_search)
                                    .desired_width(ui.available_width())
                                    .hint_text(design::input_hint(crate::tr!("Suchen …"))),
                            );
                            #[cfg(test)]
                            ui.data_mut(|d| {
                                d.insert_temp(egui::Id::new("test-dependency-search"), search.rect)
                            });
                            let _ = search;
                        });
                        ui.add_space(8.0);
                        if let Some(error) = &self.choices.error {
                            ui.label(error);
                            if ui.button(crate::tr!("Erneut laden")).clicked() {
                                self.choices.fetch(app, &path);
                            }
                        }
                        let query = self.dependency_search.to_lowercase();
                        let list = egui::ScrollArea::vertical()
                            .min_scrolled_height(240.0)
                            .max_height(360.0)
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
                                        crate::tr!("Selbstbezug")
                                    } else {
                                        crate::tr!("Zyklische Abhängigkeit")
                                    };
                                    let text = if item.cycle {
                                        format!("{label} – {reason}")
                                    } else {
                                        label
                                    };
                                    let checkbox = ui.add_enabled(
                                        !item.cycle,
                                        egui::Checkbox::new(&mut checked, text),
                                    );
                                    #[cfg(test)]
                                    ui.data_mut(|d| {
                                        d.insert_temp(
                                            egui::Id::new(("test-dependency-row", item.id)),
                                            checkbox.rect,
                                        )
                                    });
                                    if checkbox.changed() {
                                        if checked {
                                            selected.push(item.id);
                                        } else {
                                            selected.retain(|id| *id != item.id);
                                        }
                                    }
                                }
                            });
                        #[cfg(test)]
                        ui.data_mut(|d| {
                            d.insert_temp(egui::Id::new("test-dependency-list"), list.inner_rect)
                        });
                        let _ = list;
                    });
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-dependency-menu"), menu.0.rect));
                let _ = menu;
                selected.retain(|id| {
                    let key = self
                        .choices
                        .value
                        .iter()
                        .flatten()
                        .find(|row| row.id == *id)
                        .map_or_else(|| id.to_string(), |row| row.key.clone());
                    let pill = ui
                        .scope(|ui| {
                            ui.spacing_mut().button_padding = egui::vec2(12.0, 7.0);
                            ui.add(
                                egui::Button::new(format!("{key} {}", egui_phosphor::regular::X))
                                    .corner_radius(18),
                            )
                            .on_hover_text(crate::tr!("Entfernen"))
                        })
                        .inner;
                    #[cfg(test)]
                    ui.data_mut(|d| {
                        d.insert_temp(egui::Id::new(("test-dependency-pill", *id)), pill.rect)
                    });
                    !pill.clicked()
                });
            });
        });
        if selected.as_slice() != self.draft.depends_on.as_deref().unwrap_or_default() {
            self.draft.depends_on = Some(selected);
            self.dirty = true;
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/dialogs/dependencies.rs"]
mod tests;
