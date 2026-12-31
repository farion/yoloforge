/// Flat full-width session choice, with a wrapping title and a separate status.
#[cfg(test)]
pub fn session_choice(
    ui: &mut egui::Ui,
    title: &str,
    status: Option<(&str, Color32)>,
    selected: bool,
) -> egui::Response {
    let padding = 10.0;
    let width = ui.available_width();
    let pill = status.map(|(text, color)| {
        let galley = ui.painter().layout_no_wrap(
            text.to_string(),
            egui::FontId::proportional(11.5),
            Color32::WHITE,
        );
        let size = galley.size() + egui::vec2(32.0, 8.0);
        (galley, size, color, labeled_status_icon(text, color))
    });
    let title_width =
        (width - 2.0 * padding - pill.as_ref().map_or(0.0, |(_, size, _, _)| size.x + 12.0))
            .max(1.0);
    let galley = ui.painter().layout(
        title.to_string(),
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().text_color(),
        title_width,
    );
    let content_height = galley
        .size()
        .y
        .max(pill.as_ref().map_or(0.0, |(_, size, _, _)| size.y));
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, (content_height + 2.0 * padding).max(36.0)),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            status.map_or_else(
                || title.to_string(),
                |(text, _)| format!("{title} · {text}"),
            ),
        )
    });
    if selected || response.hovered() || response.has_focus() {
        let color = if selected {
            ui.visuals().selection.bg_fill
        } else {
            ui.visuals().widgets.hovered.bg_fill
        };
        ui.painter().rect_filled(rect, 4, color);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            4,
            egui::Stroke::new(1.0_f32, crate::app::BLUE),
            egui::StrokeKind::Inside,
        );
    }
    let title_lines = galley.rows.len();
    let ink = galley.mesh_bounds;
    let title_y = if title_lines == 1 && ink.is_positive() {
        rect.center().y - ink.center().y
    } else {
        rect.top() + padding
    };
    let title_rect =
        egui::Rect::from_min_size(egui::pos2(rect.left() + padding, title_y), galley.size());
    ui.painter()
        .galley(title_rect.min, galley, ui.visuals().text_color());
    let _pill_rect = pill.map(|(galley, size, color, glyph)| {
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(
                rect.right() - padding - size.x,
                if title_lines == 1 {
                    rect.center().y - size.y / 2.0
                } else {
                    rect.top() + padding
                },
            ),
            size,
        );
        ui.painter()
            .rect_filled(pill_rect, (size.y / 2.0).round() as u8, pill_fill(color));
        paint_status_contents(
            ui.painter(),
            pill_rect,
            24.0,
            galley,
            Some((14.0, color, 0.0, glyph)),
            false,
        );
        pill_rect
    });
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new(("test-session-choice", title)),
            (rect, title_rect, _pill_rect, title_lines),
        )
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
