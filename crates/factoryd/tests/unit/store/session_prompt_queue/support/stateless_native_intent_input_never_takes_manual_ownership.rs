#[test]
fn stateless_native_intent_input_never_takes_manual_ownership() {
    for state in [CommandState::Pending, CommandState::Accepted] {
        let open = native_inbox_open(state, Some(AgentPhase::Running), true, false);
        let delivery = logic::effective_delivery(PromptDelivery::Queue, true);
        assert_eq!(
            prompt_admission(open, false, delivery),
            PromptAdmission::Native
        );
        let sealed = native_inbox_open(state, Some(AgentPhase::Running), true, true);
        assert_eq!(
            prompt_admission(sealed, false, delivery),
            PromptAdmission::Other
        );
    }
    let directions = QUEUED_DIRECTIONS;
    assert!(directions.contains("q.deferred_direct_id IS NULL"));
    assert!(directions.contains("d.requested='cancel' AND d.actual<>'delivered'"));
    assert!(directions.ends_with("ORDER BY q.sequence"));
    assert!(!directions.contains("LIMIT"));
}
