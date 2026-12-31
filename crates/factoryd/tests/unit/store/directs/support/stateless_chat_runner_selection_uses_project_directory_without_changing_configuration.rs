#[test]
fn stateless_chat_runner_selection_uses_project_directory_without_changing_configuration() {
    let source = RunnerId::new();
    let server = RunnerId::new();
    let checkout = std::env::temp_dir().join("laptop-project");
    let mut project: Project = serde_json::from_value(serde_json::json!({
        "id":ProjectId::new(),"revision":1,"name":"Project","repository":checkout,
        "base_branch":"main","created_unix_ms":1,
        "runner_bindings":{source.to_string():{"repository_path":checkout,"service_registration":""}}
    })).unwrap();
    let before = serde_json::to_value(&project).unwrap();
    let local = logic::chat_workspace(&project);
    assert!(local.setup.is_none());
    assert_eq!(logic::chat_workspace(&project), local);
    assert_eq!(
        serde_json::to_value(&project).unwrap(),
        before,
        "selection must not rewrite the source anchor"
    );
    project.runner_bindings.clear();
    assert_eq!(logic::chat_workspace(&project), local);
    project.mirrors.insert(
        server,
        ProjectMirror {
            path: "/server/personal-project".into(),
        },
    );
    assert_eq!(
        logic::chat_workspace(&project),
        local,
        "Personal checkout mappings never affect Chat admission or execution"
    );
    assert!(validate_chat_runner(true).is_ok());
    assert!(validate_chat_runner(false).is_err());
}
