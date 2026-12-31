#[test]
fn stateless_direct_queue_wait_reports_the_actual_gate_not_idle() {
    use DirectQueueWait::*;
    assert_eq!(queue_wait(false, true, true, true, None), Some(Publication));
    assert_eq!(
        queue_wait(false, false, true, true, None),
        Some(Publication)
    );
    assert_eq!(queue_wait(true, true, true, true, None), Some(Paused));
    assert_eq!(queue_wait(false, true, false, true, None), Some(Admission));
    assert_eq!(
        queue_wait(false, true, false, true, Some("MCP unavailable".into())),
        Some(Retry("MCP unavailable".into()))
    );
    assert_eq!(
        queue_wait(false, true, true, true, Some("Git fetch failed".into())),
        Some(Retry("Git fetch failed".into()))
    );
    assert_eq!(
        queue_wait(false, true, false, false, None),
        Some(CurrentTurn)
    );
    assert_eq!(
        queue_wait(
            false,
            false,
            false,
            false,
            Some("Git capture failed".into())
        ),
        Some(Retry("Git capture failed".into()))
    );
    assert_eq!(
        queue_wait(false, false, false, true, Some("old error".into())),
        None
    );
}
