use super::*;

pub(crate) fn is_project_update(method: &str, path: &str) -> bool {
    method == "PATCH"
        && path
            .strip_prefix("/v1/projects/")
            .is_some_and(|id| id.parse::<ProjectId>().is_ok())
}

pub(super) fn validate_new_copy_path(path: &str) -> Result<(), String> {
    if path.len() > 2048 || path.chars().any(char::is_control) {
        return Err(
            crate::tr!("Der lokale Pfad ist zu lang oder enthält ungültige Zeichen.").into(),
        );
    }
    let path = std::path::Path::new(path);
    if !path.is_absolute() {
        return Err(crate::tr!("Bitte einen absoluten lokalen Pfad angeben.").into());
    }
    if path.exists() {
        if !path.is_dir() {
            return Err(crate::tr!("Der lokale Pfad muss ein Ordner sein.").into());
        }
        let mut entries = std::fs::read_dir(path).map_err(|error| error.to_string())?;
        if entries.next().is_some() {
            return Err(crate::tr!("Wähle für das neue Projekt einen leeren Ordner. Vorhandene Dateien bleiben unverändert.").into());
        }
    }
    Ok(())
}

pub(super) fn validate_import_path(path: &str) -> Result<String, String> {
    if path.len() > 2048
        || path.chars().any(char::is_control)
        || !std::path::Path::new(path).is_absolute()
    {
        return Err(crate::tr!("Bitte einen absoluten lokalen Pfad angeben.").into());
    }
    let path = std::path::Path::new(path)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if !path.is_dir() {
        return Err(crate::tr!("Der lokale Pfad muss ein Ordner sein.").into());
    }
    std::fs::read_dir(&path).map_err(|error| error.to_string())?;
    path.into_os_string()
        .into_string()
        .map_err(|_| crate::tr!("Ungültiger lokaler Pfad.").into())
}

pub(crate) fn same_form_body(method: &str, path: &str, first: &Value, second: &Value) -> bool {
    if method == "PATCH" && path.starts_with("/v1/tickets/") {
        return first.get("status") == second.get("status")
            && first.get("expected_revision") == second.get("expected_revision");
    }
    if method == "POST"
        && path.starts_with("/v1/tasks/")
        && (path.ends_with("/accept-solution") || path.ends_with("/return-to-draft"))
    {
        return first.get("previous_command") == second.get("previous_command")
            && first.get("expected_revision") == second.get("expected_revision");
    }
    first.get("project_id") == second.get("project_id")
        && (!is_project_update(method, path)
            || first.get("name").is_some() == second.get("name").is_some())
}

pub fn json_read(ui: &mut egui::Ui, value: &Value) {
    let text = serde_json::to_string_pretty(value).unwrap_or_default();
    read_text(ui, &text, true);
}

pub fn read_text(ui: &mut egui::Ui, text: &str, monospace: bool) {
    let pages = text.len().div_ceil(16 * 1024).max(1);
    let id = ui.make_persistent_id(("text-page", monospace));
    let mut page = ui
        .data_mut(|d| d.get_temp::<usize>(id))
        .unwrap_or(0)
        .min(pages - 1);
    if pages > 1 {
        ui.horizontal_wrapped(|ui| {
            if design::button(
                ui,
                egui::Button::new(crate::tr!("‹ Vorheriger Textabschnitt")),
                (page == 0).then_some(crate::tr!("Der erste Abschnitt ist bereits sichtbar.")),
            )
            .clicked()
            {
                page -= 1;
            }
            ui.label(crate::tr!(
                "Abschnitt {} / {pages} · {} Bytes vollständig zugänglich",
                page + 1,
                text.len(),
                pages = pages
            ));
            if design::button(
                ui,
                egui::Button::new(crate::tr!("Nächster Textabschnitt ›")),
                (page + 1 >= pages)
                    .then_some(crate::tr!("Der letzte Abschnitt ist bereits sichtbar.")),
            )
            .clicked()
            {
                page += 1;
            }
            if ui.button(crate::tr!("Gesamten Text kopieren")).clicked() {
                ui.ctx().copy_text(text.to_string());
            }
        });
        ui.data_mut(|d| d.insert_temp(id, page));
    }
    let text = text_page(text, page);
    let label = if monospace {
        egui::RichText::new(text).monospace()
    } else {
        egui::RichText::new(text)
    };
    ui.add(egui::Label::new(label).wrap().selectable(true));
}
