#[test]
fn stateless_chat_continues_only_in_the_current_project_checkout() {
    use factory_core::{CommandId, ProjectId, RunnerId, StreamId};
    let runner = RunnerId::new();
    let mut previous: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
        "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"hello","profile":factory_core::ExecutionProfile::default()},
        "workspace_spec":{"project_id":ProjectId::new(),"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,
            "base_branch":"main"}
    })).unwrap();
    let current = previous.workspace_spec.clone().unwrap();
    assert!(chat_can_continue(&previous, &current));
    previous.workspace_spec.as_mut().unwrap().branch = "factory/old-chat".into();
    assert!(
        !chat_can_continue(&previous, &current),
        "Old Factory sessions must start a new native session"
    );
    previous.workspace_spec = Some(current.clone());
    previous.workspace_spec.as_mut().unwrap().project_id = ProjectId::new();
    assert!(
        !chat_can_continue(&previous, &current),
        "Another project cannot retain the native session"
    );
    previous.workspace_spec = Some(current.clone());
    previous.workspace_spec.as_mut().unwrap().setup = Some(factory_core::ProjectSetup {
        runner_id: runner,
        repository_source: String::new(),
        repository_path: "/personal".into(),
        service_registration: String::new(),
        harness: None,
    });
    assert!(
        !chat_can_continue(&previous, &current),
        "Personal sessions are not moved or overwritten"
    );
    previous.workspace_spec = None;
    assert!(!chat_can_continue(&previous, &current));
}
