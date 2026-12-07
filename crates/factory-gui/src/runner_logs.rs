//! Read local process output independently of Factory connectivity and readiness.
use crate::diagnostics::Severity;
use factory_core::RunnerId;
use std::{collections::BTreeMap, fs, io::{Read, Seek, SeekFrom}, path::PathBuf,
    sync::mpsc, time::{Duration, Instant}};

#[derive(Clone)]
pub(crate) struct Row {
    pub runner: RunnerId,
    pub severity: Severity,
    pub message: String,
}

#[derive(Default)]
struct FileLog {
    offset: u64,
    bytes: Vec<u8>,
    modified: Option<std::time::SystemTime>,
    error: Option<String>,
}

impl FileLog {
    fn refresh(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        let mut file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let metadata = file.metadata()?;
        let modified = metadata.modified().ok();
        if metadata.len() < self.offset || (metadata.len() == self.offset && modified != self.modified) {
            self.offset = 0;
            self.bytes.clear();
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut appended = vec![];
        file.read_to_end(&mut appended)?;
        self.offset += appended.len() as u64;
        self.bytes.extend_from_slice(&appended);
        self.modified = modified;
        Ok(())
    }
}

#[derive(Default)]
struct Reader {
    files: BTreeMap<(RunnerId, PathBuf), FileLog>,
}

impl Reader {
    fn refresh(&mut self, sources: Vec<(RunnerId, PathBuf)>) -> Vec<Row> {
        self.files.retain(|source, _| sources.contains(source));
        let mut rows = vec![];
        for (runner, path) in sources {
            let log = self.files.entry((runner, path.clone())).or_default();
            log.error = log.refresh(&path).err().map(|error| format!("{}: {error}", path.display()));
            rows.extend(parse(runner, &String::from_utf8_lossy(&log.bytes)));
            if let Some(error) = &log.error {
                rows.push(Row { runner, severity: Severity::Error, message: error.clone() });
            }
        }
        // Native output has no timestamps. Preserve its order, newest first,
        // rather than assigning old crashes the time the log view was opened.
        rows.reverse();
        rows
    }
}

fn parse(runner: RunnerId, text: &str) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    for line in text.lines() {
        let continuation = line.is_empty() || line.starts_with(char::is_whitespace)
            || line == "Caused by:";
        if continuation {
            if let Some(row) = rows.last_mut() {
                row.message.push('\n');
                row.message.push_str(line);
                continue;
            }
        }
        // Only recognize native diagnostic prefixes, never arbitrary words
        // inside a project name, command output or user-provided text.
        let severity = if line.starts_with("Error:") || line.starts_with("thread '")
            || line.starts_with("fatal runtime error:") || line.starts_with("[ERROR]") {
            Severity::Error
        } else if line.starts_with("[WARN]") || line.starts_with("Warning:") {
            Severity::Warn
        } else if line.starts_with("[DEBUG]") || line.starts_with("[TRACE]") {
            Severity::Debug
        } else { Severity::Info };
        rows.push(Row { runner, severity, message: line.into() });
    }
    rows
}

#[derive(Default)]
pub(crate) struct Monitor {
    pub rows: Vec<Row>,
    server: String,
    reader: Reader,
    pending: Option<mpsc::Receiver<(Reader, Vec<Row>)>>,
    next_poll: Option<Instant>,
}

impl Monitor {
    pub fn poll(&mut self, server: &str, runners: &[crate::local_runners::LocalRunner], ctx: &egui::Context) {
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok((reader, rows)) => {
                    self.reader = reader;
                    self.rows = rows;
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => {},
            }
        }
        if self.server != server {
            self.rows.clear();
            if self.pending.is_some() {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            self.server = server.into();
            self.reader = Reader::default();
            self.next_poll = None;
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        if self.pending.is_some() || self.next_poll.is_some_and(|at| Instant::now() < at) { return; }
        let sources = runners.iter().filter(|runner| runner.server == server)
            .filter_map(|runner| runner.root().ok().map(|root| (runner.id, root.join("factory-runner.log"))))
            .collect();
        let mut reader = std::mem::take(&mut self.reader);
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let rows = reader.refresh(sources);
            let _ = sender.send((reader, rows));
            ctx.request_repaint();
        });
        self.pending = Some(receiver);
        self.next_poll = Some(Instant::now() + Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn process_logs_keep_crashes_causes_and_separate_runner_identities() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("factory-runner.log");
        fs::write(&path, "Runner connected\nthread 'main' (26616) has overflowed its stack\nError: Port belegt\n\nCaused by:\n    os error 10048\n").unwrap();
        let runner = RunnerId::new();
        let other = RunnerId::new();
        let other_path = dir.path().join("other.log");
        fs::write(&other_path, "Other runner connected\n").unwrap();
        let sources = vec![(runner, path.clone()), (other, other_path)];
        let mut reader = Reader::default();
        let rows = reader.refresh(sources.clone());
        assert_eq!(rows.iter().filter(|row| row.runner == runner).count(), 3);
        assert!(rows.iter().any(|row| row.runner == other && row.message == "Other runner connected"));
        assert!(rows.iter().any(|row| row.severity == Severity::Error && row.message.contains("overflowed its stack")));
        assert!(rows.iter().any(|row| row.severity == Severity::Error && row.message.contains("Caused by:\n    os error 10048")));
        assert_eq!(reader.refresh(sources.clone()).len(), rows.len(), "Polling must not duplicate output");
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "Runner reconnected").unwrap();
        assert_eq!(reader.refresh(sources.clone()).iter().filter(|row| row.runner == runner).count(), 4);
        fs::write(&path, "New boot\n").unwrap();
        let rows = reader.refresh(sources);
        assert_eq!(rows.iter().filter(|row| row.runner == runner).count(), 1);
        assert!(rows.iter().any(|row| row.message == "New boot"));
    }

    #[test]
    fn offline_runner_process_logs_are_selectable_in_the_component_dropdown() {
        use crate::views::LogSource;
        let mut app = crate::tests::fixture();
        app.set_page(crate::model::Page::Diagnostics);
        app.online = false;
        app.snapshot = None;
        app.events.clear();
        let first = RunnerId::new();
        let second = RunnerId::new();
        app.local_runners = vec![crate::local_runners::fixture(first, &app.server),
            crate::local_runners::fixture(second, &app.server)];
        app.local_runners[0].name = "Offline Builder A".into();
        app.local_runners[1].name = "Offline Builder B".into();
        app.runner_process_logs = Monitor {
            server: app.server.clone(), next_poll: Some(Instant::now() + Duration::from_secs(3600)),
            rows: vec![
                Row { runner: first, severity: Severity::Error, message: "Error: Port belegt\nCaused by:\n    os error 10048".into() },
                Row { runner: second, severity: Severity::Error, message: "thread 'main' has overflowed its stack".into() },
            ], ..Default::default()
        };
        app.log_severity = Severity::Error;
        let ctx = app.backend.context().clone();
        let draw = |app: &mut crate::app::App, events| {
            ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO,
                egui::vec2(1100.0, 800.0))), events, ..Default::default() }, |ctx| app.draw_shell(ctx))
        };
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let filter = ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-log-source-filter"))).unwrap();
        let _ = draw(&mut app, crate::tests::click_events(filter.center()));
        let menu = draw(&mut app, vec![]);
        let mut text = vec![];
        for shape in menu.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|line| line.contains("Offline Builder A")));
        assert!(text.iter().any(|line| line.contains("Offline Builder B")));
        let source = LogSource::Runner(first);
        let option = ctx.data(|data| data.get_temp::<egui::Rect>(
            egui::Id::new(("test-log-source-option", source)))).unwrap();
        let _ = draw(&mut app, crate::tests::click_events(option.center()));
        assert_eq!(app.log_source, Some(source));
        let frame = draw(&mut app, vec![]);
        text.clear();
        for shape in frame.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|line| line.contains("os error 10048") && line.contains("[ERROR]")));
        assert!(!text.iter().any(|line| line.contains("overflowed its stack")));
    }
}
