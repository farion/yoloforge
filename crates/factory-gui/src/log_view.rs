use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use crate::{
    diagnostics::Severity,
    model::timestamp,
    views::{log_event_message, log_event_source, LogSource},
};
use factory_core::RunnerId;
use factory_protocol::FactoryEvent;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Row(u64, LogSource, Severity, Arc<String>, &'static str);

impl Row {
    pub fn message(time: u64, source: LogSource, severity: Severity, message: Arc<String>) -> Self {
        Self(time, source, severity, message, "log.message")
    }

    fn line(&self, source_name: impl FnOnce(LogSource) -> String) -> String {
        let Self(time, source, severity, message, _) = self;
        let time = if *time == 0 {
            "—".into()
        } else {
            timestamp(*time)
        };
        let prefix = format!(
            "{time}  [{}]  [{}]  ",
            severity.label(),
            source_name(*source)
        );
        if message.contains('\n') {
            format!("{prefix}{}", message.replace('\n', &format!("\n{prefix}")))
        } else {
            format!("{prefix}{message}")
        }
    }

    fn anonymous_line(&self) -> String {
        let component = match self.1 {
            LogSource::Gui => "GUI",
            LogSource::Factory => "Factory",
            LogSource::Runner(_) => "Runner",
        };
        format!("[{}]  [{component}]  {}", self.2.label(), self.4)
    }
}

// Only constants may reach the anonymous export. Even structured input can contain free text.
fn anonymous_event(event: &FactoryEvent) -> &'static str {
    match (event.kind.as_str(), event.payload["state"].as_str()) {
        ("command.updated", Some("accepted")) => "command.accepted",
        ("command.updated", Some("succeeded")) => "command.succeeded",
        ("command.updated", Some("failed")) => "command.failed",
        ("command.created", _) => "command.created",
        ("command.updated", _) => "command.updated",
        ("project.created", _) => "project.created",
        ("project.updated", _) => "project.updated",
        ("project.sync", _) => "project.sync",
        ("ticket.created", _) => "ticket.created",
        ("ticket.updated", _) => "ticket.updated",
        ("question.created", _) => "question.created",
        ("question.updated", _) => "question.updated",
        _ => "factory.event",
    }
}

pub(crate) fn export_text(
    rows: &[Row],
    anonymized: bool,
    source_name: impl Fn(LogSource) -> String,
) -> String {
    let mut text = String::new();
    for row in rows {
        let line = if anonymized {
            row.anonymous_line()
        } else {
            row.line(&source_name)
        };
        text.push_str(&line);
        text.push('\n');
    }
    text
}

#[derive(Default)]
pub(crate) struct Events {
    rows: BTreeMap<u64, Row>,
    pub runners: BTreeSet<RunnerId>,
    pub initialized: bool,
    revision: u64,
}

impl Events {
    pub fn clear(&mut self) {
        self.rows.clear();
        self.runners.clear();
        self.initialized = false;
        self.revision += 1;
    }

    pub fn push(&mut self, event: FactoryEvent) {
        if let std::collections::btree_map::Entry::Vacant(slot) = self.rows.entry(event.sequence) {
            let source = log_event_source(&event);
            if let LogSource::Runner(id) = source {
                self.runners.insert(id);
            }
            slot.insert(Row(
                event.created_unix_ms,
                source,
                crate::diagnostics::event_severity(&event),
                log_event_message(&event).into(),
                anonymous_event(&event),
            ));
            self.revision += 1;
        }
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/log_view/support/Events.rs"
));

#[derive(Default)]
pub(crate) struct View {
    key: Option<(u64, u64, Option<LogSource>, Severity)>,
    local: Vec<Row>,
    rows: Vec<Row>,
    list: egui_virtual_list::VirtualList,
    offset: f32,
}

impl View {
    pub fn update(
        &mut self,
        events: &Events,
        process_revision: u64,
        process: &[crate::runner_logs::Row],
        local: Vec<Row>,
        source: Option<LogSource>,
        severity: Severity,
    ) {
        let key = (events.revision, process_revision, source, severity);
        if self.key == Some(key) && self.local == local {
            return;
        }
        let matches =
            |s, level| source.is_none_or(|selected| selected == s) && severity.includes(level);
        let mut rows: Vec<_> = local
            .iter()
            .filter(|row| matches(row.1, row.2))
            .cloned()
            .collect();
        rows.extend(process.iter().rev().filter_map(|row| {
            let source = LogSource::Runner(row.runner);
            matches(source, row.severity)
                .then(|| Row::message(0, source, row.severity, row.message.clone()))
        }));
        rows.extend(
            events
                .rows
                .values()
                .filter(|row| matches(row.1, row.2))
                .cloned(),
        );
        rows.sort_by_key(|row| row.0);
        let same_filter = self.key.is_some_and(|(_, _, old_source, old_level)| {
            old_source == source && old_level == severity
        });
        if !same_filter {
            self.list = Default::default();
        } else if !rows.starts_with(&self.rows) {
            if !self.rows.is_empty() && self.offset > 0.0 && rows.ends_with(&self.rows) {
                self.list
                    .items_inserted_at_start(rows.len() - self.rows.len());
            } else {
                self.list.reset();
            }
        }
        self.key = Some(key);
        self.local = local;
        self.rows = rows;
    }

    pub fn export_rows(&self) -> Vec<Row> {
        self.rows.clone()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, source_name: impl Fn(LogSource) -> String) {
        let (_, _, source, severity) = self.key.expect("update log rows before rendering");
        self.list.hide_on_resize(None);
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("component-log", source, severity))
            .auto_shrink([false, false])
            .animated(false)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.rows.is_empty() {
                    ui.colored_label(
                        crate::app::MUTED,
                        crate::tr!("Keine Logeinträge für diese Auswahl."),
                    );
                    return;
                }
                self.list
                    .ui_custom_layout(ui, self.rows.len(), |ui, index| {
                        let row = &self.rows[index];
                        let line = row.line(&source_name);
                        let color = match row.2 {
                            Severity::Error => crate::app::RED,
                            Severity::Warn => crate::app::AMBER,
                            Severity::Debug => crate::app::MUTED,
                            Severity::Info => ui.visuals().text_color(),
                        };
                        ui.add(
                            egui::Label::new(egui::RichText::new(line).color(color))
                                .wrap()
                                .selectable(true),
                        );
                        1
                    });
            });
        self.offset = scroll.state.offset.y;
    }
}

#[cfg(test)]
#[path = "../tests/unit/log_view/tests.rs"]
mod tests;
