#[test]
fn claude_agent_login_problem_reports_only_unauthenticated_references() {
    let missing = serde_json::json!({"data":[{"id":"claude-agent","connections":[{"id":"c",
        "status":{"status":"needs_auth","message":"Claude Code is not logged in."}}]}]});
    assert_eq!(
        claude_agent_login_problem(&missing).unwrap().as_deref(),
        Some("Claude Code is not logged in.")
    );
    let healthy = serde_json::json!({"data":[{"id":"claude-agent","connections":[{"id":"c","status":{"status":"connected"}}]}]});
    assert_eq!(claude_agent_login_problem(&healthy).unwrap(), None);
    let ready = serde_json::json!({"data":[{"id":"claude-agent","connections":[{"id":"c"}]},
        {"id":"openai","connections":[{"id":"o","status":{"status":"needs_auth","message":"x"}}]}]});
    assert_eq!(claude_agent_login_problem(&ready).unwrap(), None);
    assert!(claude_agent_login_problem(&serde_json::json!({})).is_err());
}
