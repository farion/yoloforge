//! Bounded, masked current-process diagnostics, shared by server and Runner.
use crate::runner_diagnostics::{self as wire, Line, Page, Query};
use factory_core::RequestId;
use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

struct Log {
    boot: RequestId,
    next: u64,
    bytes: usize,
    lines: VecDeque<(u64, Line)>,
}
impl Default for Log {
    fn default() -> Self {
        Self {
            boot: RequestId::new(),
            next: 0,
            bytes: 0,
            lines: VecDeque::new(),
        }
    }
}
static LOG: OnceLock<Mutex<Log>> = OnceLock::new();

pub fn record(text: String) {
    let at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    LOG.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .record(at_ms, text);
}

pub fn page(query: &Query) -> Page {
    LOG.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .page(query)
}

impl Log {
    fn record(&mut self, at_ms: u64, text: String) {
        let text = wire::redact(&text);
        // Store complete messages only; do not expose fragments of PEMs or credentials.
        let text = if text.len() > 4096 {
            "[diagnostic exceeds 4096 bytes]".into()
        } else {
            text
        };
        for text in text.lines() {
            let seq = self.next;
            self.next += 1;
            self.bytes += text.len();
            self.lines.push_back((
                seq,
                Line {
                    at_ms,
                    text: text.into(),
                },
            ));
        }
        while self.bytes > 1024 * 1024 || self.lines.len() > 10000 {
            if let Some((_, line)) = self.lines.pop_front() {
                self.bytes -= line.text.len();
            }
        }
    }

    fn page(&self, query: &Query) -> Page {
        if !query.valid() {
            return Page::error("invalid_query");
        }
        let count = query.lines.unwrap_or(100);
        let start = if let Some(cursor) = &query.cursor {
            let Some((boot, seq)) = cursor.split_once(':') else {
                return Page::error("invalid_cursor");
            };
            if boot != self.boot.to_string() {
                return Page::error("process_restarted");
            }
            let Ok(seq) = seq.parse::<u64>() else {
                return Page::error("invalid_cursor");
            };
            if seq > self.next {
                return Page::error("invalid_cursor");
            }
            if self.lines.front().is_some_and(|(first, _)| seq < *first) {
                return Page::error("cursor_expired");
            }
            seq
        } else {
            let matching: Vec<_> = self
                .lines
                .iter()
                .filter(|(_, l)| in_range(l, query))
                .collect();
            matching
                .get(matching.len().saturating_sub(count))
                .map_or(self.next, |(seq, _)| *seq)
        };
        let mut lines = vec![];
        let mut next = start;
        let mut has_more = false;
        for (seq, line) in self.lines.iter().filter(|(seq, _)| *seq >= start) {
            if !in_range(line, query) {
                next = seq + 1;
                continue;
            }
            lines.push(line.clone());
            let candidate = Page::Ok {
                lines: lines.clone(),
                next_cursor: format!("{}:{}", self.boot, seq + 1),
                has_more: false,
            };
            if lines.len() > count || !candidate.bounded() {
                lines.pop();
                has_more = true;
                break;
            }
            next = seq + 1;
        }
        Page::Ok {
            lines,
            next_cursor: format!("{}:{next}", self.boot),
            has_more,
        }
    }
}
fn in_range(line: &Line, query: &Query) -> bool {
    query.since_ms.is_none_or(|n| line.at_ms >= n) && query.until_ms.is_none_or(|n| line.at_ms <= n)
}

#[cfg(test)]
#[path = "../tests/unit/process_logs/tests.rs"]
mod tests;
