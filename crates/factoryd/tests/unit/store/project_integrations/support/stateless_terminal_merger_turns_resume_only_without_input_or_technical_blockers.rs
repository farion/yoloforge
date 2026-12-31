#[test]
fn stateless_terminal_merger_turns_resume_only_without_input_or_technical_blockers() {
    for state in ["succeeded", "failed"] {
        assert!(automatic_merger_retry(state, None, false, false));
        assert!(automatic_merger_retry(
            state,
            Some("agent_failed"),
            false,
            false
        ));
        assert!(!automatic_merger_retry(state, None, true, false));
        assert!(!automatic_merger_retry(state, None, false, true));
        for blocker in [
            "git_failed",
            "model_missing",
            "claude_agent_unconfigured",
            "unknown",
        ] {
            assert!(
                !automatic_merger_retry(state, Some(blocker), false, false),
                "{blocker}"
            );
        }
    }
    for state in ["pending", "accepted"] {
        assert!(!automatic_merger_retry(state, None, false, false));
    }
}
