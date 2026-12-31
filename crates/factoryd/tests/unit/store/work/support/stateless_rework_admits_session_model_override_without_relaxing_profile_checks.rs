#[test]
fn stateless_rework_admits_session_model_override_without_relaxing_profile_checks() {
    let previous = ExecutionProfile {
        provider_id: "factory-google".into(),
        model_id: "gemini-4-carbon".into(),
        ..ExecutionProfile::default()
    };
    let selected = factory_protocol::models::ModelSelection {
        access_id: "factory-openai".into(),
        model_id: "gpt-6.1-sol".into(),
    };
    let mut next = previous.clone();
    super::models::apply(&mut next, &selected);
    assert!(continuation_profile_matches(
        &previous,
        &next,
        Some(&selected)
    ));
    assert!(!continuation_profile_matches(&previous, &next, None));
    assert!(continuation_profile_matches(&next, &next, None));
    next.test_command = "different toolchain configuration".into();
    assert!(!continuation_profile_matches(
        &previous,
        &next,
        Some(&selected)
    ));
}
