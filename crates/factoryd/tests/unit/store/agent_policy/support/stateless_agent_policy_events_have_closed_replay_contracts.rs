#[test]
fn stateless_agent_policy_events_have_closed_replay_contracts() {
    let check = super::structured_storage::event_replay::check_original;
    for (kind, payload) in [
        ("agent.repair_authorized", serde_json::Value::Null),
        ("agent.user_requested", serde_json::Value::Null),
        (
            "agent.policy_stopped",
            serde_json::json!("Auftragsbezogener Auslöser fehlt"),
        ),
        (
            "validation.retry_exhausted",
            serde_json::json!({
                "source_command_id":CommandId::new(),"command_id":CommandId::new(),
            }),
        ),
    ] {
        let id = CommandId::new().to_string();
        assert!(check(Some((kind, &id)), &id, &payload).is_ok(), "{kind}");
    }
}
