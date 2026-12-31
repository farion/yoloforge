use super::*;
use factory_core::{CommandId, ProjectId};

#[test]
fn desktop_shared_settings_keep_each_windows_restorable_tabs_and_selection() {
    let mut first = crate::tests::fixture();
    first.server = "https://factory.example".into();
    let project = first.settings.project.unwrap();
    first.push_session_tab(project, CommandId::new(), "first window".into(), None);
    first.query = "first query".into();
    first.remember_workspace(true);
    let other = ProjectId::new();
    let mut second = App::project_window(&egui::Context::default(), &first, other);
    second.push_session_tab(other, CommandId::new(), "second window".into(), None);
    second.push_session_tab(other, CommandId::new(), "another tab".into(), None);
    second.active_tab = 1;
    second.query = "second query".into();
    let mut data = DesktopData::new(&first, 1);
    data.enter(&mut second);
    second.remember_workspace(true);
    data.leave(&second, 2);
    data.enter(&mut first);
    first.remember_workspace(true);
    data.leave(&first, 1);
    let restored = App::project_window(&egui::Context::default(), &first, other);
    assert_eq!(restored.tabs.len(), 2);
    assert_eq!(restored.tabs[0].title, "second window");
    assert_eq!(restored.active_tab, 1);
    assert_eq!(restored.query, "second query");
    assert_eq!(first.tabs.len(), 1);
    assert_eq!(first.query, "first query");
    assert_eq!(first.workspace_projects_to_reopen(), vec![other]);
    // Closing just the second window removes it from automatic startup, but
    // selecting that project later still restores its previous local workspace.
    data.enter(&mut second);
    second.remember_workspace(false);
    data.leave(&second, 2);
    data.enter(&mut first);
    assert!(first.workspace_projects_to_reopen().is_empty());
    assert_eq!(
        App::project_window(&egui::Context::default(), &first, other)
            .tabs
            .len(),
        2
    );
}
