#[test]
fn missing_settings_route_is_distinct_from_a_missing_intent() {
    let path = format!("/v1/tasks/{}/settings", TicketId::new());
    let failure = |status: u16, message: &str| factory_protocol::client::RequestFailure {
        error: ClientError::Http { status: status.try_into().unwrap(), code: Some(ErrorCode::NotFound), current_revision: None, detail: None },
        message: Some(message.into()),
    };
    let missing_route = failure(404, "Route not found");
    assert!(missing_intent_settings_route("GET", &path, &missing_route));
    assert!(!missing_intent_settings_route("GET", &path, &failure(404, "Requested aggregate not found")));
    assert!(!missing_intent_settings_route("GET", &path, &failure(503, "Route not found")));
    assert!(!missing_intent_settings_route("GET", "/v1/model-settings", &missing_route));
    assert!(!missing_intent_settings_route("POST", &path, &missing_route));
}
