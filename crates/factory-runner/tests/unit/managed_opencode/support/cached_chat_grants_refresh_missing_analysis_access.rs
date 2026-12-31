#[test]
fn cached_chat_grants_refresh_missing_analysis_access() {
    let grant =
        serde_json::json!({"command":"command","registration":"registration","analysis":false});
    assert!(!cached_values_grant_matches(
        &grant,
        "command",
        "registration",
        true
    ));
    assert!(cached_values_grant_matches(
        &grant,
        "command",
        "registration",
        false
    ));
    let mut grant = grant;
    grant["analysis"] = serde_json::json!(true);
    assert!(!cached_values_grant_matches(
        &grant,
        "command",
        "registration",
        true
    ));
    grant["token"] = serde_json::json!("scoped-token");
    grant["endpoint"] = serde_json::json!("https://factory.example/values-runtime/runner/command");
    assert!(cached_values_grant_matches(
        &grant,
        "command",
        "registration",
        true
    ));
    assert!(!cached_values_grant_matches(
        &grant,
        "command",
        "other-registration",
        true
    ));
}
