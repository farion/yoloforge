//! Read local process output independently of Factory connectivity and readiness.
use crate::diagnostics::Severity;
use factory_core::RunnerId;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub(crate) struct Row {
    pub runner: RunnerId,
    pub severity: Severity,
    pub message: Arc<String>,
}

#[derive(Default)]
struct FileLog {
    start: u64,
    offset: u64,
    partial: Vec<u8>,
    rows: Vec<Row>,
    modified: Option<std::time::SystemTime>,
    error: Option<String>,
}

impl FileLog {
    fn refresh(
        &mut self,
        runner: RunnerId,
        path: &std::path::Path,
        older: bool,
    ) -> std::io::Result<bool> {
        let mut file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let changed = self.offset != 0;
                *self = Self::default();
                return Ok(changed);
            }
            Err(error) => return Err(error),
        };
        let metadata = file.metadata()?;
        let modified = metadata.modified().ok();
        let unchanged = metadata.len() == self.offset && modified == self.modified;
        if unchanged && (!older || self.start == 0) {
            return Ok(false);
        }
        let reset = !unchanged
            && (metadata.len() <= self.offset
                || metadata.len().saturating_sub(self.offset) > 64 * 1024);
        let start = if reset || self.offset == 0 {
            page_start(&mut file, metadata.len())?
        } else {
            self.offset
        };
        let previous = if older && !reset && self.start > 0 {
            let first = page_start(&mut file, self.start)?;
            file.seek(SeekFrom::Start(first))?;
            let mut bytes = vec![0; (self.start - first) as usize];
            file.read_exact(&mut bytes)?;
            Some((first, bytes))
        } else {
            None
        };
        file.seek(SeekFrom::Start(start))?;
        let mut appended = vec![0; (metadata.len() - start) as usize];
        file.read_exact(&mut appended)?;
        if reset || self.offset == 0 {
            self.rows.clear();
            self.partial.clear();
            self.start = start;
        }
        if let Some((first, bytes)) = previous {
            let mut rows = vec![];
            for line in String::from_utf8_lossy(&bytes).lines() {
                push_line(&mut rows, runner, line);
            }
            rows.append(&mut self.rows);
            self.rows = rows;
            self.start = first;
        }
        self.offset = start + appended.len() as u64;
        self.partial.extend_from_slice(&appended);
        if let Some(end) = self.partial.iter().rposition(|b| *b == b'\n') {
            for line in String::from_utf8_lossy(&self.partial[..=end]).lines() {
                push_line(&mut self.rows, runner, line);
            }
            self.partial.drain(..=end);
        }
        self.modified = modified;
        Ok(true)
    }
}

// Seek from the end of the requested page. Only split at a message boundary:
// even a stack trace spanning multiple blocks belongs to its original error.
fn page_start(file: &mut fs::File, end: u64) -> std::io::Result<u64> {
    let mut block = [0; 32 * 1024];
    let mut cursor = end;
    let mut next = Vec::new();
    let mut count = 0;
    while cursor > 0 {
        let start = cursor.saturating_sub(block.len() as u64);
        file.seek(SeekFrom::Start(start))?;
        let bytes = &mut block[..(cursor - start) as usize];
        file.read_exact(bytes)?;
        for (index, &byte) in bytes.iter().enumerate().rev() {
            if byte == b'\n' {
                next.reverse();
                let line = String::from_utf8_lossy(&next);
                if !continuation(line.trim_end_matches('\r')) {
                    count += 1;
                    if count >= 128 || cursor != end {
                        return Ok(start + index as u64 + 1);
                    }
                }
                next.clear();
            } else {
                next.push(byte);
            }
        }
        cursor = start;
    }
    Ok(0)
}

#[derive(Default)]
struct Reader {
    files: BTreeMap<(RunnerId, PathBuf), FileLog>,
    older: Vec<RunnerId>,
}

impl Reader {
    fn refresh(&mut self, sources: Vec<(RunnerId, PathBuf)>) -> Option<Vec<Row>> {
        let older = std::mem::take(&mut self.older);
        let before = self.files.len();
        self.files.retain(|source, _| sources.contains(source));
        let mut changed = self.files.len() != before;
        for (runner, path) in &sources {
            let log = self.files.entry((*runner, path.clone())).or_default();
            let old_error = log.error.take();
            match log.refresh(*runner, path, older.contains(runner)) {
                Ok(updated) => changed |= updated,
                Err(error) => log.error = Some(format!("{}: {error}", path.display())),
            }
            changed |= old_error != log.error;
        }
        if !changed {
            return None;
        }
        let mut rows = vec![];
        for (runner, path) in sources {
            let log = &self.files[&(runner, path)];
            // A partial line can continue the last entry in this file, never
            // the last entry in a different Runner's file.
            let start = rows.len();
            rows.extend(log.rows.iter().cloned());
            if !log.partial.is_empty() {
                let mut tail: Vec<_> = (rows.len() > start)
                    .then(|| rows.pop().unwrap())
                    .into_iter()
                    .collect();
                push_line(&mut tail, runner, &String::from_utf8_lossy(&log.partial));
                rows.extend(tail);
            }
            if let Some(error) = &log.error {
                rows.push(Row {
                    runner,
                    severity: Severity::Error,
                    message: error.clone().into(),
                });
            }
        }
        // Native output has no timestamps. Preserve its order, newest first,
        // rather than assigning old crashes the time the log view was opened.
        rows.reverse();
        Some(rows)
    }
}

fn continuation(line: &str) -> bool {
    line.is_empty() || line.starts_with(char::is_whitespace) || line == "Caused by:"
}

fn push_line(rows: &mut Vec<Row>, runner: RunnerId, line: &str) {
    if continuation(line) {
        if let Some(row) = rows.last_mut() {
            let message = Arc::make_mut(&mut row.message);
            message.push('\n');
            message.push_str(line);
            return;
        }
    }
    // Only recognize native diagnostic prefixes, never arbitrary words
    // inside a project name, command output or user-provided text.
    let severity = if line.starts_with("Error:")
        || line.starts_with("thread '")
        || line.starts_with("fatal runtime error:")
        || line.starts_with("[ERROR]")
    {
        Severity::Error
    } else if line.starts_with("[WARN]") || line.starts_with("Warning:") {
        Severity::Warn
    } else if line.starts_with("[DEBUG]") || line.starts_with("[TRACE]") {
        Severity::Debug
    } else {
        Severity::Info
    };
    rows.push(Row {
        runner,
        severity,
        message: line.to_owned().into(),
    });
}

#[derive(Default)]
pub(crate) struct Monitor {
    pub rows: Vec<Row>,
    pub revision: u64,
    server: String,
    reader: Reader,
    pending: Option<mpsc::Receiver<(Reader, Option<Vec<Row>>)>>,
    next_poll: Option<Instant>,
    more: Vec<RunnerId>,
    requested: Vec<RunnerId>,
}

impl Monitor {
    pub fn has_older(&self, source: Option<crate::views::LogSource>) -> bool {
        self.more
            .iter()
            .any(|&id| source.is_none_or(|s| s == crate::views::LogSource::Runner(id)))
    }

    pub fn load_older(&mut self, source: Option<crate::views::LogSource>) {
        self.requested = self
            .more
            .iter()
            .copied()
            .filter(|&id| source.is_none_or(|s| s == crate::views::LogSource::Runner(id)))
            .collect();
        self.next_poll = None;
    }

    pub fn poll(
        &mut self,
        server: &str,
        runners: &[crate::local_runners::LocalRunner],
        ctx: &egui::Context,
    ) {
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok((reader, rows)) => {
                    self.more = reader
                        .files
                        .iter()
                        .filter_map(|(&(id, _), log)| (log.start > 0).then_some(id))
                        .collect();
                    self.reader = reader;
                    if let Some(rows) = rows {
                        self.rows = rows;
                        self.revision += 1;
                    }
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.server != server {
            self.more.clear();
            self.requested.clear();
            if !self.rows.is_empty() {
                self.rows.clear();
                self.revision += 1;
            }
            if self.pending.is_some() {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            self.server = server.into();
            self.reader = Reader::default();
            self.next_poll = None;
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        if self.pending.is_some() || self.next_poll.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let runners: Vec<_> = runners
            .iter()
            .filter(|runner| runner.server == server)
            .cloned()
            .collect();
        let mut reader = std::mem::take(&mut self.reader);
        reader.older = std::mem::take(&mut self.requested);
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let sources = runners
                .iter()
                .filter_map(|runner| {
                    runner
                        .root()
                        .ok()
                        .map(|root| (runner.id, root.join("factory-runner.log")))
                })
                .collect();
            let rows = reader.refresh(sources);
            let changed = rows.is_some();
            let _ = sender.send((reader, rows));
            if changed {
                ctx.request_repaint();
            }
        });
        self.pending = Some(receiver);
        self.next_poll = Some(Instant::now() + Duration::from_secs(1));
    }
}

#[cfg(test)]
#[path = "../tests/unit/runner_logs/tests.rs"]
mod tests;
