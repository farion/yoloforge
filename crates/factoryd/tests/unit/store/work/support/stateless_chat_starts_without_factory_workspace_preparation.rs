#[test]
fn stateless_chat_starts_without_factory_workspace_preparation() {
    assert!(!requires_prepared_workspace(
        factory_protocol::directs::ROLE,
        None
    ));
    assert!(!requires_prepared_workspace(
        factory_protocol::releases::AGENT_ROLE,
        None
    ));
    for role in [
        "orchestrator",
        "orchestrator-question",
        "orchestrator-memory",
    ] {
        assert!(!requires_prepared_workspace(role, None));
        assert!(!requires_synced_runner_receipt(role));
    }
    for role in ["", "implementer", "reviewer", MERGER_ROLE] {
        assert!(
            requires_prepared_workspace(role, None),
            "{role}: Factory execution retains workspace preparation"
        );
    }
    let repair = Some(factory_protocol::project_sync::CHECKOUT_REPAIR_WORKSPACE);
    assert!(!requires_prepared_workspace(MERGER_ROLE, repair));
    assert!(requires_prepared_workspace("implementer", repair));
    assert!(requires_prepared_workspace(MERGER_ROLE, Some("feature")));
}
