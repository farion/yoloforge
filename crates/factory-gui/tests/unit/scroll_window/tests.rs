use super::*;
use factory_core::*;
use factory_protocol::desktop_reads::*;

fn id(index: u64) -> TicketId {
    format!("00000000-0000-0000-0000-{index:012x}")
        .parse()
        .unwrap()
}

pub(crate) fn page(snapshot: &factory_protocol::Snapshot, high: u64) -> ViewResponse {
    let project = ProjectId::new();
    let rows = (high - 24..=high)
        .rev()
        .map(|n| IntentRow {
            keep_active: false,
            depends_on: vec![],
            id: id(n),
            project_id: project,
            revision: Revision(1),
            key: format!("TEST-{n}"),
            title: format!("Intent {n}"),
            intent_title: None,
            has_prompt: false,
            preview: "Preview".into(),
            status: TicketState::Done,
            draft: false,
            execution_command: None,
            requested_session: None,
            requested_runner: None,
            routing_note: String::new(),
            priority: 1,
            created_unix_ms: n,
            updated_unix_ms: n,
            state_changed_unix_ms: n,
            attachment_count: 0,
        })
        .collect::<Vec<_>>();
    ViewResponse {
        runner_offline: false,
        overview_counts: None,
        activity_counts: None,
        direct_counts: None,
        navigation: None,
        project_picker: Default::default(),
        snapshot: snapshot.clone(),
        previous: Some(PageCursor {
            sort_key: high,
            id: id(high).to_string(),
        }),
        next: Some(PageCursor {
            sort_key: high - 24,
            id: id(high - 24).to_string(),
        }),
        next_sequence: None,
        counts: Vec::new(),
        rows,
    }
}

pub(crate) fn snapshot() -> factory_protocol::Snapshot {
    serde_json::from_value(serde_json::json!({
        "protocol_version":factory_protocol::PROTOCOL_VERSION,"server_version":"test","boot_id":BootId::new(),"revision":1,"runners":[]
    })).unwrap()
}

#[test]
fn lazy_scroll_window_stays_bounded_in_both_directions_and_refetches_evicted_pages() {
    let snapshot = snapshot();
    let mut window = Window::default();
    let base = ViewQuery {
        view: "tasks".into(),
        bucket: Bucket::Archive,
        ..Default::default()
    };
    for high in (1000..=2000)
        .step_by(25)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let query = ViewQuery {
            before_key: Some(high + 1),
            before_id: Some(id(high + 1).to_string()),
            ..base.clone()
        };
        let view = window.receive(&query, page(&snapshot, high));
        assert!(view.rows.len() <= MAX_PAGES * PAGE_SIZE);
        assert!(window.pages.len() <= MAX_PAGES);
        assert_eq!(view.next.as_ref().unwrap().sort_key, high - 24);
    }
    for high in (1075..=2000).step_by(25) {
        let query = ViewQuery {
            reverse: true,
            before_key: Some(high - 25),
            before_id: Some(id(high - 25).to_string()),
            ..base.clone()
        };
        let view = window.receive(&query, page(&snapshot, high));
        assert!(view.rows.len() <= MAX_PAGES * PAGE_SIZE);
        assert!(window.pages.len() <= MAX_PAGES);
        assert_eq!(view.previous.as_ref().unwrap().sort_key, high);
        assert_eq!(view.rows[0].created_unix_ms, high);
    }
}

#[test]
fn lazy_scroll_window_replaces_refreshes_and_discards_other_filters_and_server_restarts() {
    let snapshot = snapshot();
    let mut window = Window::default();
    let query = ViewQuery {
        view: "tasks".into(),
        ..Default::default()
    };
    window.receive(&query, page(&snapshot, 100));
    let mut fresh = page(&snapshot, 100);
    fresh.rows[0].title = "Updated".into();
    let view = window.receive(&query, fresh);
    assert_eq!(view.rows.len(), 25);
    assert_eq!(view.rows[0].title, "Updated");
    let changed = ViewQuery {
        q: "other".into(),
        ..query
    };
    let view = window.receive(&changed, page(&snapshot, 75));
    assert_eq!(view.rows.len(), 25);
    let mut restarted = snapshot.clone();
    restarted.boot_id = BootId::new();
    let query = ViewQuery {
        before_key: Some(50),
        before_id: Some(id(50).to_string()),
        ..changed
    };
    let view = window.receive(&query, page(&restarted, 49));
    assert_eq!(view.rows.len(), 25);
    assert_eq!(window.pages.len(), 1);
}

#[test]
fn lazy_scroll_refresh_reseeks_adjacent_pages_when_new_entries_move_the_boundary() {
    let snapshot = snapshot();
    let mut window = Window::default();
    let base = ViewQuery {
        view: "tasks".into(),
        ..Default::default()
    };
    window.receive(&base, page(&snapshot, 100));
    let second = ViewQuery {
        before_key: Some(76),
        before_id: Some(id(76).to_string()),
        ..base.clone()
    };
    window.receive(&second, page(&snapshot, 75));
    let third = ViewQuery {
        before_key: Some(51),
        before_id: Some(id(51).to_string()),
        ..base.clone()
    };
    window.receive(&third, page(&snapshot, 50));
    window.receive(&base, page(&snapshot, 102));
    let corrected = window.views()[1].query.clone();
    assert_eq!(corrected.before_key, Some(78));
    window.receive(&corrected, page(&snapshot, 77));
    let corrected = window.views()[2].query.clone();
    assert_eq!(corrected.before_key, Some(53));
    let view = window.receive(&corrected, page(&snapshot, 52));
    assert_eq!(view.rows.len(), 75);
    assert_eq!(window.pages.len(), 3);
    assert_eq!(
        view.rows
            .iter()
            .map(|r| r.created_unix_ms)
            .collect::<Vec<_>>(),
        (28..=102).rev().collect::<Vec<_>>()
    );
}
