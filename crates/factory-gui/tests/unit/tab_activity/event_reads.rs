use super::*;

fn update(kind: &str) -> factory_protocol::FactoryEvent {
    factory_protocol::FactoryEvent {
        sequence: 1,
        kind: kind.into(),
        aggregate_id: "test".into(),
        created_unix_ms: 1,
        payload: serde_json::Value::Null,
    }
}

fn setup() -> (App, TabStatusTarget, u64) {
    let mut app = crate::tests::fixture();
    app.backend.use_manual_snapshots_for_test();
    app.backend
        .connect("http://127.0.0.1:1", &"t".repeat(32))
        .unwrap();
    let snapshot = app.snapshot.as_ref().unwrap();
    let (project, command) = (snapshot.projects[0].id, snapshot.commands[0].id);
    app.open_session(project, command);
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .push(TAB_STATUS_CAPABILITY.into());
    let ctx = app.backend.context().clone();
    poll(&mut app, &ctx);
    let target = app.tab_activity.tabs[0];
    let request = app.tab_activity.request;
    (app, target, request)
}

fn idle() -> TabStatus {
    TabStatus {
        runner_id: None,
        intent_state_changed_unix_ms: 0,
        direct: None,
        intent_status: None,
        awaiting_title: false,
        session: TabSessionStatus::Idle,
    }
}

#[test]
fn idle_tabs_do_not_poll_and_only_relevant_events_refresh_status() {
    let (mut app, target, request) = setup();
    receive(&mut app, request, vec![(target, idle())]);
    let ctx = app.backend.context().clone();
    for _ in 0..100 {
        poll(&mut app, &ctx);
    }
    assert_eq!(app.tab_activity.request, request);
    assert!(!app.tab_activity.dirty);
    changed(&mut app, Some(&update("statistics.updated")));
    changed(&mut app, Some(&update("project.sync")));
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, request);
    changed(&mut app, Some(&update("command.updated")));
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, request + 1);
    assert!(app.tab_activity.loading);
}

#[test]
fn tab_events_ignore_other_projects_and_keep_one_trailing_refresh_per_burst() {
    let (mut app, target, first) = setup();
    receive(&mut app, first, vec![(target, idle())]);
    let ctx = app.backend.context().clone();
    let mut event = update("command.updated");
    event.payload = serde_json::json!({"project_id":factory_core::ProjectId::new()});
    changed(&mut app, Some(&event));
    assert!(!app.tab_activity.dirty);
    event.payload = serde_json::json!({"project_id":target.project});
    changed(&mut app, Some(&event));
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, first + 1);
    receive(&mut app, first + 1, vec![(target, idle())]);
    let deadline = app.tab_activity.event_window;
    for _ in 0..50 {
        changed(&mut app, Some(&event));
        poll(&mut app, &ctx);
    }
    assert_eq!(app.tab_activity.request, first + 1);
    assert_eq!(app.tab_activity.event_window, deadline);
    app.tab_activity.event_window = Some(Instant::now());
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, first + 2);
}

#[test]
fn tab_changes_during_a_read_survive_and_reconnect_reconciles_once() {
    let (mut app, target, first) = setup();
    changed(&mut app, Some(&update("question.updated")));
    receive(&mut app, first, vec![(target, idle())]);
    let ctx = app.backend.context().clone();
    poll(&mut app, &ctx);
    let second = app.tab_activity.request;
    assert_eq!(second, first + 1);
    receive(&mut app, second, vec![(target, idle())]);
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, second);
    changed(&mut app, None);
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, second + 1);
}

#[test]
fn failed_tab_reads_keep_status_and_retry_only_after_the_failure_deadline() {
    let (mut app, target, first) = setup();
    receive(&mut app, first, vec![(target, idle())]);
    changed(&mut app, None);
    let ctx = app.backend.context().clone();
    poll(&mut app, &ctx);
    let failed = app.tab_activity.request;
    receive(&mut app, failed, vec![]);
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, failed);
    assert_eq!(
        app.tab_activity.statuses[&target].session,
        TabSessionStatus::Idle
    );
    app.tab_activity.retry_after = Some(Instant::now());
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, failed + 1);
}

#[test]
fn unchanged_presence_and_resource_samples_do_not_reload_tab_status() {
    let (mut app, target, first) = setup();
    receive(&mut app, first, vec![(target, idle())]);
    let mut runners = app.snapshot.as_ref().unwrap().runners.clone();
    runners[0].last_seen_unix_ms += 60_000;
    for _ in 0..10 {
        presence_changed(&mut app, &runners);
    }
    let ctx = app.backend.context().clone();
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, first);
    runners[0].connection = factory_core::ConnectionState::Unreachable;
    presence_changed(&mut app, &runners);
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, first + 1);
}
