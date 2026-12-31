#[test]
fn stateless_chat_workspace_receipt_has_no_head_or_automatic_sync_dependency() {
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"prepare_workspace","state":"accepted","created_unix_ms":1,
        "workspace_spec":{"project_id":ProjectId::new(),"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,
            "base_branch":"main"}
    })).unwrap();
    let mut workspace = Workspace {
        path: "/existing/checkout".into(),
        branch: factory_protocol::directs::CHECKOUT_WORKSPACE.into(),
        base_commit: String::new(),
    };
    assert!(valid_workspace_result(&command, &workspace));
    assert!(!sync_first_turn(&command));
    workspace.base_commit = "a".repeat(40);
    assert!(
        !valid_workspace_result(&command, &workspace),
        "Chat cannot produce a Git snapshot receipt"
    );
    command.workspace_spec.as_mut().unwrap().branch = "factory/work".into();
    workspace.branch = "factory/work".into();
    assert!(valid_workspace_result(&command, &workspace));
    let pin = workspace.base_commit.clone();
    command.workspace_spec.as_mut().unwrap().setup = Some(ProjectSetup {
        runner_id: command.runner_id,
        repository_source: format!("{SYNC_REPOSITORY_PREFIX}{pin}"),
        repository_path: String::new(),
        service_registration: String::new(),
        harness: None,
    });
    assert!(valid_workspace_result(&command, &workspace));
    workspace.base_commit = "b".repeat(40);
    assert!(
        !valid_workspace_result(&command, &workspace),
        "A different sync head cannot replace the assigned base"
    );
    command.workspace_spec.as_mut().unwrap().setup = None;
    workspace.base_commit.clear();
    assert!(
        !valid_workspace_result(&command, &workspace),
        "Implementations still require a verified Git base"
    );
}
