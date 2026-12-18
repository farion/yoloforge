//! Current-process diagnostics. Captured independently of the GUI's output file.
use std::{collections::VecDeque, sync::{Mutex, OnceLock}, time::{Duration, SystemTime, UNIX_EPOCH}};
use factory_core::{RegistrationId, RequestId, RunnerId};
use factory_protocol::{client::FactoryClient, runner_diagnostics::{self as wire, Line, Page, Query}};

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

pub(crate) fn record(text: String) {
    let at_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let text = wire::redact(&text);
    let mut log = LOG.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    // Store complete messages only; do not expose fragments of PEMs or credentials.
    let text = if text.len() > 4096 { "[diagnostic exceeds 4096 bytes]".into() } else { text };
    for text in text.lines() {
        let seq = log.next;
        log.next += 1;
        log.bytes += text.len();
        log.lines.push_back((seq, Line { at_ms, text: text.into() }));
    }
    while log.bytes > 1024 * 1024 || log.lines.len() > 10000 {
        if let Some((_, line)) = log.lines.pop_front() { log.bytes -= line.text.len(); }
    }
}

impl Log {
    fn page(&self, query: &Query) -> Page {
        if !query.valid() { return Page::error("invalid_query"); }
        let count = query.lines.unwrap_or(100);
        let start = if let Some(cursor) = &query.cursor {
            let Some((boot, seq)) = cursor.split_once(':') else { return Page::error("invalid_cursor"); };
            if boot != self.boot.to_string() { return Page::error("runner_restarted"); }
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

pub(crate) async fn listen(client: FactoryClient, runner: RunnerId, registration: RegistrationId) {
    loop {
        match client.poll_runner_diagnostics(runner, registration).await {
            Ok(Some(job)) => {
                let page = LOG.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).page(&job.query);
                let _ = client.report_runner_diagnostics(runner, registration, job.id, &page).await;
            }
            Ok(None) => {}
            Err(error) if super::heartbeat::registration_lost(&error) => return,
            Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            (format!("{}:10", RequestId::new()), "runner_restarted")] {
            let Page::Error { code } = log.page(&Query { cursor: Some(cursor), ..Query::default() }) else { panic!() };
            assert_eq!(code, expected);
        }
    }
}
