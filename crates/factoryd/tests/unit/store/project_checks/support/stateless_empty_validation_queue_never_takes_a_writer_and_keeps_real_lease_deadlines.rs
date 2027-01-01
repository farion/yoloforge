#[test]
fn stateless_validation_prefers_fast_runner_without_stranding_a_candidate() {
    let queued = 10000;
    let due = queued + PREFERENCE_MS;
    assert_eq!(
        validation_ready(queued, queued, None, Some(4000), Some(4000)),
        (true, None)
    );
    assert_eq!(
        validation_ready(queued, queued, None, None, None),
        (true, None)
    );
    assert_eq!(
        validation_ready(queued, queued, None, Some(82000), Some(4000)),
        (false, Some(due))
    );
    assert_eq!(
        validation_ready(queued + 20, queued, Some(10100), None, Some(4000)),
        (false, Some(10100))
    );
    assert_eq!(
        validation_ready(due, queued, None, Some(82000), Some(4000)),
        (true, None)
    );
    assert_eq!(
        validation_ready(due, queued, None, None, Some(4000)),
        (true, None)
    );
}

#[test]
fn stateless_empty_validation_queue_never_takes_a_writer_and_keeps_real_lease_deadlines() {
    let result = claim_ready_check::<()>(false, Some(1234), || {
        panic!("An empty queue must not acquire a writer")
    })
    .unwrap();
    assert_eq!(result, (None, Some(1234)));
    assert_eq!(
        claim_ready_check(true, None, || Ok(Some(7))).unwrap(),
        (Some(7), None)
    );
    assert_eq!(
        claim_ready_check::<()>(true, Some(1234), || Ok(None)).unwrap(),
        (None, Some(1234))
    );
    assert!(matches!(
        claim_ready_check::<()>(true, None, || Err(StoreError::Internal)),
        Err(StoreError::Internal)
    ));
    let sql = check_readiness_sql();
    assert!(!sql.contains("FOR UPDATE"));
    assert!(sql.contains("project_integration_check_runs"));
    assert!(sql.contains("min(lease_until+1)"));
    let project = ProjectId::new();
    assert_eq!(
        expired_lease_scope(Some(project)),
        format!("i.project_id='{project}' AND v.lease_until<$1")
    );
    assert_eq!(expired_lease_scope(None), "TRUE AND v.lease_until<$1");
    assert!(!validation_required(true, false, Some("interrupted")));
    assert!(!validation_required(true, false, Some("queued")));
}
