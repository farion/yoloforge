use super::*;
use serde_json::json;

#[test]
fn current_v1_without_workspace_metadata_upgrades_without_losing_preferences() {
    let directory = tempfile::tempdir().unwrap();
    let settings = Settings {
        sidebar_collapsed: true,
        task_keep_open: true,
        ..Default::default()
    };
    format::save_settings_in(directory.path(), &settings).unwrap();
    let path = directory.path().join("desktop.json");
    let mut document: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    document["data"]
        .as_object_mut()
        .unwrap()
        .remove("workspaces");
    fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    let loaded = format::load_settings_in(directory.path()).unwrap();
    assert!(loaded.workspaces.is_empty());
    assert!(loaded.sidebar_collapsed && loaded.task_keep_open);
    format::save_settings_in(directory.path(), &loaded).unwrap();
    let document: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(document["data"]["workspaces"], json!([]));
}

#[test]
fn workspace_metadata_uses_existing_atomic_store_and_preserves_every_window() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = crate::tests::fixture();
    app.server = "https://factory.example".into();
    let project = app.settings.project.unwrap();
    app.push_session_tab(project, CommandId::new(), "Saved session".into(), None);
    app.query = "filter".into();
    app.remember_workspace(true);
    let mut other =
        crate::app::App::project_window(&egui::Context::default(), &app, ProjectId::new());
    other.remember_workspace(true);
    let expected = serde_json::to_value(&other.settings.workspaces).unwrap();
    format::save_settings_in(directory.path(), &other.settings).unwrap();
    let restored = format::load_settings_in(directory.path()).unwrap();
    assert_eq!(
        serde_json::to_value(&restored.workspaces).unwrap(),
        expected
    );
}
