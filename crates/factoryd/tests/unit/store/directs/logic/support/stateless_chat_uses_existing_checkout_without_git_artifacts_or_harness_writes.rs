#[test]
fn stateless_chat_uses_existing_checkout_without_git_artifacts_or_harness_writes() {
    use factory_core::{Project, ProjectId, RunnerId};
    let runner = RunnerId::new();
    let project: Project = serde_json::from_value(serde_json::json!({
        "id":ProjectId::new(),"revision":1,"name":"Chat","repository":"factory:managed",
        "base_branch":"main","created_unix_ms":1,
        "runner_bindings":{runner.to_string():{"repository_path":"C:/personal/checkout","service_registration":""}}
    })).unwrap();
    let spec = chat_workspace(&project);
    assert_eq!(spec.branch, factory_protocol::directs::CHECKOUT_WORKSPACE);
    assert!(spec.checkpoint.is_none());
    assert!(spec.target_git.is_none());
    assert!(
        spec.setup.is_none(),
        "Chat sends no personal path, harness or service registration"
    );
    assert!(validate_follow_up(false).is_ok());
    assert!(
        validate_follow_up(true).is_err(),
        "A follow-up cannot import a Chat Git snapshot"
    );
}
