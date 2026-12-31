use super::*;

impl HeaderItem {
    const TEXT_INSET: f32 = 29.0;
    pub(crate) const MIN_WIDTH: f32 = Self::TEXT_INSET + 6.0;

    pub(super) fn line(
        ui: &egui::Ui,
        text: String,
        size: f32,
        color: Color32,
        max_width: f32,
    ) -> Arc<Galley> {
        ui.painter().layout_job(design::elided_text_job(
            text,
            FontId::proportional(size),
            color,
            max_width,
            1,
        ))
    }

    pub(super) fn new(
        ui: &egui::Ui,
        icon: &'static str,
        icon_color: Color32,
        sync: Option<SyncBar>,
        name: &str,
        (detail, detail_color): (&str, Color32),
        width: f32,
        tooltip: ComponentTooltip,
    ) -> Self {
        let text_width = (width - Self::MIN_WIDTH).max(0.0);
        Self {
            icon,
            icon_color,
            pulse_icon: false,
            detail_color,
            sync,
            tooltip,
            name: Self::line(ui, name.into(), 12.0, ui.visuals().text_color(), text_width),
            detail: Self::line(ui, detail.into(), 11.0, detail_color, text_width),
        }
    }

    pub(crate) fn width(&self) -> f32 {
        Self::MIN_WIDTH + self.name.size().x.max(self.detail.size().x).ceil()
    }

    pub(crate) fn show(&self, ui: &mut egui::Ui) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(self.width(), design::ICON_BUTTON_SIZE),
            egui::Sense::click(),
        );
        if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 4, design::HOVER_FILL);
        }
        let y = rect.center().y - (self.name.size().y + self.detail.size().y) / 2.0;
        let icon_x = rect.left() + 14.0;
        let line_center = if self.sync.is_some() {
            y + self.name.size().y / 2.0
        } else {
            rect.center().y
        };
        let icon_color = if self.pulse_icon && ui.is_rect_visible(rect) {
            pulse_color(ui.ctx(), self.icon_color)
        } else {
            self.icon_color
        };
        ui.painter().text(
            egui::pos2(icon_x, line_center),
            egui::Align2::CENTER_CENTER,
            self.icon,
            FontId::proportional(18.0),
            icon_color,
        );
        if let Some(sync) = self.sync {
            let bar = egui::Rect::from_center_size(
                egui::pos2(icon_x, rect.bottom() - 9.0),
                egui::vec2(16.0, 4.0),
            );
            if ui.is_rect_visible(bar) {
                ui.painter().rect_filled(bar, 2, sync.color(ui.ctx()));
            }
        }
        let x = rect.left() + Self::TEXT_INSET;
        let text_painter = ui.painter().with_clip_rect(rect);
        text_painter.galley(
            egui::pos2(x, y),
            self.name.clone(),
            ui.visuals().text_color(),
        );
        text_painter.galley(
            egui::pos2(x, y + self.name.size().y),
            self.detail.clone(),
            self.detail_color,
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, self.tooltip.plain_text())
        });
        self.tooltip
            .show(response.on_hover_cursor(egui::CursorIcon::PointingHand))
    }
}
