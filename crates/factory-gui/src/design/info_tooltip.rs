//! Shared presentation for multi-part information; never interprets user text as markup.
use egui::{Response, Ui};

pub(crate) fn tooltip_title(ui: &mut Ui, title: &str) {
    ui.set_max_width((ui.ctx().content_rect().width() - 32.0).clamp(64.0, 440.0));
    ui.add(egui::Label::new(egui::RichText::new(title).strong()).wrap());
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
        Self { title: title.into(), description: description.into(), sections: Vec::new() }
    }

    pub(crate) fn section(mut self, title: impl Into<String>, body: impl Into<String>) -> Self {
        let body = body.into();
        if !body.trim().is_empty() { self.sections.push((title.into(), body)); }
        self
    }

    pub(crate) fn plain_text(&self) -> String {
        let mut text = self.title.clone();
        if !self.description.is_empty() { text.push('\n'); text.push_str(&self.description); }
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
mod tests {
    use super::*;

    #[test]
    fn structured_tooltip_keeps_original_text_and_skips_empty_sections() {
        let info = InfoTooltip::new("Title", "**literal**, <data>\nsecond line")
            .section("Details", "first\n\nlast").section("Empty", " ");
        assert_eq!(info.plain_text(), "Title\n**literal**, <data>\nsecond line\n\nDetails\nfirst\n\nlast");
    }

    #[test]
    fn structured_tooltip_wraps_and_separates_sections_on_small_screens() {
        for width in [240.0, 900.0] {
            let ctx = egui::Context::default();
            let info = InfoTooltip::new("Title", "A longer description that should wrap on a narrow screen.")
                .section("Details", "Body").section("Status", "Ready");
            let mut rows = Vec::new();
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    info.ui(ui);
                    assert!(ui.min_rect().right() <= width);
                });
            });
            // Inspect the actual laid-out labels rather than an independent sizing formula.
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| info.ui(ui));
            });
            for shape in output.shapes {
                if let egui::Shape::Text(text) = shape.shape {
                    rows.push((text.galley.text().to_owned(), text.pos.y));
                }
            }
            let y = |label: &str| rows.iter().find(|(text, _)| text == label).unwrap().1;
            assert!(y("Details") > y("Title") + 8.0);
            assert!(y("Status") > y("Body") + 8.0);
        }
    }
}
