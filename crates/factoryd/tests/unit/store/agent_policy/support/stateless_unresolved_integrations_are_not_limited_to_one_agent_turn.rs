#[test]
fn stateless_unresolved_integrations_are_not_limited_to_one_agent_turn() {
    assert!(continuing_repair(Repair::Integration(1)));
    assert!(!continuing_repair(Repair::Intent(TicketId::new())));
    assert!(!continuing_repair(Repair::Release(RequestId::new())));
    let migration=include_str!("../../../../../postgres/152_automatic_integration_recovery.sql");
    assert!(migration.contains("DROP INDEX agent_repair_integration_once"));
    assert!(migration.contains("ON agent_repair_attempts(integration,command_id)"));
    for other_budget in ["agent_repair_intent_once","agent_repair_release_once"] {
        assert!(!migration.contains(other_budget));
    }
}
