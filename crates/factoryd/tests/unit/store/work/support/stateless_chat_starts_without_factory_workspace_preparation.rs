#[test]
fn stateless_chat_starts_without_factory_workspace_preparation() {
    assert!(!requires_prepared_workspace(factory_protocol::directs::ROLE));
    assert!(!requires_prepared_workspace(factory_protocol::releases::AGENT_ROLE));
    for role in ["orchestrator", "orchestrator-question", "orchestrator-memory"] {
        assert!(!requires_prepared_workspace(role));
        assert!(!requires_synced_runner_receipt(role));
    }
    for role in ["", "implementer", "reviewer", MERGER_ROLE] {
        assert!(requires_prepared_workspace(role), "{role}: Factory execution retains workspace preparation");
    }
    let source = include_str!("../../../../../src/store/directs.rs");
    let admission = source.split("let turn = Turn { request_id: Some(body.request_id)").nth(1).unwrap()
        .split("event(tx, \"direct.prompted\"").next().unwrap();
    assert!(admission.contains("enqueue_turn(tx, &mut direct, turn)?"));
    assert!(!admission.contains("prepare_turn("));
    assert!(!admission.contains("save_direct_pending_turn("));
}
