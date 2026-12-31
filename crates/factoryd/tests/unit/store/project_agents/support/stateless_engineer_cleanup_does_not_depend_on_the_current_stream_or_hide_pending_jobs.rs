#[test]
fn stateless_engineer_cleanup_does_not_depend_on_the_current_stream_or_hide_pending_jobs() {
    assert!(
        !TURNS.contains("OR a.role='release-agent'"),
        "The retired Engineer is not an agent entry"
    );
    assert!(!TURNS.contains("d.stream_id=s.id"));
    assert!(DELETE_SCOPE.contains("d.state='open'"));
    assert!(DELETE_SCOPE.contains("direct_pending_turns p WHERE p.direct_id=d.id"));
    assert!(!DELETE_SCOPE.contains("project_engineer_release_requests"));
    assert!(DELETE_SCOPE.contains("$3='merger' OR EXISTS"));
    assert!(DELETE_SCOPE.contains("session_prompt_queue q WHERE q.command_id=c.id"));
    assert!(SESSION_HEADS.contains("d.root_id=turns.root AND d.complete"));
}
