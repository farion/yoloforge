#[test]
fn stateless_values_reject_retired_engineer_grants_but_accept_explicit_chat_grants() {
    let mut input = Save {
        key: "SETTING".into(),
        kind: Kind::Value,
        description: "Project setting".into(),
        value: Some("value".into()),
        grants: Grants::default(),
    };
    input
        .grants
        .agents
        .insert(factory_protocol::releases::AGENT_ROLE.into());
    assert!(validate(Some(ProjectId::new()), &input).is_err());
    input.grants.agents.clear();
    input
        .grants
        .agents
        .insert(factory_protocol::directs::ROLE.into());
    assert!(validate(Some(ProjectId::new()), &input).is_ok());
}
