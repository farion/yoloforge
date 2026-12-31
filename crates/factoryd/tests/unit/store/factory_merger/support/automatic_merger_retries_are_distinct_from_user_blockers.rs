#[test]
fn automatic_merger_retries_are_distinct_from_user_blockers() {
    for code in [
        "opencode_unavailable",
        "prompt_unconfirmed",
        "workspace_failed",
        "archive_failed",
        "busy",
        "execution_idle",
        "agent_failed",
        "internal_failure",
    ] {
        assert!(!blocker_requires_input(code), "{code}");
    }
    for code in [
        "git_failed",
        "model_missing",
        "claude_agent_unconfigured",
        "unknown",
    ] {
        assert!(blocker_requires_input(code), "{code}");
    }
}
