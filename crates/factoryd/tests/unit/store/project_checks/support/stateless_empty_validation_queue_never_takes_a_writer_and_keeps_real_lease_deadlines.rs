#[test]
fn stateless_empty_validation_queue_never_takes_a_writer_and_keeps_real_lease_deadlines() {
    let result=claim_ready_check::<()>(false,Some(1234),||panic!("An empty queue must not acquire a writer")).unwrap();
    assert_eq!(result,(None,Some(1234)));
    assert_eq!(claim_ready_check(true,None,||Ok(Some(7))).unwrap(),(Some(7),None));
    assert_eq!(claim_ready_check::<()>(true,Some(1234),||Ok(None)).unwrap(),(None,Some(1234)));
    assert!(matches!(claim_ready_check::<()>(true,None,||Err(StoreError::Internal)),Err(StoreError::Internal)));
    let sql=check_readiness_sql();
    assert!(!sql.contains("FOR UPDATE"));
    assert!(sql.contains("i.resolution_oid=v.commit_oid"));
    assert!(sql.contains("min(lease_until+1)"));
}
