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
pub(crate) mod tests {
    use super::*;
    use factory_core::TicketState;

    pub(crate) fn row(index: u64) -> IntentArchiveRow {
        IntentArchiveRow {
            id: TicketId::new(),
            key: format!("TEST-{index}"),
            title: format!("Archive row {index}"),
            intent_title: None,
            has_prompt: false,
            preview: format!("Preview {index}"),
            status: TicketState::Done,
            state_changed_unix_ms: index,
            execution_command: None,
            created_unix_ms: index,
            attachment_count: 0,
        }
    }

    #[test]
    fn older_pages_only_load_near_the_end_and_append_without_resetting_the_view() {
        let project = ProjectId::new();
        let summary = IntentArchiveSummary {
            count: 51,
            version: 1,
        };
        let now = Instant::now();
        let mut archive = Archive::default();
        assert!(archive.select(project, "", true, summary, now));
        assert_eq!(
            archive.request(0, now),
            Some((project, IntentArchiveQuery::default()))
        );
        let rows: Vec<_> = (1..=50).rev().map(row).collect();
        let cursor = IntentArchiveCursor {
            created_unix_ms: 1,
            id: rows.last().unwrap().id,
        };
        archive.pending = Some(1);
        assert!(archive.request(0, now).is_none());
        archive.receive(
            1,
            Ok(IntentArchivePage {
                rows: rows.clone(),
                next_before: Some(cursor),
            }),
            &BTreeSet::new(),
        );
        assert!(archive.request(15, now).is_none());
        assert_eq!(
            archive.request(42, now).unwrap().1.before_id,
            Some(cursor.id)
        );
        let generation = archive.generation;
        archive.pending = Some(2);
        archive.receive(
            2,
            Ok(IntentArchivePage {
                rows: vec![row(0)],
                next_before: None,
            }),
            &BTreeSet::new(),
        );
        assert_eq!(archive.rows.len(), 51);
        assert!(archive
            .rows
            .iter()
            .take(50)
            .zip(rows)
            .all(|(a, b)| **a == b));
        assert_eq!(archive.generation, generation);
        assert!(archive.request(51, now).is_none());
    }

    #[test]
    fn query_changes_drop_late_responses_and_offline_search_is_limited_to_cached_rows() {
        let project = ProjectId::new();
        let other = ProjectId::new();
        let now = Instant::now();
        let summary = IntentArchiveSummary {
            count: 700,
            version: 3,
        };
        let mut archive = Archive::default();
        archive.select(project, "", true, summary, now);
        archive.pending = Some(1);
        let cached = row(700);
        archive.receive(
            1,
            Ok(IntentArchivePage {
                rows: vec![cached.clone()],
                next_before: None,
            }),
            &BTreeSet::new(),
        );
        archive.pending = Some(2);
        archive.select(project, "very old", true, summary, now);
        assert!(archive.request(0, now).is_none());
        archive.receive(
            2,
            Ok(IntentArchivePage {
                rows: vec![row(1)],
                next_before: None,
            }),
            &BTreeSet::new(),
        );
        assert!(archive.rows.is_empty());
        assert_eq!(
            archive.request(0, now + SEARCH_DELAY).unwrap().1.q,
            "very old"
        );
        archive.pending = Some(3);
        assert_eq!(
            archive
                .receive(3, Err("network".into()), &BTreeSet::new())
                .as_deref(),
            Some("network")
        );
        assert!(archive.request(0, now + SEARCH_DELAY).is_none());
        archive.select(project, "test-700", false, summary, now);
        assert_eq!(archive.rows[0].id, cached.id);
        assert!(archive.request(1, now).is_none());
        archive.select(other, "test-700", false, summary, now);
        assert!(archive.rows.is_empty());
    }

    #[test]
    fn archive_details_open_without_the_ticket_in_the_snapshot_and_ignore_an_old_click() {
        use crate::{backend::Event, model::Page};
        use factory_core::PromptFile;

        let mut app = crate::tests::fixture();
        app.set_page(Page::Tasks);
        app.task_filter = 2;
        let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
        ticket.id = TicketId::new();
        ticket.status = TicketState::Done;
        ticket.execution_command = None;
        ticket.files = vec![PromptFile {
            name: "intent.txt".into(),
            mime: "text/plain".into(),
            data: "dGVzdA==".into(),
        }];
        let project = ticket.project_id;

        app.opening_archived_intent = Some((2, ticket.id, project, app.intent_archive.generation));
        app.backend
            .emit_for_test(Event::OpenArchivedIntent(1, Ok(ticket.clone())));
        app.receive();
        assert!(app.tabs.is_empty() && app.task_payloads.is_empty());

        app.backend
            .emit_for_test(Event::OpenArchivedIntent(2, Ok(ticket.clone())));
        app.receive();
        assert_eq!(app.tabs[app.active_tab - 1].intent, Some(ticket.id));
        assert_eq!(app.task_payloads[&ticket.id].files, ticket.files);
        assert!(app
            .snapshot
            .as_ref()
            .unwrap()
            .tickets
            .iter()
            .all(|t| t.id != ticket.id));
    }
}
