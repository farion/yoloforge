use super::*;

pub(super) fn show_local_copy(
    ui: &mut egui::Ui,
    app: &mut App,
    project: ProjectId,
    confirm_remove: &mut bool,
    height: f32,
) {
    let copy = app
        .settings
        .local_copies
        .iter()
        .find(|c| c.server == app.server && c.project == project);
    let picking = app
        .local_copy_picker
        .is_some()
        .then_some(crate::tr!("Die Ordnerauswahl ist noch geöffnet."));
    let body = egui::ScrollArea::vertical().id_salt(("local-copy-body", *confirm_remove))
        .max_height(design::settings_body_height(ui, ui.cursor().top() + height))
        .min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, |ui| {
            if *confirm_remove {
                if let Some(copy) = copy {
                    ui.add(egui::Label::new(egui::RichText::new(copy.path.as_str()).monospace()).wrap().selectable(true));
                }
                ui.add_space(8.0);
                ui.label(crate::tr!("Entfernt nur die Zuordnung. Dateien bleiben erhalten."));
                return;
            }
            if let Some(project) = app.available_projects().iter().find(|p| p.id == project) {
                ui.label(egui::RichText::new(crate::tr!("Projekt: {}", project.name)).strong());
                ui.add_space(8.0);
            }
            if let Some(copy) = copy {
                ui.label(crate::tr!("Zugeordneter Ordner auf diesem Gerät"));
                ui.add(egui::Label::new(egui::RichText::new(copy.path.as_str()).monospace()).wrap().selectable(true));
            } else {
                ui.label(egui::RichText::new(crate::tr!("Keine lokale Kopie registriert")).strong());
            }
            ui.add_space(8.0);
            if copy.is_none() {
                ui.label(crate::tr!("Wähle einen leeren Ordner oder den Stammordner einer vorhandenen Arbeitskopie des Projekts."));
            }
            ui.label(crate::tr!("Die Ordnerauswahl wird direkt übernommen. Der Factory-Stand wird automatisch abgeglichen, ohne lokale Änderungen zu überschreiben."));
        });
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        let visible_height = body.inner_rect.height().min(body.content_size.y);
        d.insert_temp(
            egui::Id::new("test-local-copy-body"),
            egui::Rect::from_min_size(
                body.inner_rect.min,
                egui::vec2(body.inner_rect.width(), visible_height),
            ),
        );
    });
    let _ = body;
    ui.separator();
    let has_copy = copy.is_some();
    design::dialog_footer(ui, |ui| {
        if *confirm_remove {
            let remove = design::accent_button(
                ui,
                egui::Button::new(crate::tr!("Zuordnung entfernen")),
                picking,
                RED.gamma_multiply(0.7),
            );
            let cancel = ui.button(crate::tr!("Abbrechen"));
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new("test-local-copy-confirm"),
                    (remove.rect, cancel.rect),
                )
            });
            if remove.clicked() {
                app.settings
                    .local_copies
                    .retain(|c| c.server != app.server || c.project != project);
                app.local_copy_status.remove(&project);
                app.clear_local_copy_error(project);
                app.backend.persist(app.settings.clone());
                app.sync_details.refresh = true;
                app.project_notice(
                    ToastKind::Success,
                    Some(project),
                    crate::tr!("Zuordnung entfernt. Dateien bleiben erhalten."),
                );
                *confirm_remove = false;
            } else if cancel.clicked() {
                *confirm_remove = false;
            }
        } else {
            let unsupported = app
                .snapshot
                .as_ref()
                .is_none_or(|s| !server_supports(s, project_sync::TARGETS_CAPABILITY));
            let choose = design::accent_button(
                ui,
                egui::Button::new(if has_copy {
                    crate::tr!("Ordner ändern …")
                } else {
                    crate::tr!("Ordner auswählen …")
                }),
                picking
                    .or(design::offline(app.online))
                    .or(unsupported.then_some(crate::tr!(
                        "Factory-Server für GUI-eigene lokale Kopien aktualisieren."
                    ))),
                BLUE.gamma_multiply(0.7),
            );
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new("test-local-copy-choose"),
                    (choose.rect, choose.enabled()),
                )
            });
            if choose.clicked() {
                app.local_copy_picker = Some((app.server.clone(), project));
                app.backend.choose_local_copy(project);
            }
            if has_copy {
                let remove = design::button(
                    ui,
                    egui::Button::new(crate::tr!("Zuordnung entfernen")),
                    picking,
                );
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new("test-local-copy-remove"), remove.rect)
                });
                if remove.clicked() {
                    *confirm_remove = true;
                }
            }
        }
    });
}

pub(super) fn is_project_usage(path: &str) -> bool {
    path.strip_prefix("/v1/projects/")
        .and_then(|path| path.strip_suffix("/usage"))
        .is_some_and(|id| id.parse::<ProjectId>().is_ok())
}

pub(super) fn usage_load_failed(ui: &mut egui::Ui, message: &str) {
    ui.colored_label(RED, message);
}

pub(super) fn project_usage_summary(
    ui: &mut egui::Ui,
    report: &ProjectUsage,
    project_created_unix_ms: Option<u64>,
    today: chrono::NaiveDate,
) {
    if !report
        .groups
        .iter()
        .any(|group| group.assistant_messages > group.messages_missing_tokens)
    {
        ui.label(crate::tr!("Noch kein Tokenverbrauch erfasst."));
        return;
    }
    // Match the session counters: use input and output, not the separate
    // cache/reasoning counters, whose overlap depends on the provider.
    let total: u128 = report
        .groups
        .iter()
        .map(|group| u128::from(group.tokens.input) + u128::from(group.tokens.output))
        .sum();
    let local_date = |ms| {
        i64::try_from(ms)
            .ok()
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|date| date.with_timezone(&chrono::Local).date_naive())
            .filter(|date| *date <= today)
    };
    let observed = report.first_observed_unix_ms.and_then(local_date);
    let created = project_created_unix_ms
        .filter(|ms| *ms != 0)
        .and_then(local_date);
    let start = observed.or(created);
    let since_label = if observed.is_none() && created.is_some() {
        crate::tr!("Berechnet seit Projektanlage")
    } else {
        crate::tr!("Erfasst seit")
    };
    let average = start.map(|start| {
        let days = (today - start).num_days() as u128 + 1;
        (total + days / 2) / days
    });
    for (label, value) in [
        (crate::tr!("Tokens insgesamt"), german_count(total)),
        (
            since_label,
            start.map_or_else(
                || crate::tr!("Unbekannt").into(),
                |date| date.format("%d.%m.%Y").to_string(),
            ),
        ),
        (
            crate::tr!("Durchschnitt pro Tag"),
            average.map_or_else(
                || crate::tr!("Nicht verfügbar").into(),
                |count| format!("{} Tokens", german_count(count)),
            ),
        ),
    ] {
        design::settings_field(ui, label, |ui| {
            ui.strong(value);
        });
    }
}

pub(super) fn german_count(value: u128) -> String {
    let digits = value.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.bytes().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push('.');
        }
        formatted.push(char::from(digit));
    }
    formatted
}

pub(super) fn history_line(
    ui: &mut egui::Ui,
    at: u64,
    message: impl Into<egui::RichText>,
    color: egui::Color32,
) {
    ui.horizontal_top(|ui| {
        ui.colored_label(MUTED, timestamp(at));
        ui.add(egui::Label::new(message.into().color(color)).wrap());
    });
}
