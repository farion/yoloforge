use super::*;

impl App {
    pub(super) fn diagnostics(&mut self, ui: &mut egui::Ui) {
        self.log_contents(ui);
    }

    pub(super) fn log_contents(&mut self, ui: &mut egui::Ui) {
        self.runner_process_logs
            .poll(&self.server, &self.local_runners, ui.ctx());
        let mut runners = std::collections::BTreeMap::new();
        runners.extend(
            self.local_runners
                .iter()
                .filter(|runner| runner.server == self.server)
                .map(|runner| (runner.id, runner.name.clone())),
        );
        if let Some(snapshot) = &self.snapshot {
            runners.extend(snapshot.runners.iter().map(|r| (r.id, r.name.clone())));
        }
        for id in &self.events.runners {
            runners.entry(*id).or_insert_with(|| id.to_string());
        }
        for (_, id, _, _) in &self.runner_log {
            runners.entry(*id).or_insert_with(|| id.to_string());
        }
        let source_name = |source| log_source_name(&runners, source);
        let filters_inline = ui
            .horizontal(|ui| {
                let export =
                    design::button(ui, egui::Button::new(crate::tr!("Log exportieren")), None);
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-log-export-open"), export.rect));
                if export.clicked() {
                    self.log_export_options = Some(true);
                }
                let local = self.runner_process_logs.has_older(self.log_source);
                let remote = self.log_source != Some(LogSource::Gui) && self.event_before.is_some();
                let disabled = design::offline(self.online).or(self
                    .events_loading
                    .then_some(crate::tr!("Ältere Einträge werden gerade geladen.")));
                if (local || remote)
                    && design::button(
                        ui,
                        egui::Button::new(crate::tr!("Ältere Einträge laden")),
                        if local { None } else { disabled },
                    )
                    .clicked()
                {
                    if local {
                        self.runner_process_logs.load_older(self.log_source);
                        ui.ctx().request_repaint();
                    }
                    if remote && self.online && !self.events_loading {
                        self.events_loading = true;
                        self.backend.history(self.event_before);
                    }
                }
                // Wrap the filters as a group rather than overlapping the actions.
                let fits = ui.available_width() >= 410.0;
                if fits {
                    self.log_filters(ui, &runners);
                }
                fits
            })
            .inner;
        if !filters_inline {
            ui.horizontal(|ui| self.log_filters(ui, &runners));
        }
        use crate::{diagnostics::Severity, log_view::Row};
        let mut rows: Vec<_> = self
            .action_errors
            .iter()
            .map(|(time, message)| {
                Row::message(
                    *time,
                    LogSource::Gui,
                    Severity::Error,
                    message.clone().into(),
                )
            })
            .collect();
        rows.extend(self.gui_log.iter().rev().map(|(time, level, message)| {
            Row::message(*time, LogSource::Gui, *level, message.clone().into())
        }));
        rows.extend(self.runner_log.iter().map(|(time, id, level, message)| {
            Row::message(
                *time,
                LogSource::Runner(*id),
                *level,
                message.clone().into(),
            )
        }));
        rows.extend(
            self.client_error
                .iter()
                .chain(&self.instance_error)
                .map(|error| {
                    Row::message(0, LogSource::Gui, Severity::Error, error.clone().into())
                }),
        );
        rows.extend(self.tabs.iter().flat_map(|tab| {
            tab.archive_errors.values().map(|error| {
                Row::message(
                    0,
                    LogSource::Gui,
                    Severity::Error,
                    format!("OpenCode · {}: {error}", tab.title).into(),
                )
            })
        }));
        rows.extend(self.task_errors.iter().map(|(id, (_, error))| {
            Row::message(
                0,
                LogSource::Gui,
                Severity::Error,
                format!("{id}: {error}").into(),
            )
        }));
        self.log_view.update(
            &self.events,
            self.runner_process_logs.revision,
            &self.runner_process_logs.rows,
            rows,
            self.log_source,
            self.log_severity,
        );
        #[cfg(test)]
        ui.data_mut(|data| {
            data.insert_temp(
                egui::Id::new("test-log-area"),
                ui.available_rect_before_wrap(),
            )
        });
        egui::Frame::new()
            .fill(egui::Color32::BLACK)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.style_mut().override_font_id =
                    Some(egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE));
                if self.online
                    && self.events_loading
                    && !self.events.initialized
                    && self.action_errors.is_empty()
                    && self.gui_log.is_empty()
                    && self.runner_log.is_empty()
                    && self.client_error.is_none()
                    && self.instance_error.is_none()
                {
                    crate::skeleton::show(ui, crate::skeleton::Kind::History);
                    return;
                }
                self.log_view.show(ui, &source_name);
            });
        if let Some(anonymized) = log_export_dialog(ui.ctx(), &mut self.log_export_options) {
            self.backend
                .save_log(self.log_view.export_rows(), anonymized, move |source| {
                    log_source_name(&runners, source)
                });
        }
    }

    pub(super) fn log_filters(&mut self, ui: &mut egui::Ui, runners: &BTreeMap<RunnerId, String>) {
        let source_name = |source| log_source_name(runners, source);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let source_filter = egui::ComboBox::from_id_salt("log-source")
                .selected_text(
                    self.log_source
                        .map_or_else(|| crate::tr!("Alle Komponenten").into(), &source_name),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.log_source, None, crate::tr!("Alle Komponenten"));
                    for source in [LogSource::Gui, LogSource::Factory]
                        .into_iter()
                        .chain(runners.keys().copied().map(LogSource::Runner))
                    {
                        let response = ui.selectable_value(
                            &mut self.log_source,
                            Some(source),
                            source_name(source),
                        );
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(
                                egui::Id::new(("test-log-source-option", source)),
                                response.rect,
                            )
                        });
                        let _ = response;
                    }
                });
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    egui::Id::new("test-log-source-filter"),
                    source_filter.response.rect,
                )
            });
            let _ = source_filter;
            let severity_filter = egui::ComboBox::from_id_salt("log-severity")
                .width(85.0)
                .selected_text(self.log_severity.label())
                .show_ui(ui, |ui| {
                    for level in crate::diagnostics::Severity::ALL {
                        let response =
                            ui.selectable_value(&mut self.log_severity, level, level.label());
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(
                                egui::Id::new(("test-log-severity-option", level)),
                                response.rect,
                            )
                        });
                        let _ = response;
                    }
                });
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    egui::Id::new("test-log-severity-filter"),
                    severity_filter.response.rect,
                )
            });
            severity_filter
                .response
                .on_hover_text(crate::tr!("Zeigt diese Severity und alle höheren Stufen."));
            ui.label(crate::tr!("Severity"));
        });
    }
}
