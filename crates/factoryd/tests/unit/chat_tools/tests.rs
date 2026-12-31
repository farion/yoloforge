use super::*;

#[test]
fn stateless_server_logs_only_accept_bounded_log_query_fields() {
    let tool: Tool = serde_json::from_value(serde_json::json!({
        "action":"server_logs", "lines":20, "since_ms":1, "until_ms":2, "cursor":"boot:0"
    }))
    .unwrap();
    assert!(matches!(
        tool,
        Tool::ServerLogs {
            lines: Some(20),
            ..
        }
    ));
    for field in ["project", "runner", "path", "command", "token"] {
        assert!(serde_json::from_value::<Tool>(serde_json::json!({
            "action":"server_logs", field:"not-allowed"
        }))
        .is_err());
    }
    assert!(serde_json::from_value::<Tool>(serde_json::json!({"action":"server_logs"})).is_ok());
}

#[tokio::test]
async fn stateless_chat_analysis_authentication_is_independent_of_runner_transport_availability() {
    let (mut registry, input, registration) = crate::runner_registry_tests::fixture();
    let runner = input.id;
    registry.entries.get_mut(&runner).unwrap().seen = Instant::now() - UNREACHABLE_AFTER;
    assert_eq!(
        registry.entries[&runner].connection(),
        ConnectionState::Unreachable
    );
    let registry = Arc::new(RwLock::new(registry));
    assert_eq!(
        analysis_registration(&registry, runner).await,
        Some(registration)
    );
    let heartbeat = registry.clone();
    let denied = db_read::<ProjectId>(move || {
        assert!(heartbeat.try_write().is_ok());
        Err(StoreError::Forbidden("Expired Chat grant"))
    })
    .await
    .unwrap_err();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        analysis_registration(&registry, RunnerId::new()).await,
        None
    );
    registry
        .try_write()
        .unwrap()
        .entries
        .get_mut(&runner)
        .unwrap()
        .departed = true;
    assert_eq!(analysis_registration(&registry, runner).await, None);
}
