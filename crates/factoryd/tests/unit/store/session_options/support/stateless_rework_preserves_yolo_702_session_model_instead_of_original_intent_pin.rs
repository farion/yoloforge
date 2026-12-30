#[test]
fn stateless_mcp_preference_is_editable_for_chat_but_preserves_role_restrictions() {
    let mut spec: AgentSpec = serde_json::from_value(serde_json::json!({
        "role":factory_protocol::directs::ROLE, "prompt":"Continue", "profile":ExecutionProfile::default()
    })).unwrap();
    assert!(mcp_editable(&spec));
    spec.read_only = true;
    assert!(!mcp_editable(&spec));
    spec.read_only = false;
    spec.discussion = true;
    assert!(!mcp_editable(&spec));
    spec.discussion = false;
    spec.role = MERGER_ROLE.into();
    assert!(!mcp_editable(&spec));
}

#[test]
fn stateless_rework_preserves_yolo_702_session_model_instead_of_original_intent_pin() {
    let mut spec: AgentSpec = serde_json::from_value(serde_json::json!({
        "prompt":"Continue", "profile":ExecutionProfile {
            provider_id:"factory-openai".into(), model_id:"gpt-6.1-sol".into(),
            ..ExecutionProfile::default()
        }
    })).unwrap();
    let original = ModelSelection { access_id:"factory-google".into(), model_id:"gemini-4-carbon".into() };
    let current = ModelSelection { access_id:"factory-openai".into(), model_id:"gpt-6.1-sol".into() };
    // The successful manual turn changed the model; a later automatic turn must
    // use that model even when the Intent still has its original assignment.
    assert_eq!(selected_model(&spec, None), current);
    assert_ne!(selected_model(&spec, None), original);
    // Settings also apply before the first turn with the new model has run.
    spec.profile.provider_id = original.access_id.clone();
    spec.profile.model_id = original.model_id.clone();
    assert_eq!(selected_model(&spec, Some(current.clone())), current);
    assert_eq!(selected_model(&spec, None), original);
}
