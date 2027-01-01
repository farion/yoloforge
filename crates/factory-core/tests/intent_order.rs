use factory_core::{intent_order::*, ProjectId, Revision, SchedulerPolicy, TicketId};

#[test]
fn moves_preserve_membership_and_reject_started_or_missing_endpoints() {
    let a = TicketId::new();
    let b = TicketId::new();
    let c = TicketId::new();
    let current = [a, b, c];
    assert_eq!(moved(&current, c, Some(a)).unwrap(), [c, a, b]);
    assert_eq!(moved(&current, a, None).unwrap(), [b, c, a]);
    assert_eq!(current, [a, b, c]);
    // Both endpoints are rechecked against the current waiting set, not the
    // client's earlier drag-start snapshot.
    assert!(moved(&[a, b], c, Some(a)).is_none());
    assert!(moved(&[a, b], a, Some(c)).is_none());
    assert!(moved(&current, a, Some(a)).is_none());
}

#[test]
fn configured_order_survives_wire_roundtrip_and_old_policies_still_load() {
    let a = TicketId::new();
    let b = TicketId::new();
    let policy = SchedulerPolicy {
        project_id: ProjectId::new(),
        revision: Revision(4),
        enabled: true,
        runner_ids: vec![],
        max_parallel: 2,
        intent_order: vec![b, a],
    };
    let encoded = serde_json::to_string(&policy).unwrap();
    assert_eq!(
        serde_json::from_str::<SchedulerPolicy>(&encoded).unwrap(),
        policy
    );
    let mut legacy = serde_json::to_value(&policy).unwrap();
    legacy.as_object_mut().unwrap().remove("intent_order");
    let loaded: SchedulerPolicy = serde_json::from_value(legacy).unwrap();
    assert!(loaded.intent_order.is_empty());
    assert_eq!(position(&policy.intent_order, b), 0);
    assert_eq!(position(&policy.intent_order, a), 1);
    assert_eq!(position(&policy.intent_order, TicketId::new()), usize::MAX);
}
