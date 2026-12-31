#[test]
fn factory_roles_are_not_user_prompt_targets() {
    for role in [
        MERGER_ROLE,
        "approved-publication",
        "orchestrator",
        "orchestrator-question",
        "orchestrator-memory",
        "memorizer",
        "supervisor",
        "reviewer",
    ] {
        assert!(factory_agent_name(role).is_some(), "{role}");
    }
    for role in ["", "implementer", "direct", "release-agent"] {
        assert_eq!(factory_agent_name(role), None, "{role}");
    }
}
