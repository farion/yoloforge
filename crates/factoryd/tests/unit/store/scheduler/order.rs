use super::*;

#[test]
fn stateless_concurrent_moves_use_current_policy_revision_and_waiting_membership() {
    let a = TicketId::new();
    let b = TicketId::new();
    let c = TicketId::new();
    let policy = SchedulerPolicy {
        project_id: ProjectId::new(),
        revision: Revision(8),
        enabled: true,
        runner_ids: vec![RunnerId::new()],
        max_parallel: 2,
        intent_order: vec![a, b, c],
    };
    let first = MoveQueuedIntent {
        request_id: RequestId::new(),
        expected_revision: policy.revision,
        intent: c,
        before: Some(a),
    };
    let changed = apply_move(policy.clone(), &first, &[a, b, c]).unwrap();
    assert_eq!(changed.intent_order, [c, a, b]);
    assert_eq!(changed.revision, Revision(9));
    assert_eq!(changed.enabled, policy.enabled);
    assert_eq!(changed.runner_ids, policy.runner_ids);
    assert_eq!(changed.max_parallel, policy.max_parallel);
    assert!(matches!(
        apply_move(changed.clone(), &first, &[c, a, b]),
        Err(StoreError::RevisionConflict(Revision(9)))
    ));
    // c started after drag-start; no fallback to another card or interruption.
    assert!(matches!(
        apply_move(policy.clone(), &first, &[a, b]),
        Err(StoreError::WorkConflict)
    ));
    let target_started = MoveQueuedIntent {
        intent: b,
        before: Some(c),
        ..first
    };
    assert!(matches!(
        apply_move(policy, &target_started, &[a, b]),
        Err(StoreError::WorkConflict)
    ));
    let restored: SchedulerPolicy =
        serde_json::from_slice(&serde_json::to_vec(&changed).unwrap()).unwrap();
    assert_eq!(restored, changed);
}
