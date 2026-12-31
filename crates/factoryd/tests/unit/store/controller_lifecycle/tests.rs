use super::*;

#[test]
fn stateless_offline_failover_only_retires_automatic_read_only_evaluations() {
    for guard in [
        "a.read_only",
        "NOT a.discussion",
        "NOT a.manual_turn",
        "a.review_of IS NULL",
        "contact.seen_ms<$1",
        "live.seen_ms>=$1",
        "c.ownership_epoch=s.ownership_epoch",
        "t.execution_command=c.id",
        "st.stream_id=s.id",
        "FOR UPDATE OF c,s",
    ] {
        assert!(OFFLINE_EVALUATIONS.contains(guard), "{guard}");
    }
    for role in ["'release-agent'", "'merger'", "'reviewer'", "'direct'"] {
        assert!(!OFFLINE_EVALUATIONS.contains(role), "{role}");
    }
}

#[test]
fn stateless_retirement_is_limited_to_replaced_unadmitted_automatic_orchestrators() {
    for guard in [
        "current_controller.stream_id<>s.id",
        "a.role='orchestrator'",
        "a.read_only",
        "NOT a.discussion",
        "NOT a.manual_turn",
        "a.review_of IS NULL",
        "recovery.action='wait_for_prompt_receipt'",
        "runtime_bindings",
        "validation_controllers",
        "c.ownership_epoch=s.ownership_epoch",
        "stream_tickets",
        "task_routing",
        "task_title_runs",
        "NOT r.resolved",
        "factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')",
        "LIMIT 32",
    ] {
        assert!(OBSOLETE_ORCHESTRATORS.contains(guard), "{guard}");
    }
    for forbidden in [
        "summary_utf8",
        "routing_note",
        "created_ms<",
        "json",
        "SELECT *",
    ] {
        assert!(!OBSOLETE_ORCHESTRATORS.contains(forbidden), "{forbidden}");
    }
}
