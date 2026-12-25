use super::*;

#[test]
fn stateless_server_logs_only_accept_bounded_log_query_fields() {
    let tool: Tool = serde_json::from_value(serde_json::json!({
        "action":"server_logs", "lines":20, "since_ms":1, "until_ms":2, "cursor":"boot:0"
    })).unwrap();
    assert!(matches!(tool, Tool::ServerLogs {lines:Some(20),..}));
    for field in ["project", "runner", "path", "command", "token"] {
        assert!(serde_json::from_value::<Tool>(serde_json::json!({
            "action":"server_logs", field:"not-allowed"
        })).is_err());
    }
    assert!(serde_json::from_value::<Tool>(serde_json::json!({"action":"server_logs"})).is_ok());
}
