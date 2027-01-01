#[test]
fn stateless_main_receipt_completes_the_intent_without_device_confirmation_or_matching_check_commit(
) {
    use factory_protocol::project_sync::{Integration, IntegrationStatus};
    let checked = "a".repeat(40);
    let published = "b".repeat(40);
    let mut row: Integration = serde_json::from_value(serde_json::json!({
        "sequence": 42,
        "source": format!("intent/{}",CommandId::new()),
        "oid": checked,
        "status": "proposed",
        "base": "c".repeat(40),
        "resolution": published
    }))
    .unwrap();
    assert_ne!(row.oid, row.resolution.as_ref().unwrap().as_str());
    assert_ne!(integration_state(&row), TicketState::TargetMainConfirmed);
    row.target_confirmed = true;
    assert_ne!(integration_state(&row), TicketState::TargetMainConfirmed);
    row.target_confirmed = false;
    row.status = IntegrationStatus::Integrated;
    row.result = row.resolution.take();
    assert_eq!(integration_state(&row), TicketState::TargetMainConfirmed);
}
