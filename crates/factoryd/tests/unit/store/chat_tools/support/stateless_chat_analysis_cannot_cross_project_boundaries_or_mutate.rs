#[test]
fn stateless_chat_analysis_cannot_cross_project_boundaries_or_mutate() {
    let project = ProjectId::new();
    assert!(same_project(project, project).is_ok());
    assert!(same_project(project, ProjectId::new()).is_err());
    assert!(serde_json::from_value::<Tool>(
        json!({"action":"project_log","before":null,"project":"foreign"})
    )
    .is_err());
    assert!(
        serde_json::from_value::<Tool>(json!({"action":"intent_action","intent":TicketId::new(),
        "body":{"request_id":RequestId::new(),"action":"merge"}}))
        .is_err(),
        "Analysis tools must not accept mutations"
    );
    for action in [
        "create_intent",
        "prompt_session",
        "interrupt_session",
        "start_release",
    ] {
        assert!(serde_json::from_value::<Tool>(json!({"action":action})).is_err());
    }
}
#[test]
fn stateless_log_access_follows_current_source_project_even_for_an_existing_grant() {
    let source = ProjectId::new();
    let other = ProjectId::new();
    let legacy: Project = serde_json::from_value(json!({
        "id":source, "revision":1, "name":"legacy", "repository":"factory:managed",
        "base_branch":"main", "created_unix_ms":1, "profile":ExecutionProfile::default()
    }))
    .unwrap();
    assert!(!legacy.cross_project_logs);
    for enabled in [legacy.cross_project_logs, true, false] {
        for own in [None, Some(source)] {
            assert_eq!(
                LogTarget::Project(own).authorize(source, enabled).unwrap(),
                source
            );
        }
        assert_eq!(
            LogTarget::Project(Some(other))
                .authorize(source, enabled)
                .ok(),
            enabled.then_some(other)
        );
        for target in [LogTarget::Factory, LogTarget::Runner] {
            assert_eq!(target.authorize(source, enabled).is_ok(), enabled);
        }
        assert!(same_project(source, other).is_err());
    }
    assert!(
        matches!(serde_json::from_value::<Tool>(json!({"action":"project_log","project":other})),
        Ok(Tool::ProjectLog { project: Some(id), .. }) if id == other)
    );
    for action in ["project", "read_session", "list_sessions", "server_logs"] {
        assert!(serde_json::from_value::<Tool>(json!({"action":action,"project":other})).is_err());
    }
}
