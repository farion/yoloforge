#[test]
fn stateless_engineer_retirement_revokes_grants_and_queues_without_deleting_history() {
    let sql = include_str!("../../../../../postgres/161_retire_engineer.sql");
    for table in ["settings_value_consumers", "settings_value_run_grants",
        "session_prompt_queue", "direct_pending_turns"] {
        assert!(sql.contains(&format!("DELETE FROM {table}")));
    }
    for table in ["commands", "archive_messages", "projects", "project_releases", "directs"] {
        assert!(!sql.contains(&format!("DELETE FROM {table}")));
    }
    assert!(sql.contains("UPDATE directs SET state='archived' WHERE release_agent"));
    let retirement = include_str!("../../../../../src/store/retired_engineer.rs").split("#[test]").next().unwrap();
    assert!(retirement.contains("agent_policy::stop_with_reason"));
    let router = include_str!("../../../../../src/http_router.rs");
    for path in ["/engineer-runtime/{runner}/{command}", "/v1/projects/{id}/project-engineer",
        "/v1/projects/{id}/release-agent", "/v1/projects/{id}/agents/engineer/reset"] {
        assert!(!router.contains(&format!(".route(\"{path}\"")));
    }
    assert!(!factory_protocol::settings_values::AGENTS.contains(&"release-agent"));
}
