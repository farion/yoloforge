#[test]
fn stateless_claude_pending_provider_binds_only_its_first_eligible_catalog() {
    let mut settings = FactoryModelSettings {
        reasoning: Default::default(),
        revision: Revision(0),
        accesses: vec![],
        roles: RoleModels::default(),
        default_model: None,
    };
    assert!(!bind_pending_claude_catalog(&settings, None, true));
    settings.accesses.push(ModelAccess {
        details: Default::default(),
        id: CLAUDE_AGENT_ACCESS.into(),
        name: "Arbeit".into(),
        models: vec![],
        transports: Default::default(),
    });
    assert!(!bind_pending_claude_catalog(&settings, None, false));
    assert!(bind_pending_claude_catalog(&settings, None, true));
    assert!(!bind_pending_claude_catalog(
        &settings,
        Some(RunnerId::new()),
        true
    ));
}
