#[test]
fn stateless_release_source_ignores_retired_repository_modes_and_personal_paths() {
    let runner = RunnerId::new();
    let mut project: Project = serde_json::from_value(serde_json::json!({
        "id": ProjectId::new(), "revision": 1, "name": "Managed",
        "repository": "factory:managed", "base_branch": "main", "created_unix_ms": 0,
        "runner_bindings": {runner.to_string(): {"repository_path": "", "service_registration": ""}},
        "mirrors": {runner.to_string(): {"path": "/personal/checkout"}}
    })).unwrap();
    let observed = release_checkout(&project);
    assert_eq!(observed.path, PROJECT_CHECKOUT);
    assert_eq!(observed.branch, "main");
    project.repository = "/legacy/source".into();
    project.setup = Some(ProjectSetup {
        repository_source: "/legacy/source".into(), runner_id: runner,
        repository_path: String::new(), service_registration: String::new(), harness: None,
    });
    assert_eq!(release_checkout(&project), observed);
    project.repository = "https://example.invalid/repository.git".into();
    project.runner_bindings.clear();
    project.mirrors.clear();
    project.setup = None;
    assert_eq!(release_checkout(&project), observed);
}
