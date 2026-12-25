#[test]
fn stateless_runner_registration_accepts_full_feature_set_without_downgrade() {
    let mut body = RegisterRunner {
        id: RunnerId::new(),
        instance_id: InstanceId::new(),
        name: "Laptop".into(),
        location: RunnerLocation::Local,
        version: "0.2.72".into(),
        opencode: OpenCodeStatus::NotConfigured,
        capabilities: (0..38).map(|i| format!("feature-{i}")).collect(),
    };
    body.capabilities.push(REVIEWED_PUBLICATION_CAPABILITY.into());
    assert!(valid_runner_registration(&body),
        "Current runners must not fall back and lose reviewed publication");
    body.capabilities.resize(MAX_RUNNER_CAPABILITIES, "feature".into());
    assert!(valid_runner_registration(&body));
    body.capabilities.push("overflow".into());
    assert!(!valid_runner_registration(&body));
    body.capabilities = vec!["x".repeat(81)];
    assert!(!valid_runner_registration(&body));
    body.capabilities = vec![String::new()];
    assert!(!valid_runner_registration(&body));
}
