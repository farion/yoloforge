//! Bounded, masked current-process diagnostics, shared by server and Runner.
use std::{collections::VecDeque, sync::{Mutex, OnceLock}, time::{SystemTime, UNIX_EPOCH}};
use factory_core::RequestId;
use crate::runner_diagnostics::{self as wire, Line, Page, Query};

struct Log {
    boot: RequestId,
    next: u64,
    bytes: usize,
    lines: VecDeque<(u64, Line)>,
}
impl Default for Log {
    fn default() -> Self { Self { boot: RequestId::new(), next: 0, bytes: 0, lines: VecDeque::new() } }
}
static LOG: OnceLock<Mutex<Log>> = OnceLock::new();

pub fn record(text: String) {
    let at_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    LOG.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).record(at_ms, text);
}

pub fn page(query: &Query) -> Page {
    LOG.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).page(query)
}

impl Log {
    fn record(&mut self, at_ms: u64, text: String) {
        let text = wire::redact(&text);
        // Store complete messages only; do not expose fragments of PEMs or credentials.
        let text = if text.len() > 4096 { "[diagnostic exceeds 4096 bytes]".into() } else { text };
        for text in text.lines() {
            let seq = self.next;
            self.next += 1;
            self.bytes += text.len();
            self.lines.push_back((seq, Line { at_ms, text: text.into() }));
        }
        while self.bytes > 1024 * 1024 || self.lines.len() > 10000 {
            if let Some((_, line)) = self.lines.pop_front() { self.bytes -= line.text.len(); }
        }
    }

    fn page(&self, query: &Query) -> Page {
        if !query.valid() { return Page::error("invalid_query"); }
        let count = query.lines.unwrap_or(100);
        let start = if let Some(cursor) = &query.cursor {
            let Some((boot, seq)) = cursor.split_once(':') else { return Page::error("invalid_cursor"); };
            if boot != self.boot.to_string() { return Page::error("process_restarted"); }
            let Ok(seq) = seq.parse::<u64>() else { return Page::error("invalid_cursor"); };
            if seq > self.next { return Page::error("invalid_cursor"); }
            if self.lines.front().is_some_and(|(first, _)| seq < *first) { return Page::error("cursor_expired"); }
            seq
        } else {
            let matching: Vec<_> = self.lines.iter().filter(|(_, l)| in_range(l, query)).collect();
            matching.get(matching.len().saturating_sub(count)).map_or(self.next, |(seq, _)| *seq)
        };
        let mut lines = vec![];
        let mut next = start;
        let mut has_more = false;
        for (seq, line) in self.lines.iter().filter(|(seq, _)| *seq >= start) {
            if !in_range(line, query) { next = seq + 1; continue; }
            lines.push(line.clone());
            let candidate = Page::Ok { lines: lines.clone(), next_cursor: format!("{}:{}", self.boot, seq + 1), has_more: false };
            if lines.len() > count || !candidate.bounded() {
                lines.pop(); has_more = true; break;
            }
            next = seq + 1;
        }
        Page::Ok { lines, next_cursor: format!("{}:{next}", self.boot), has_more }
    }
}
fn in_range(line: &Line, query: &Query) -> bool {
    query.since_ms.is_none_or(|n| line.at_ms >= n) && query.until_ms.is_none_or(|n| line.at_ms <= n)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_masks_entire_messages_and_bounds_retention() {
        let mut log = Log::default();
        log.record(1, "safe prefix\nAuthorization: Bearer abc\nsafe suffix".into());
        assert_eq!(log.lines.len(), 1);
        assert!(log.lines[0].1.text.starts_with("[REDACTED"));
        assert!(!log.lines[0].1.text.contains("abc"));
        log.record(2, "short\ncause: connection refused".into());
        assert_eq!(log.lines.len(), 3);
        assert_eq!(log.lines[2].1.at_ms, 2);
        log.record(3, "!".repeat(4097));
        assert_eq!(log.lines[3].1.text, "[diagnostic exceeds 4096 bytes]");
        for _ in 0..11000 { log.record(4, "operational error".into()); }
        assert_eq!(log.lines.len(), 10000);
        assert!(log.bytes <= 1024 * 1024);
        for _ in 0..1000 { log.record(5, "!".repeat(4096)); }
        assert!(log.bytes <= 1024 * 1024);
        assert!(log.lines.len() < 1000);
        let Page::Error { code } = log.page(&Query {
            cursor: Some(format!("{}:0", log.boot)), ..Query::default()
        }) else { panic!() };
        assert_eq!(code, "cursor_expired");
    }

    #[test]
    fn pages_are_bounded_and_continue_without_duplicates() {
        let mut log = Log::default();
        for seq in 0..10 { log.lines.push_back((seq, Line { at_ms: seq, text: format!("line {seq}") })); }
        log.next = 10;
        let Page::Ok { lines, next_cursor, .. } = log.page(&Query { lines: Some(2), ..Query::default() }) else { panic!() };
        assert_eq!(lines[0].text, "line 8");
        let Page::Ok { lines, .. } = log.page(&Query { cursor: Some(next_cursor), ..Query::default() }) else { panic!() };
        assert!(lines.is_empty());
        let page = log.page(&Query { since_ms: Some(2), until_ms: Some(4), ..Query::default() });
        assert!(page.bounded());
        let Page::Ok { lines, .. } = page else { panic!() };
        assert_eq!(lines.len(), 3);
        assert!(matches!(log.page(&Query { cursor: Some("bad".into()), ..Query::default() }), Page::Error { .. }));
    }

    #[test]
    fn byte_budget_restart_expiry_and_incremental_reads() {
        let mut log = Log::default();
        for seq in 10..110 { log.lines.push_back((seq, Line { at_ms: seq, text: "\u{0}".repeat(4096) })); }
        log.next = 110;
        let query = Query { cursor: Some(format!("{}:10", log.boot)), lines: Some(100), ..Query::default() };
        let first = log.page(&query);
        assert!(first.bounded());
        let Page::Ok { lines, next_cursor, has_more } = first else { panic!() };
        assert!(has_more);
        assert_eq!(lines.len(), 1);
        let Page::Ok { lines, .. } = log.page(&Query { cursor: Some(next_cursor), ..Query::default() }) else { panic!() };
        assert_eq!(lines[0].at_ms, 11);
        for (cursor, expected) in [(format!("{}:0", log.boot), "cursor_expired"),
            (format!("{}:111", log.boot), "invalid_cursor"),
            (format!("{}:10", RequestId::new()), "process_restarted")] {
            let Page::Error { code } = log.page(&Query { cursor: Some(cursor), ..Query::default() }) else { panic!() };
            assert_eq!(code, expected);
        }
    }
}
