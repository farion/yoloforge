#[test]
fn stateless_claude_access_accepts_pending_or_runner_backed_provider_but_not_manual_models() {
    let runner = RunnerId::new();
    let body = serde_json::json!({"name":"Arbeit","runner_id":runner});
    assert_eq!(
        serde_json::from_value::<Save>(body.clone())
            .unwrap()
            .runner_id,
        Some(runner)
    );
    assert!(
        serde_json::from_value::<Save>(serde_json::json!({"name":"Arbeit"}))
            .unwrap()
            .runner_id
            .is_none()
    );
    assert!(
        serde_json::from_value::<Save>(serde_json::json!({"name":"Arbeit","runner_id":null}))
            .unwrap()
            .runner_id
            .is_none()
    );
    let mut invalid = body;
    invalid["models"] = serde_json::json!(["opus"]);
    assert!(serde_json::from_value::<Save>(invalid).is_err());
}
