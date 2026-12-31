//! Shared presentation for multi-part information; never interprets user text as markup.
use egui::{Response, Ui};

pub(crate) fn tooltip_title(ui: &mut Ui, title: &str) {
    ui.set_max_width((ui.ctx().content_rect().width() - 32.0).clamp(64.0, 440.0));
    ui.add(egui::Label::new(egui::RichText::new(title).strong()).wrap());
}

pub(crate) fn tooltip_heading(ui: &mut Ui, icon: &str, title: &str, color: egui::Color32) {
    let width = ui
        .available_width()
        .min((ui.ctx().content_rect().width() - 32.0).clamp(64.0, 440.0));
    ui.set_max_width(width);
    let text: egui::WidgetText = egui::RichText::new(title).strong().into();
    let mut job = text
        .into_layout_job(ui.style(), egui::FontSelection::Default, egui::Align::Min)
        .as_ref()
        .clone();
    job.wrap.max_width = (width - 32.0).max(1.0);
    job.wrap.break_anywhere = true;
    let title = ui.painter().layout_job(job);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        // Phosphor glyph ink is wider than its font advance. Reserve a real
        // icon slot instead of letting a text Label determine the next x.
        let (slot, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
        super::paint_centered_icon(ui, slot.center(), icon, 20.0, color);
        ui.add(egui::Label::new(title));
    });
}

pub(crate) fn tooltip_section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.add(egui::Label::new(egui::RichText::new(title).strong()).wrap());
}

pub(crate) struct InfoTooltip {
    title: String,
    description: String,
    sections: Vec<(String, String)>,
}

impl InfoTooltip {
    pub(crate) fn new(title: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: description.into(),
            sections: Vec::new(),
        }
    }

    pub(crate) fn section(mut self, title: impl Into<String>, body: impl Into<String>) -> Self {
        let body = body.into();
        if !body.trim().is_empty() {
            self.sections.push((title.into(), body));
        }
        self
    }

    pub(crate) fn plain_text(&self) -> String {
        let mut text = self.title.clone();
        if !self.description.is_empty() {
            text.push('\n');
            text.push_str(&self.description);
        }
        for (title, body) in &self.sections {
            text.push_str(&format!("\n\n{title}\n{body}"));
        }
        text
    }

    pub(crate) fn ui(&self, ui: &mut Ui) {
        tooltip_title(ui, &self.title);
        if !self.description.is_empty() {
            ui.add(egui::Label::new(&self.description).wrap());
        }
        for (title, body) in &self.sections {
            tooltip_section(ui, title);
            ui.add(egui::Label::new(body).wrap());
        }
    }

    pub(crate) fn show(&self, response: Response) -> Response {
        response.on_hover_ui(|ui| self.ui(ui))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/design/info_tooltip/tests.rs"]
mod tests;
