#[test]
fn stateless_integrator_cleanup_retires_idle_current_sessions_and_protects_work() {
    assert!(DELETE_SCOPE.contains("$3='merger'"));
    for guard in [
        "current.state IN ('pending','accepted')",
        "i.status<>'integrated'",
        "c.state NOT IN ('succeeded','failed')",
        "session_prompt_queue",
        "questions",
        "ticket.requested_session=t.root",
        "a.direct_merge_prompt",
        "a.provider_id=$4",
    ] {
        assert!(DELETE_SCOPE.contains(guard), "missing protection: {guard}");
    }
    assert!(NEXT_DELETION.contains("NOT j.complete AND j.retry_after_ms<=$2"));
    assert!(SESSION_HEADS.contains("d.complete"));
}
