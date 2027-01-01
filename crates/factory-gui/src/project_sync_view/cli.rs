//! Bounded, cursor-based sync output. Presentation has no sync side effects.
use super::*;
use factory_protocol::sync_cli::{Line, Page as CliPage};
use std::collections::{BTreeSet, VecDeque};

const MAX_LINES: usize = 5_000;
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct State {
    scope: Option<(String, ProjectId)>,
    connection: Option<(u64, BootId)>,
    reader: Option<crate::backend::sync_cli::CliRead>,
    cursor: u64,
    lines: VecDeque<Line>,
    bytes: usize,
    truncated: bool,
    error: Option<String>,
    expanded: bool,
    source: Option<String>,
}

impl State {
    fn append(&mut self, page: CliPage) {
        if page.truncated && page.cursor < self.cursor {
            self.lines.clear();
            self.bytes = 0;
        }
        self.cursor = page.cursor;
        self.error = None;
        self.truncated |= page.truncated;
        for line in page.lines {
            for text in line.text.lines() {
                self.bytes += line.source.len() + text.len();
                self.lines.push_back(Line {
                    source: line.source.clone(),
                    text: text.into(),
                    at_ms: line.at_ms,
                });
            }
        }
        while self.lines.len() > MAX_LINES || self.bytes > MAX_BYTES {
            if let Some(line) = self.lines.pop_front() {
                self.bytes -= line.source.len() + line.text.len();
                self.truncated = true;
            }
        }
    }

    fn filtered(&self) -> impl DoubleEndedIterator<Item = &Line> {
        self.lines.iter().filter(|line| {
            self.source
                .as_ref()
                .is_none_or(|source| source == &line.source)
        })
    }

    fn preview(&self) -> Vec<&Line> {
        let mut lines: Vec<_> = self
            .filtered()
            .rev()
            .filter(|line| !line.text.trim().is_empty())
            .take(3)
            .collect();
        lines.reverse();
        lines
    }

    fn copy_text(&self) -> String {
        self.filtered()
            .map(|line| {
                format!(
                    "{} [{}] {}",
                    crate::model::timestamp(line.at_ms),
                    line.source,
                    line.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub(crate) fn poll(app: &mut App) {
    let scope = app
        .settings
        .project
        .map(|project| (app.server.clone(), project));
    if app.sync_cli.scope != scope {
        app.sync_cli = State {
            scope,
            ..Default::default()
        };
    }
    let connection = app
        .snapshot
        .as_ref()
        .map(|snapshot| (app.backend.generation, snapshot.boot_id));
    if connection.is_some() && app.sync_cli.connection != connection {
        app.sync_cli.reader = None;
        // A server restart starts a new output journal. Reconnecting to the
        // same boot keeps the cursor and resumes without replaying old output.
        if app.sync_cli.connection.map(|(_, boot)| boot) != connection.map(|(_, boot)| boot) {
            app.sync_cli.cursor = 0;
        }
        app.sync_cli.connection = connection;
    }
    let visible = app.active_tab == 0
        && app.settings.page == crate::model::Page::Synchronization
        && app.settings.sync_live_cli;
    if !visible || !app.online || !app.backend.is_connected() || connection.is_none() {
        app.sync_cli.reader = None;
        return;
    }
    if app.sync_cli.reader.is_none() {
        if let Some((_, project)) = &app.sync_cli.scope {
            app.sync_cli.reader = app.backend.sync_cli(*project, app.sync_cli.cursor);
        }
    }
    loop {
        let message = app
            .sync_cli
            .reader
            .as_mut()
            .and_then(|reader| reader.rx.try_recv().ok());
        match message {
            Some(Ok(page)) => app.sync_cli.append(page),
            Some(Err(error)) => app.sync_cli.error = Some(error),
            None => break,
        }
    }
}

pub(crate) fn header_toggle(ui: &mut egui::Ui, app: &mut App) {
    let response = design::cli_toggle(
        ui,
        app.settings.sync_live_cli,
        crate::tr!("Live-CLI"),
        crate::tr!("Git-Ausgabe anzeigen"),
    );
    #[cfg(test)]
    ui.data_mut(|data| {
        data.insert_temp(egui::Id::new("test-sync-cli-toggle"), response.rect);
    });
    if response.clicked() {
        app.settings.sync_live_cli = !app.settings.sync_live_cli;
        app.settings_dirty = true;
        poll(app);
    }
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut App) {
    poll(app);
    if !app.settings.sync_live_cli {
        return;
    }
    let state = &mut app.sync_cli;
    if let Some(error) = &state.error {
        ui.colored_label(
            RED,
            crate::tr!("CLI-Ausgabe konnte nicht geladen werden: {}", error),
        );
        if app.online {
            ui.label(crate::tr!("Der Abruf wird wiederholt."));
        }
    }
    if !app.online {
        ui.label(crate::tr!(
            "Offline · Ausgabe wird nach Wiederverbindung fortgesetzt."
        ));
    }
    if state.truncated {
        ui.colored_label(
            AMBER,
            crate::tr!("Protokollgrenze erreicht; ältere Ausgabe wurde verworfen."),
        );
    }
    if state.lines.is_empty() {
        ui.label(crate::tr!("Warte auf Ausgabe der Sync-Prozesse."));
    }
    ui.horizontal(|ui| {
        let label = if state.expanded {
            crate::tr!("Ausgabe einklappen")
        } else {
            crate::tr!("Ausgabe aufklappen")
        };
        if ui.button(label).clicked() {
            state.expanded = !state.expanded;
        }
        let sources: BTreeSet<_> = state.lines.iter().map(|line| line.source.clone()).collect();
        egui::ComboBox::from_id_salt("sync-cli-source")
            .selected_text(state.source.as_deref().unwrap_or(crate::tr!("Alle Geräte")))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.source, None, crate::tr!("Alle Geräte"));
                for source in sources {
                    ui.selectable_value(&mut state.source, Some(source.clone()), source);
                }
            });
        if ui.button(crate::tr!("Ausgabe kopieren")).clicked() {
            let text = state.copy_text();
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
    });
    if state.expanded {
        let output = egui::ScrollArea::both()
            .id_salt("sync-cli-output")
            .max_height(280.0)
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: false,
                ..egui::scroll_area::ScrollSource::ALL
            })
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add(
                    egui::Label::new(
                        RichText::new(state.copy_text())
                            .monospace()
                            .size(crate::conversation::CLI_FONT_SIZE),
                    )
                    .selectable(true)
                    .wrap_mode(egui::TextWrapMode::Extend),
                );
            });
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::new("test-sync-cli-scroll"),
                (output.inner_rect, output.state.offset),
            )
        });
        let _ = output;
    } else {
        let font = egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE);
        let height = ui.fonts_mut(|fonts| fonts.row_height(&font));
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height * 3.0),
            egui::Sense::click(),
        );
        let painter = ui.painter().with_clip_rect(rect);
        for (index, line) in state.preview().into_iter().enumerate() {
            painter.text(
                rect.min + egui::vec2(0.0, index as f32 * height),
                egui::Align2::LEFT_TOP,
                format!("[{}] {}", line.source, line.text),
                font.clone(),
                ui.visuals().text_color(),
            );
        }
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            state.expanded = true;
        }
    }
    ui.add_space(12.0);
}

#[cfg(test)]
#[path = "../../tests/unit/project_sync_view/cli_tests.rs"]
mod tests;
