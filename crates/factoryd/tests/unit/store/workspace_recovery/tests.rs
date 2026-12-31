use super::*;

#[test]
fn stateless_time_alone_does_not_authorize_another_model_diagnosis() {
    // Model work needs a changed causal input (agent_policy), unlike the
    // idempotent infrastructure retry tested below. Polling/time is no cause.
    for outcome in [
        "escalated: connection refused",
        "discarded: intent changed",
        "pending",
        "repair",
        "awaiting clarification",
    ] {
        for now in [59_999, 60_000, 120_000] {
            assert!(!reevaluate_recovery(
                TicketState::RecoveryQueued,
                outcome,
                now,
                0
            ));
        }
    }
    assert!(!reevaluate_recovery(
        TicketState::Cancelled,
        "escalated: connection refused",
        120_000,
        0
    ));
    assert!(!reevaluate_recovery(
        TicketState::RecoveryNeedsReply,
        "awaiting clarification",
        120_000,
        0
    ));
}

#[test]
fn stateless_workspace_retry_waits_for_runner_health_and_backoff() {
    assert!(!workspace_retry_due(60_001, 1, false));
    assert!(!workspace_retry_due(60_000, 1, true));
    assert!(workspace_retry_due(60_001, 1, true));
    assert!(!workspace_retry_due(1, 60_001, true));
}
