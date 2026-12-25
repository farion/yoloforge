#[test]
fn stateless_chat_analysis_cannot_cross_project_boundaries_or_mutate() {
    let project=ProjectId::new();
    assert!(same_project(project,project).is_ok());
    assert!(same_project(project,ProjectId::new()).is_err());
    assert!(serde_json::from_value::<Tool>(json!({"action":"project_log","before":null,"project":"foreign"})).is_err());
    assert!(serde_json::from_value::<Tool>(json!({"action":"intent_action","intent":TicketId::new(),
        "body":{"request_id":RequestId::new(),"action":"merge"}})).is_err(),
        "Analysis tools must not accept mutations");
    for action in ["create_intent", "prompt_session", "interrupt_session", "start_release"] {
        assert!(serde_json::from_value::<Tool>(json!({"action":action})).is_err());
    }
}
