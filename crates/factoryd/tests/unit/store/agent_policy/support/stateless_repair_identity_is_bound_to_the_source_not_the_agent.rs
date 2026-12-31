#[test]
fn stateless_repair_identity_is_bound_to_the_source_not_the_agent() {
    let ticket = TicketId::new();
    let cause = Repair::Intent(ticket);
    let reloaded = Repair::Intent(ticket.to_string().parse().unwrap());
    assert_eq!(cause.aggregate(), reloaded.aggregate());
    assert_eq!(cause.columns(), reloaded.columns());
    assert_ne!(
        cause.aggregate(),
        Repair::Intent(TicketId::new()).aggregate()
    );
    assert_ne!(
        Repair::Integration(1).aggregate(),
        Repair::Integration(2).aggregate()
    );
    let migration = include_str!("../../../../../postgres/current/agent_repairs.sql");
    for source in ["ticket_id", "release_id"] {
        assert!(migration.contains(&format!("({source},COALESCE(authorization_sequence,0))")));
    }
    assert!(!migration.contains("DELETE FROM"));
}
