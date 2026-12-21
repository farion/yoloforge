use std::{collections::{BTreeMap, BTreeSet}, sync::Arc};

use crate::{diagnostics::Severity, model::timestamp, views::{log_event_message, log_event_source, LogSource}};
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
        let time = if *time == 0 { "—".into() } else { timestamp(*time) };
        let prefix = format!("{time}  [{}]  [{}]  ", severity.label(), source_name(*source));
        if message.contains('\n') {
            format!("{prefix}{}", message.replace('\n', &format!("\n{prefix}")))
        } else { format!("{prefix}{message}") }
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

pub(crate) fn export_text(rows: &[Row], anonymized: bool, source_name: impl Fn(LogSource) -> String) -> String {
    let mut text = String::new();
    for row in rows {
        let line = if anonymized { row.anonymous_line() } else { row.line(&source_name) };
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
            if let LogSource::Runner(id) = source { self.runners.insert(id); }
            slot.insert(Row(event.created_unix_ms, source, crate::diagnostics::event_severity(&event),
                log_event_message(&event).into(), anonymous_event(&event)));
            self.revision += 1;
        }
    }
}

#[cfg(test)]
impl FromIterator<FactoryEvent> for Events {
    fn from_iter<T: IntoIterator<Item = FactoryEvent>>(events: T) -> Self {
        let mut result = Self::default();
        for event in events { result.push(event); }
        result
    }
}

#[derive(Default)]
pub(crate) struct View {
    key: Option<(u64, u64, Option<LogSource>, Severity)>,
    local: Vec<Row>,
    rows: Vec<Row>,
    list: egui_virtual_list::VirtualList,
    offset: f32,
}

impl View {
    pub fn update(&mut self, events: &Events, process_revision: u64, process: &[crate::runner_logs::Row],
        local: Vec<Row>, source: Option<LogSource>, severity: Severity) {
        let key = (events.revision, process_revision, source, severity);
        if self.key == Some(key) && self.local == local { return; }
        let matches = |s, level| source.is_none_or(|selected| selected == s) && severity.includes(level);
        let mut rows: Vec<_> = local.iter().filter(|row| matches(row.1, row.2)).cloned().collect();
        rows.extend(process.iter().rev().filter_map(|row| {
            let source = LogSource::Runner(row.runner);
            matches(source, row.severity).then(|| Row::message(0, source, row.severity, row.message.clone()))
        }));
        rows.extend(events.rows.values().filter(|row| matches(row.1, row.2)).cloned());
        rows.sort_by_key(|row| row.0);
        let same_filter = self.key.is_some_and(|(_, _, old_source, old_level)|
            old_source == source && old_level == severity);
        if !same_filter {
            self.list = Default::default();
        } else if !rows.starts_with(&self.rows) {
            if !self.rows.is_empty() && self.offset > 0.0 && rows.ends_with(&self.rows) {
                self.list.items_inserted_at_start(rows.len() - self.rows.len());
            } else {
                self.list.reset();
            }
        }
        self.key = Some(key);
        self.local = local;
        self.rows = rows;
    }

    pub fn export_rows(&self) -> Vec<Row> { self.rows.clone() }

    pub fn show(&mut self, ui: &mut egui::Ui, source_name: impl Fn(LogSource) -> String) {
        let (_, _, source, severity) = self.key.expect("update log rows before rendering");
        self.list.hide_on_resize(None);
        let scroll = egui::ScrollArea::vertical().id_salt(("component-log", source, severity))
            .auto_shrink([false, false]).animated(false).stick_to_bottom(true).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.rows.is_empty() {
                    ui.colored_label(crate::app::MUTED, crate::tr!("Keine Logeinträge für diese Auswahl."));
                    return;
                }
                self.list.ui_custom_layout(ui, self.rows.len(), |ui, index| {
                    let row = &self.rows[index];
                    let line = row.line(&source_name);
                    let color = match row.2 {
                        Severity::Error => crate::app::RED, Severity::Warn => crate::app::AMBER,
                        Severity::Debug => crate::app::MUTED, Severity::Info => ui.visuals().text_color(),
                    };
                    ui.add(egui::Label::new(egui::RichText::new(line).color(color)).wrap().selectable(true));
                    1
                });
            });
        self.offset = scroll.state.offset.y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn event(sequence: u64) -> FactoryEvent {
        FactoryEvent { sequence, kind: "command.created".into(), aggregate_id: format!("fixture-{sequence}"),
            created_unix_ms: sequence, payload: serde_json::json!({}) }
    }

    #[test]
    fn exports_loaded_selection_without_leaking_untrusted_fields_in_anonymous_mode() {
        let runner = RunnerId::new();
        let secret = "Projekt Ähre · 198.51.100.4 · 2001:db8::4 · a@example.test · /home/Ada · token=private";
        let mut command = event(2);
        command.kind = "command.updated".into();
        command.aggregate_id = secret.into();
        command.payload = serde_json::json!({"state":"failed", "runner_id":runner, "kind":secret,
            "agent_progress":{"phase":secret}});
        let mut unknown = event(1);
        unknown.kind = format!("command.updated.{secret}");
        let events: Events = [unknown, command].into_iter().collect();
        let mut view = View::default();
        let local = vec![Row::message(3, LogSource::Gui, Severity::Warn, format!("first line\n{secret}").into())];
        view.update(&events, 0, &[], local.clone(), None, Severity::Debug);
        let rows = view.export_rows();
        assert_eq!(export_text(&rows, true, |_| panic!("must not resolve names")),
            "[INFO]  [Factory]  factory.event\n[ERROR]  [Runner]  command.failed\n[WARN]  [GUI]  log.message\n");
        let raw = export_text(&rows, false, |_| "Ada's Runner".into());
        assert!(raw.contains(&format!("first line\n{}  [WARN]  [Ada's Runner]  {secret}", timestamp(3))));
        assert!(raw.contains(&format!("command.updated · failed · {secret}")));

        view.update(&events, 0, &[], local, Some(LogSource::Runner(runner)), Severity::Error);
        assert_eq!(export_text(&view.export_rows(), true, |_| unreachable!()), "[ERROR]  [Runner]  command.failed\n");
        assert_eq!(rows.len(), 3); // Later filter changes don't affect an export in progress.
    }

    #[test]
    fn large_log_only_lays_out_rows_near_the_viewport_and_keeps_older_pages() {
        let mut events: Events = (101..=10_100).map(event).collect();
        let mut view = View::default();
        view.update(&events, 0, &[], vec![], None, Severity::Debug);
        let first = Arc::as_ptr(&view.rows[0].3);
        let mut duplicate = event(10_100);
        duplicate.aggregate_id = "duplicate".into();
        events.push(duplicate);
        let storage = view.rows.as_ptr();
        view.update(&events, 0, &[], vec![], None, Severity::Debug);
        assert_eq!(storage, view.rows.as_ptr(), "unchanged history should keep the existing projection");

        let ctx = egui::Context::default();
        let time = Cell::new(0.0);
        let draw = |view: &mut View, events| {
            let laid_out = Cell::new(0);
            time.set(time.get() + 0.1);
            let frame = ctx.run(egui::RawInput { time: Some(time.get()), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO,
                egui::vec2(700.0, 360.0))), events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| view.show(ui, |_| {
                    laid_out.set(laid_out.get() + 1);
                    "Factory".into()
                }));
            });
            assert!((1..1050).contains(&laid_out.get()), "laid out {} rows", laid_out.get());
            frame
        };
        for _ in 0..16 { let _ = draw(&mut view, vec![]); }
        let frame = draw(&mut view, vec![]);
        let mut text = vec![];
        for shape in &frame.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|line| line.contains("fixture-10100")));
        let _ = draw(&mut view, vec![egui::Event::PointerMoved(egui::pos2(350.0, 180.0)),
            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point,
                 delta: egui::vec2(0.0, 180.0), modifiers: egui::Modifiers::NONE }]);
        for _ in 0..8 { let _ = draw(&mut view, vec![]); }
        assert!(view.offset > 0.0);

        for sequence in 1..=100 { events.push(event(sequence)); }
        view.update(&events, 0, &[], vec![], None, Severity::Debug);
        assert_eq!(view.rows.len(), 10_100);
        assert_eq!(Arc::as_ptr(&view.rows[100].3), first);
        assert!(view.rows.first().unwrap().3.ends_with("fixture-1"));
        let previous = view.offset;
        let _ = draw(&mut view, vec![]);
        assert!(view.offset >= previous, "appending older rows must not jump to the newest log");
    }

    #[test]
    fn follows_new_entries_only_at_the_bottom_and_starts_each_filter_at_the_end() {
        let mut events: Events = (1..=100).map(event).collect();
        let mut view = View::default();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut draw = |view: &mut View, events| {
            time += 0.1;
            ctx.run(egui::RawInput { time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(700.0, 360.0))),
                events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| view.show(ui, |_| "Factory".into()));
            })
        };
        let text = |frame: egui::FullOutput| {
            let mut text = vec![];
            for shape in &frame.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
            text
        };
        let settle = |view: &mut View, draw: &mut dyn FnMut(&mut View, Vec<egui::Event>) -> egui::FullOutput| {
            for _ in 0..8 { let _ = draw(view, vec![]); }
        };
        view.update(&events, 0, &[], vec![], None, Severity::Debug);
        assert!(view.rows.windows(2).all(|rows| rows[0].0 <= rows[1].0));
        settle(&mut view, &mut draw);
        assert!(view.offset > 0.0);
        assert!(text(draw(&mut view, vec![])).iter().any(|line| line.contains("fixture-100")));
        let previous = view.offset;
        events.push(event(101));
        view.update(&events, 0, &[], vec![], None, Severity::Debug);
        settle(&mut view, &mut draw);
        assert!(view.offset > previous, "new entries must move the bottom forward");
        assert!(text(draw(&mut view, vec![])).iter().any(|line| line.contains("fixture-101")));

        let _ = draw(&mut view, vec![egui::Event::PointerMoved(egui::pos2(350.0, 180.0)),
            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 180.0), modifiers: egui::Modifiers::NONE }]);
        settle(&mut view, &mut draw);
        let reading = view.offset;
        assert!(reading < previous, "scrolling up must leave the bottom");
        events.push(event(102));
        view.update(&events, 0, &[], vec![], None, Severity::Debug);
        settle(&mut view, &mut draw);
        assert!((view.offset - reading).abs() < 1.0, "new entries must not interrupt reading");

        let _ = draw(&mut view, vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -10_000.0), modifiers: egui::Modifiers::NONE }]);
        settle(&mut view, &mut draw);
        events.push(event(103));
        view.update(&events, 0, &[], vec![], None, Severity::Debug);
        settle(&mut view, &mut draw);
        assert!(text(draw(&mut view, vec![])).iter().any(|line| line.contains("fixture-103")),
            "returning to the bottom must resume following");

        view.update(&events, 0, &[], vec![], Some(LogSource::Factory), Severity::Info);
        settle(&mut view, &mut draw);
        assert!(text(draw(&mut view, vec![])).iter().any(|line| line.contains("fixture-103")));
    }

    #[test]
    fn untimestamped_process_entries_keep_their_original_chronological_order() {
        let runner = RunnerId::new();
        let process: Vec<_> = ["newest", "oldest"].map(|message| crate::runner_logs::Row {
            runner, severity: Severity::Info, message: Arc::new(message.into()),
        }).into();
        let mut view = View::default();
        view.update(&Events::default(), 1, &process, vec![], None, Severity::Debug);
        assert_eq!(view.rows.iter().map(|row| row.3.as_str()).collect::<Vec<_>>(), ["oldest", "newest"]);
    }
}
