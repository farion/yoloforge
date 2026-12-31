#[test]
fn rollout_provider_errors_are_recoverable_but_model_and_auth_errors_are_not() {
    assert!(transient_provider_failure(&serde_json::json!({"error":{
        "type":"provider.internal","status":503,"message":"Factory model access not ready"}})));
    for text in [
        "Provider request failed with HTTP 404: 404 page not found",
        "Provider request failed with HTTP 503: unavailable",
    ] {
        assert!(transient_provider_failure(
            &serde_json::json!({"error":{"message":text}})
        ));
    }
    for text in [
        "Provider request failed with HTTP 404: model not found",
        "Provider request failed with HTTP 401: unauthorized",
        "Tool returned HTTP 503: unavailable",
    ] {
        assert!(!transient_provider_failure(
            &serde_json::json!({"error":{"message":text}})
        ));
    }
}
