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

#[test]
fn stateless_release_start_is_independent_of_intent_publication_recovery() {
    let source=include_str!("../../../../../src/store/releases.rs");
    let admission=source.split("pub(crate) fn start_release(").nth(1).unwrap()
        .split("pub(crate) fn claim_release_github(").next().unwrap();
    assert!(!admission.contains("require_no_publication_recovery"));
    assert!(!admission.contains("publication_recovery_holds"));
    assert!(admission.contains("p.paused || busy(tx, id)?"));
    assert!(admission.contains("pinned_commit("));
    let busy=source.split("fn busy(").nth(1).unwrap().split("fn pinned_commit(").next().unwrap();
    assert!(busy.contains("locked(db, id)"));
    assert!(!busy.contains("publication_recovery"));
}
