use super::*;

pub(crate) fn clipboard_image_menu(
    response: &egui::Response,
    original_selected: bool,
    enabled: bool,
) -> Option<bool> {
    let mut selection = None;
    response.context_menu(|ui| {
        for (original, label) in [
            (false, crate::tr!("JPEG (komprimiert)")),
            (true, crate::tr!("Original (PNG etc.)")),
        ] {
            let choice = ui.add_enabled(
                enabled,
                egui::Button::selectable(original_selected == original, label),
            );
            #[cfg(test)]
            ui.data_mut(|data| {
                data.insert_temp(
                    egui::Id::new(("test-clipboard-variant", original)),
                    choice.rect,
                );
            });
            if choice.clicked() {
                selection = Some(original);
                ui.close();
            }
        }
    });
    selection
}

/// Overlay only: progress must never advance the surrounding image row.
pub(crate) fn image_loading_bar(ui: &mut egui::Ui, rect: egui::Rect) -> egui::Rect {
    let bar = egui::Rect::from_min_size(
        egui::pos2(rect.left(), (rect.bottom() - 6.0).max(rect.top())),
        egui::vec2(rect.width(), rect.height().min(6.0)),
    );
    let mut overlay = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("image-progress")
            .max_rect(bar),
    );
    overlay.set_clip_rect(bar.intersect(ui.clip_rect()));
    overlay.add(
        egui::ProgressBar::new(0.0)
            .animate(true)
            .desired_width(bar.width())
            .desired_height(bar.height()),
    );
    bar
}

/// Compact preview with metadata only on hover and a separate remove action.

pub fn attachment_tile(
    ui: &mut egui::Ui,
    name: &str,
    detail: &str,
    blocked: Option<&str>,
    preview: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> bool {
    attachment_tile_mode(ui, name, detail, true, blocked, preview)
}

pub fn attachment_preview_tile(
    ui: &mut egui::Ui,
    name: &str,
    detail: &str,
    preview: impl FnOnce(&mut egui::Ui) -> egui::Response,
) {
    attachment_tile_mode(ui, name, detail, false, None, preview);
}

pub(super) fn attachment_tile_mode(
    ui: &mut egui::Ui,
    name: &str,
    detail: &str,
    removable: bool,
    blocked: Option<&str>,
    preview: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(ATTACHMENT_SIZE, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 4, Color32::from_rgb(36, 40, 48));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(4.0)).layout(
        egui::Layout::centered_and_justified(egui::Direction::TopDown),
    ));
    child.set_clip_rect(rect.shrink(4.0).intersect(ui.clip_rect()));
    let content = preview(&mut child);
    InfoTooltip::new(name, "")
        .section(crate::tr!("Datei"), detail)
        .show(response.union(content));
    if !removable {
        return false;
    }
    let close_rect = egui::Rect::from_min_size(
        rect.right_top() + egui::vec2(-26.0, 2.0),
        egui::vec2(24.0, 24.0),
    );
    let mut overlay = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(response.id.with("remove"))
            .max_rect(close_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    overlay.spacing_mut().button_padding = egui::vec2(2.0, 2.0);
    overlay.spacing_mut().interact_size = egui::vec2(24.0, 24.0);
    let close = overlay.add_enabled(
        blocked.is_none(),
        egui::Button::new(RichText::new(egui_phosphor::regular::X).size(16.0))
            .min_size(close_rect.size())
            .fill(Color32::from_black_alpha(190))
            .corner_radius(4),
    );
    let close = action_tooltip(ui, close, blocked);
    let label = crate::tr!("Anhang {name} entfernen", name = name);
    close.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &label)
    });
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new(("test-attachment-remove", name)), close.rect);
        data.insert_temp(egui::Id::new(("test-attachment-tile", name)), rect);
    });
    close.on_hover_text(label).clicked()
}

/// Render captured text as text, never as HTML/Markdown or a local file URL.

pub fn file_thumbnail(ui: &mut egui::Ui, file: &factory_core::PromptFile) -> egui::Response {
    let rect = ui.max_rect();
    let response = ui.allocate_rect(rect, egui::Sense::hover());
    if let Some(text) = attachment_text(file) {
        let font = egui::FontId::monospace(8.0);
        let line_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
        let rows = (rect.height() / line_height).floor().max(1.0) as usize;
        let galley = ui.painter().layout_job(elided_text_job(
            text,
            font,
            crate::app::MUTED,
            rect.width(),
            rows,
        ));
        ui.painter().galley(rect.min, galley, crate::app::MUTED);
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            egui_phosphor::regular::FILE,
            egui::FontId::proportional(32.0),
            crate::app::MUTED,
        );
    }
    response
}

pub(super) fn attachment_text(file: &factory_core::PromptFile) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let extension = file
        .name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let textual = file.mime.starts_with("text/")
        || matches!(
            file.mime.as_str(),
            "application/json" | "application/xml" | "application/javascript"
        )
        || matches!(
            extension.as_str(),
            "html"
                | "htm"
                | "xml"
                | "svg"
                | "json"
                | "css"
                | "scss"
                | "js"
                | "jsx"
                | "ts"
                | "tsx"
                | "rs"
                | "py"
                | "txt"
                | "md"
                | "csv"
                | "toml"
                | "yaml"
                | "yml"
                | "log"
                | "sh"
                | "sql"
        );
    if !textual {
        return None;
    }
    // Only decode a bounded prefix, even for a multi-megabyte attachment.
    let prefix = file.data.as_bytes().get(..file.data.len().min(2048))?;
    let bytes = STANDARD.decode(prefix).ok()?;
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()?
        }
        Err(_) => return None,
    };
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return None;
    }
    let mut preview = text.lines().take(12).collect::<Vec<_>>().join("\n");
    if prefix.len() < file.data.len() || text.len() < bytes.len() || text.lines().count() > 12 {
        preview.push('…');
    }
    Some(preview)
}

pub fn attachment_details(mime: &str, data: &str) -> String {
    let bytes = data.len() / 4 * 3
        - data
            .bytes()
            .rev()
            .take_while(|b| *b == b'=')
            .count()
            .min(data.len() / 4 * 3);
    if bytes < 1024 {
        format!("{mime} · {bytes} B")
    } else {
        format!("{mime} · {:.1} KiB", bytes as f64 / 1024.0)
    }
}

pub fn number(ui: &mut egui::Ui, value: &mut u64) -> egui::Response {
    ui.scope(|ui| {
        // DragValue reuses button padding for its internal text editor.
        ui.spacing_mut().button_padding = egui::vec2(10.0, 8.0);
        ui.add(egui::DragValue::new(value).range(0..=u64::MAX))
    })
    .inner
}
