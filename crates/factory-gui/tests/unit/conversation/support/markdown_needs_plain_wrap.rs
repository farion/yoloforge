#[cfg(test)]
fn markdown_needs_plain_wrap(ui: &egui::Ui, text: &str) -> bool {
    markdown_prepare::Prose::new(text, 0..text.len()).needs_plain_wrap(ui)
}
