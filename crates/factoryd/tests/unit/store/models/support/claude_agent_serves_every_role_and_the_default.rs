#[test]
fn claude_agent_serves_every_role_and_the_default() {
    let selected = ModelSelection {
        access_id: CLAUDE_AGENT_ACCESS.into(),
        model_id: "opus".into(),
    };
    let roles = RoleModels {
        orchestrator: Some(selected.clone()),
        implementer: Some(selected.clone()),
        reviewer: Some(selected.clone()),
        supervisor: Some(selected.clone()),
        memorizer: Some(selected.clone()),
        merger: None,
    };
    let factory = FactoryModelSettings {
        reasoning: Default::default(),
        revision: Revision(0),
        default_model: None,
        roles: RoleModels::default(),
        accesses: vec![ModelAccess {
            details: Default::default(),
            id: selected.access_id.clone(),
            name: "Claude Agent".into(),
            models: vec![selected.model_id.clone()],
            transports: Default::default(),
        }],
    };
    assert!(check_roles(&factory, &roles, None).is_ok());
    for role in [
        "orchestrator",
        "orchestrator-question",
        "orchestrator-memory",
        "implementer",
        "reviewer",
        "supervisor",
        "memorizer",
    ] {
        assert_eq!(resolve(&factory, &roles, role), Some(selected.clone()));
    }
    assert!(check_roles(
        &factory,
        &RoleModels {
            merger: Some(selected.clone()),
            ..roles.clone()
        },
        None
    )
    .is_ok());
    let default = FactoryModelSettings {
        default_model: Some(selected.clone()),
        ..factory.clone()
    };
    assert_eq!(
        resolve(&default, &RoleModels::default(), MERGER_ROLE),
        Some(selected)
    );
    let mut changed_catalog = factory;
    changed_catalog.accesses[0].models.clear();
    assert!(check_roles(&changed_catalog, &roles, Some(&roles)).is_ok());
    assert!(check_roles(&changed_catalog, &roles, None).is_err());
}
