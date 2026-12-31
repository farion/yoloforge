#[test]
fn stateless_unresolved_integrations_are_not_limited_to_one_agent_turn() {
    assert!(continuing_repair(Repair::Integration(1)));
    assert!(!continuing_repair(Repair::Intent(TicketId::new())));
    assert!(!continuing_repair(Repair::Release(RequestId::new())));
    let migration = include_str!("../../../../../postgres/current/agent_repairs.sql");
    assert!(!migration.contains("CREATE UNIQUE INDEX agent_repair_integration_once"));
    assert!(migration.contains("ON agent_repair_attempts(integration,command_id)"));
    let integration_index = migration
        .split_once("CREATE UNIQUE INDEX agent_repair_integration_command")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    assert!(!integration_index.contains("authorization_sequence"));
}
