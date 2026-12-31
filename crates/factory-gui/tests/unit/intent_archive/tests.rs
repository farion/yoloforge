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

    app.opening_archived_intent = Some((
        2,
        ticket.id,
        project,
        crate::app::IntentOrigin::Archive(app.intent_archive.generation),
    ));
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
