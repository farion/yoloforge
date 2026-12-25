#[test]
fn stateless_engineer_session_reset_preserves_history_and_has_no_publication_gate() {
    let reset=include_str!("../../../../../src/store/retired_engineer.rs").split("#[test]").next().unwrap();
    assert!(reset.contains("phase: AgentPhase::Interrupted"));
    assert!(reset.contains("work::save_command"));
    for forbidden in ["archive_messages","project_releases","project_integrations","fs::remove","project_agent_session_deletions"] {
        assert!(!reset.contains(forbidden),"{forbidden}");
    }
}
