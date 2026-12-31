#[test]
fn stateless_chat_ignores_all_personal_paths_on_windows_and_linux() {
    use factory_core::{Project, ProjectId, RunnerId};
    let runner = RunnerId::new();
    let other = RunnerId::new();
    let mut project: Project = serde_json::from_value(serde_json::json!({
        "id":ProjectId::new(),"revision":1,"name":"Chat","repository":"factory:managed",
        "base_branch":"main","created_unix_ms":1,
        "mirrors":{runner.to_string():{"path":"C:/users/project"}},
        "setup":{"runner_id":other,"repository_source":"/other/source",
            "repository_path":"/other/checkout","service_registration":"other-service"}
    }))
    .unwrap();
    let expected = chat_workspace(&project);
    for path in [
        "/personal/project",
        "C:/users/project",
        r"\\?\C:\Users\project",
        r"\\server\share\project",
        "relative/project",
        "",
    ] {
        project.runner_bindings.insert(
            runner,
            factory_core::ProjectLocation {
                repository_path: path.into(),
                service_registration: "personal-service".into(),
            },
        );
        project
            .mirrors
            .insert(runner, factory_core::ProjectMirror { path: path.into() });
        let before = project.clone();
        assert_eq!(chat_workspace(&project), expected);
        assert_eq!(project, before);
    }
    project.runner_bindings.clear();
    project.mirrors.clear();
    project.setup = None;
    assert_eq!(
        chat_workspace(&project),
        expected,
        "No local path is required"
    );
}
