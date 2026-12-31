//! A bounded window, not a growing history of rows or page cursors.
use factory_protocol::desktop_reads::{ViewQuery, ViewResponse};
use std::collections::{HashSet, VecDeque};

pub(crate) const MAX_PAGES: usize = 3;

#[derive(Clone)]
pub(crate) struct PageView {
    pub query: ViewQuery,
    pub keys: Vec<String>,
}

pub(crate) fn scope(mut query: ViewQuery) -> ViewQuery {
    query.before_key = None;
    query.before_id = None;
    query.before_sequence = None;
    query.reverse = false;
    query
}

#[derive(Default)]
pub(crate) struct Window {
    pages: VecDeque<(ViewQuery, ViewResponse)>,
}

impl Window {
    pub fn views(&self) -> Vec<PageView> {
        self.pages
            .iter()
            .enumerate()
            .map(|(index, (query, page))| {
                let mut query = query.clone();
                if index > 0 {
                    let previous = &self.pages[index - 1].1;
                    query = scope(query);
                    query.before_key = previous.next.as_ref().map(|c| c.sort_key);
                    query.before_id = previous.next.as_ref().map(|c| c.id.clone());
                    query.before_sequence = previous.next_sequence;
                }
                let keys = match query.view.as_str() {
                    "sessions" => page
                        .snapshot
                        .commands
                        .iter()
                        .map(|c| c.session_root().to_string())
                        .chain(page.snapshot.directs.iter().map(|d| d.id.to_string()))
                        .collect(),
                    _ => page.rows.iter().map(|r| r.id.to_string()).collect(),
                };
                PageView { query, keys }
            })
            .collect()
    }

    pub fn receive(&mut self, query: &ViewQuery, response: ViewResponse) -> ViewResponse {
        // The API returns the full Overview. Do not retain it in
        // the bounded, navigable list window.
        if query.view == "overview" {
            self.pages.clear();
            return response;
        }
        if self.pages.front().is_some_and(|(old, page)| {
            scope(old.clone()) != scope(query.clone())
                || page.snapshot.boot_id != response.snapshot.boot_id
        }) {
            self.pages.clear();
        }
        let mut merged = response.clone();
        let index = self
            .pages
            .iter()
            .position(|(old, _)| old == query)
            .or_else(|| self.views().iter().position(|page| page.query == *query));
        if let Some(index) = index {
            self.pages[index] = (query.clone(), response);
        } else if query.reverse {
            self.pages.push_front((query.clone(), response));
            if self.pages.len() > MAX_PAGES {
                self.pages.pop_back();
            }
        } else {
            self.pages.push_back((query.clone(), response));
            if self.pages.len() > MAX_PAGES {
                self.pages.pop_front();
            }
        }
        if let Some(end) = self
            .pages
            .iter()
            .position(|(_, page)| page.next.is_none() && page.next_sequence.is_none())
        {
            self.pages.truncate(end + 1);
        }
        // Freshly fetched values win over cached duplicates. Only metadata from
        // these three pages is retained; no hidden detail or unbounded bookmarks.
        merge_metadata(&mut merged, self.pages.iter().map(|(_, page)| page));
        merged
            .rows
            .sort_by_key(|row| std::cmp::Reverse((row.created_unix_ms, row.id)));
        merged
            .snapshot
            .commands
            .sort_by_key(|c| (c.created_unix_ms, c.id));
        if let Some((_, first)) = self.pages.front() {
            merged.previous = first.previous.clone();
        }
        if let Some((_, last)) = self.pages.back() {
            merged.next = last.next.clone();
            merged.next_sequence = last.next_sequence;
        }
        merged
    }
}

/// Keep the first occurrence of metadata shared by multiple responses.
pub(crate) fn merge_metadata<'a>(
    merged: &mut ViewResponse,
    pages: impl Iterator<Item = &'a ViewResponse> + Clone,
) {
    macro_rules! rows {
        ($target:expr, $source:expr, $key:ident) => {
            let mut seen: HashSet<_> = $target.iter().map(|row| row.$key).collect();
            for row in pages.clone().flat_map($source) {
                if seen.insert(row.$key) {
                    $target.push(row.clone());
                }
            }
        };
    }
    rows!(merged.rows, |page| &page.rows, id);
    let dst = &mut merged.snapshot;
    rows!(dst.commands, |page| &page.snapshot.commands, id);
    rows!(dst.streams, |page| &page.snapshot.streams, id);
    rows!(dst.questions, |page| &page.snapshot.questions, id);
    rows!(
        dst.intent_problems,
        |page| &page.snapshot.intent_problems,
        ticket_id
    );
    rows!(dst.directs, |page| &page.snapshot.directs, id);
    rows!(dst.controls, |page| &page.snapshot.controls, stream_id);
    rows!(
        dst.session_closures,
        |page| &page.snapshot.session_closures,
        root_command_id
    );
    rows!(
        dst.prompt_deliveries,
        |page| &page.snapshot.prompt_deliveries,
        prompt_request_id
    );
    rows!(
        dst.compactions,
        |page| &page.snapshot.compactions,
        command_id
    );
    rows!(
        dst.runtime_terminations,
        |page| &page.snapshot.runtime_terminations,
        command_id
    );
    let mut seen: HashSet<_> = dst.manual_sessions.iter().copied().collect();
    dst.manual_sessions.extend(
        pages
            .clone()
            .flat_map(|page| &page.snapshot.manual_sessions)
            .copied()
            .filter(|id| seen.insert(*id)),
    );
    macro_rules! map {
        ($target:expr, $source:expr) => {
            for (id, value) in $source {
                $target.entry(id.clone()).or_insert_with(|| value.clone());
            }
        };
    }
    for page in pages {
        let src = &page.snapshot;
        map!(
            dst.token_totals.by_execution,
            &src.token_totals.by_execution
        );
        map!(dst.token_totals.by_intent, &src.token_totals.by_intent);
        map!(dst.intent_line_counts, &src.intent_line_counts);
        map!(dst.token_totals.by_session, &src.token_totals.by_session);
        map!(dst.session_titles, &src.session_titles);
        map!(dst.session_models, &src.session_models);
        map!(dst.session_reasoning, &src.session_reasoning);
        map!(dst.runner_names, &src.runner_names);
        map!(dst.session_activity_unix_ms, &src.session_activity_unix_ms);
        map!(dst.command_failed_unix_ms, &src.command_failed_unix_ms);
        map!(dst.session_states, &src.session_states);
        map!(dst.intent_session_activity, &src.intent_session_activity);
        map!(dst.editable_tasks, &src.editable_tasks);
    }
}

#[cfg(test)]
#[path = "../tests/unit/scroll_window/tests.rs"]
pub(crate) mod tests;
