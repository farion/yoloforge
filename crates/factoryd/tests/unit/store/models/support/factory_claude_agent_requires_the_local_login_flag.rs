#[test]
fn factory_claude_agent_requires_the_local_login_flag() {
    let claude = ModelSelection {
        access_id: CLAUDE_AGENT_ACCESS.into(),
        model_id: "haiku".into(),
    };
    let other = ModelSelection {
        access_id: "factory-x".into(),
        model_id: "m".into(),
    };
    assert!(check_factory_claude_agent(Some(&claude), None, (None, None), false).is_err());
    assert!(check_factory_claude_agent(None, Some(&claude), (None, None), false).is_err());
    assert!(check_factory_claude_agent(
        Some(&claude),
        Some(&claude),
        (Some(&claude), Some(&claude)),
        false
    )
    .is_ok());
    assert!(check_factory_claude_agent(Some(&other), None, (None, None), false).is_ok());
    assert!(check_factory_claude_agent(Some(&claude), Some(&claude), (None, None), true).is_ok());
}
