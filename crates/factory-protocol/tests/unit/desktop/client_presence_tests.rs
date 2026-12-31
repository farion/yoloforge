use super::*;

#[test]
fn operating_system_is_backward_compatible_and_round_trips() {
    let mut client: ClientPresence = serde_json::from_value(serde_json::json!({
        "id": "desktop:test", "name": "Desktop", "device_id": null, "observed_unix_ms": 1
    }))
    .unwrap();
    assert!(client.operating_system.is_none());
    assert!(serde_json::to_value(&client)
        .unwrap()
        .get("operating_system")
        .is_none());
    client.operating_system = Some("Windows".into());
    let decoded: ClientPresence =
        serde_json::from_value(serde_json::to_value(client).unwrap()).unwrap();
    assert_eq!(decoded.operating_system.as_deref(), Some("Windows"));
}
