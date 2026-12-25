use std::{
    collections::{BTreeSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

use factory_core::{ProjectId, TicketId};
use factory_protocol::{
    IntentArchiveCursor, IntentArchivePage, IntentArchiveQuery, IntentArchiveRow,
    IntentArchiveSummary,
};

const SEARCH_DELAY: Duration = Duration::from_millis(250);
const CACHE_LIMIT: usize = 1000;
const PREFETCH_ROWS: usize = 8;

#[derive(PartialEq, Eq)]
struct View {
    project: ProjectId,
    query: String,
    online: bool,
    summary: IntentArchiveSummary,
}

#[derive(Default)]
pub(crate) struct Archive {
    view: Option<View>,
    cache: VecDeque<(ProjectId, Arc<IntentArchiveRow>)>,
    pub rows: Vec<Arc<IntentArchiveRow>>,
    pub generation: u64,
    pub pending: Option<u64>,
    next: Option<IntentArchiveCursor>,
    loaded: bool,
    pub failed: bool,
    ready_at: Option<Instant>,
}

impl Archive {
    pub fn select(
        &mut self,
        project: ProjectId,
        query: &str,
        online: bool,
        summary: IntentArchiveSummary,
        now: Instant,
    ) -> bool {
        let view = View {
            project,
            query: query.chars().take(1024).collect(),
            online,
            summary,
        };
        if self.view.as_ref() == Some(&view) {
            return false;
        }
        self.ready_at = (online && summary.count > 0).then(|| {
            now + if view.query.is_empty() {
                Duration::ZERO
            } else {
                SEARCH_DELAY
            }
        });
        self.pending = None;
        self.failed = false;
        self.loaded = false;
        self.next = None;
        self.generation = self.generation.wrapping_add(1);
        self.rows.clear();
        if !online {
            let needle = view.query.to_lowercase();
            self.rows.extend(
                self.cache
                    .iter()
                    .filter(|(owner, row)| {
                        *owner == project
                            && (needle.is_empty()
                                || [&row.title, &row.key, &row.preview]
                                    .into_iter()
                                    .chain(row.intent_title.iter())
                                    .any(|field| field.to_lowercase().contains(&needle)))
                    })
                    .map(|(_, row)| row.clone()),
            );
            self.rows
                .sort_by_key(|row| std::cmp::Reverse((row.created_unix_ms, row.id)));
        }
        self.view = Some(view);
        true
    }

    pub fn debounce_remaining(&self, now: Instant) -> Option<Duration> {
        self.ready_at
            .and_then(|ready| ready.checked_duration_since(now))
            .filter(|delay| !delay.is_zero())
    }

    pub fn request(
        &self,
        visible_end: usize,
        now: Instant,
    ) -> Option<(ProjectId, IntentArchiveQuery)> {
        let view = self.view.as_ref()?;
        if !view.online
            || self.pending.is_some()
            || self.failed
            || (self.loaded && self.next.is_none())
            || self.ready_at.is_none_or(|ready| now < ready)
            || visible_end.saturating_add(PREFETCH_ROWS) < self.rows.len()
        {
            return None;
        }
        Some((
            view.project,
            IntentArchiveQuery {
                q: view.query.clone(),
                before_time: self.next.map(|cursor| cursor.created_unix_ms),
                before_id: self.next.map(|cursor| cursor.id),
            },
        ))
    }

    pub fn receive(
        &mut self,
        request: u64,
        result: Result<IntentArchivePage, String>,
        deleted: &BTreeSet<TicketId>,
    ) -> Option<String> {
        if self.pending != Some(request) {
            return None;
        }
        self.pending = None;
        let page = match result {
            Ok(page) => page,
            Err(error) => {
                self.failed = true;
                return Some(error);
            }
        };
        let Some(view) = &self.view else {
            return None;
        };
        let rows: Vec<_> = page
            .rows
            .into_iter()
            .filter(|row| !deleted.contains(&row.id))
            .map(Arc::new)
            .collect();
        let ids: BTreeSet<_> = rows.iter().map(|row| row.id).collect();
        self.cache.retain(|(_, row)| !ids.contains(&row.id));
        self.cache
            .extend(rows.iter().map(|row| (view.project, row.clone())));
        while self.cache.len() > CACHE_LIMIT {
            self.cache.pop_front();
        }
        self.rows.extend(rows);
        self.next = page.next_before;
        self.loaded = true;
        None
    }

    pub fn remove(&mut self, id: TicketId) {
        self.cache.retain(|(_, row)| row.id != id);
        self.rows.retain(|row| row.id != id);
    }

    pub fn invalidate(&mut self) {
        self.view = None;
        self.pending = None;
    }
}

#[cfg(test)]
#[path = "../tests/unit/intent_archive/tests.rs"]
pub(crate) mod tests;
