#[test]
fn stateless_manual_workspace_admission_does_not_depend_on_automatic_runner_sync() {
    for role in [
        factory_protocol::directs::ROLE,
        factory_protocol::releases::AGENT_ROLE,
    ] {
        assert!(!requires_synced_runner_receipt(role));
    }
    for role in ["", "implementer", MERGER_ROLE] {
        assert!(requires_synced_runner_receipt(role));
    }
}
