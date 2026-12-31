use super::*;
use std::sync::Arc;

#[test]
fn workspace_round_trip_restores_order_selection_views_and_all_tab_kinds_without_history() {
    let mut app = crate::tests::fixture();
    app.server = "https://factory.example/".into();
    let project = app.settings.project.unwrap();
    app.settings.page = Page::Tasks;
    app.query = "remember this search".into();
    app.task_filter = 2;
    app.sessions_closed = true;
    let intent = TicketId::new();
    let execution = CommandId::new();
    app.push_session_tab(project, CommandId::new(), "Intent".into(), None);
    app.tabs[0].intent = Some(intent);
    app.tabs[0].selected_execution = Some(execution);
    app.tabs[0].phase_log = Some("integrator");
    app.tabs[0].sidebar_visible = true;
    app.tabs[0].show_versions = true;
    app.tabs[0].follow = false;
    let direct = CommandId::new();
    app.open_direct_tab(project, direct, None, "Chat".into());
    crate::project_merger_view::open(&mut app, project);
    app.active_tab = 2;
    app.remember_workspace(true);
    let expected = serde_json::to_value(&app.settings.workspaces).unwrap();
    let settings = serde_json::to_vec(&app.settings).unwrap();
    assert!(!String::from_utf8_lossy(&settings).contains("\"archives\""));
    let mut restarted = crate::tests::fixture();
    restarted.settings = serde_json::from_slice(&settings).unwrap();
    restarted.server = "https://factory.example".into();
    restarted.restore_workspace();
    assert_eq!(restarted.tabs.len(), 3);
    assert_eq!(restarted.active_tab, 2);
    assert_eq!(restarted.settings.page, Page::Tasks);
    assert_eq!(restarted.query, "remember this search");
    assert_eq!(restarted.task_filter, 2);
    assert!(restarted.sessions_closed);
    assert_eq!(restarted.tabs[0].intent, Some(intent));
    assert_eq!(restarted.tabs[0].selected_execution, Some(execution));
    assert_eq!(restarted.tabs[0].phase_log, Some("integrator"));
    assert!(restarted.tabs[0].sidebar_visible);
    assert!(!restarted.tabs[0].follow);
    assert!(restarted.tabs[0].show_versions);
    assert_eq!(restarted.tabs[1].direct_id, Some(direct));
    assert!(restarted.tabs[2].merger);
    assert!(restarted
        .tabs
        .iter()
        .all(|tab| tab.archives.is_empty() && tab.loading.is_empty()));
    restarted.remember_workspace(true);
    assert_eq!(
        serde_json::to_value(&restarted.settings.workspaces).unwrap(),
        expected
    );
}

#[test]
fn workspace_changes_replace_tabs_and_keep_home_selected_and_peer_windows_isolated() {
    let mut app = crate::tests::fixture();
    app.server = "https://factory.example".into();
    let project = app.settings.project.unwrap();
    app.push_session_tab(project, CommandId::new(), "first".into(), None);
    app.push_session_tab(project, CommandId::new(), "closed".into(), None);
    app.remember_workspace(true);
    let other = ProjectId::new();
    let mut peer = App::project_window(&egui::Context::default(), &app, other);
    peer.query = "peer".into();
    peer.remember_workspace(true);
    app.settings.workspaces = peer.settings.workspaces.clone();
    app.tabs.pop();
    app.active_tab = 0;
    app.query = "main".into();
    app.remember_workspace(true);
    app.settings_dirty = false;
    app.remember_workspace(true);
    assert!(
        !app.settings_dirty,
        "unchanged navigation does not cause disk writes"
    );
    app.restore_workspace();
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.query, "main");
    assert_eq!(app.workspace_projects_to_reopen(), vec![other]);
    app.settings.project = Some(other);
    app.restore_workspace();
    assert!(app.tabs.is_empty());
    assert_eq!(app.query, "peer");
    app.remember_workspace(false);
    app.settings.project = Some(project);
    assert!(app.workspace_projects_to_reopen().is_empty());
    app.server = "https://different.example".into();
    app.restore_workspace();
    assert!(app.tabs.is_empty());
    assert!(app.query.is_empty());
    assert_eq!(app.active_tab, 0);
}

#[test]
fn workspace_restore_bounds_selection_and_reads_archived_destinations_once() {
    let mut app = crate::tests::fixture();
    app.server = "https://factory.example".into();
    let project = app.settings.project.unwrap();
    app.push_session_tab(project, CommandId::new(), "archived".into(), None);
    let intent = TicketId::new();
    app.tabs[0].intent = Some(intent);
    app.remember_workspace(true);
    app.settings.workspaces[0].active_tab = usize::MAX;
    app.restore_workspace();
    assert_eq!(app.active_tab, 1);
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .push(desktop_reads::CAPABILITY.into());
    app.load_active_workspace_context();
    assert!(app.intent_context_pending.contains(&intent));
    app.load_active_workspace_context();
    assert_eq!(app.intent_context_pending.len(), 1);
    app.tabs[0].intent = None;
    let root = app.tabs[0].root;
    app.load_active_workspace_context();
    assert!(app.session_context_loading.contains(&root));
    app.load_active_workspace_context();
    assert_eq!(app.session_context_loading.len(), 1);
}

#[test]
fn workspace_startup_keeps_the_global_window_and_reopens_only_surviving_projects() {
    let mut app = crate::tests::fixture();
    app.server = "https://factory.example".into();
    let project = app.settings.project.unwrap();
    app.query = "project query".into();
    app.remember_workspace(true);
    app.settings.project = None;
    app.query = "global query".into();
    app.remember_workspace(true);
    app.settings.project = Some(project);
    app.restore_startup_workspace();
    assert_eq!(app.settings.project, None);
    assert_eq!(app.query, "global query");
    assert_eq!(app.workspace_projects_to_reopen(), vec![project]);
    app.remember_workspace(false);
    app.restore_startup_workspace();
    assert_eq!(app.settings.project, Some(project));
    assert_eq!(app.query, "project query");
}
