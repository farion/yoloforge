use super::*;

pub(crate) fn choice_tile(
    ui: &mut egui::Ui,
    side: f32,
    icon: &str,
    label: &str,
    blocked: Option<&str>,
) -> egui::Response {
    let response = action_widget(
        ui,
        |ui: &mut egui::Ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
            let active =
                response.hovered() || response.has_focus() || response.is_pointer_button_down_on();
            ui.painter().rect_filled(
                rect,
                10,
                if active {
                    HOVER_FILL
                } else {
                    ui.visuals().widgets.inactive.bg_fill
                },
            );
            let text_color = ui.visuals().text_color();
            let icon_color = if ui.is_enabled() {
                crate::app::BLUE
            } else {
                text_color
            };
            let glyph = ui.painter().layout_no_wrap(
                icon.into(),
                egui::FontId::proportional(32.0),
                icon_color,
            );
            let mut job = egui::text::LayoutJob::simple(
                label.into(),
                egui::TextStyle::Button.resolve(ui.style()),
                text_color,
                (side - 40.0).max(1.0),
            );
            job.halign = egui::Align::Center;
            let title = ui.painter().layout_job(job);
            let gap = 16.0;
            let top = rect.center().y
                - (glyph.mesh_bounds.height() + gap + title.mesh_bounds.height()) / 2.0;
            let icon_pos = egui::pos2(
                rect.center().x - glyph.mesh_bounds.center().x,
                top - glyph.mesh_bounds.top(),
            );
            let title_pos = egui::pos2(
                rect.center().x - title.mesh_bounds.center().x,
                top + glyph.mesh_bounds.height() + gap - title.mesh_bounds.top(),
            );
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    egui::Id::new(("test-choice-tile-content", label)),
                    (
                        rect,
                        glyph.mesh_bounds.translate(icon_pos.to_vec2()),
                        title.mesh_bounds.translate(title_pos.to_vec2()),
                    ),
                )
            });
            ui.painter().galley(icon_pos, glyph, icon_color);
            ui.painter().galley(title_pos, title, text_color);
            response
        },
        blocked,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
