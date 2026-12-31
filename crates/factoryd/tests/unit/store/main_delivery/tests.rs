use super::*;
#[test]
fn stateless_typed_waits_remain_pending_and_real_errors_remain_blocked() {
    assert_eq!(delivery_state(false, true), "pending");
    assert_eq!(delivery_state(false, false), "blocked");
    assert_eq!(delivery_state(true, false), "confirmed");
    assert_eq!(delivery_state(true, true), "confirmed");
}

#[test]
fn stateless_personal_copies_never_create_runner_completion_work_or_implicit_submissions() {
    let runner = RunnerId::new();
    assert!(Store::next_main_delivery(runner).unwrap().is_none());
    assert!(matches!(
        Store::offer_main_delivery(runner, RequestId::new(), RequestId::new(), &"a".repeat(40)),
        Err(StoreError::Invalid(_))
    ));
    assert!(Store::next_main_delivery(runner).unwrap().is_none());
}
#[test]
fn stateless_main_completion_requires_durable_destination_identity_not_cache_readiness() {
    for field in [
        "mt.revision=md.target_revision",
        "mt.runner_id=md.runner_id",
        "mt.path=md.path",
        "mt.branch=md.branch",
        "mp.base_branch=md.branch",
        "md.required_oid=i.result_oid",
        "md.state='confirmed'",
    ] {
        assert!(CONFIRMED_SQL.contains(field), "{field}");
    }
    assert!(!CONFIRMED_SQL.contains("project_sync_ready"));
    let schema = include_str!("../../../../postgres/current/main_targets.sql");
    for forbidden in ["json", "payload", "CREATE VIEW", "CREATE TRIGGER"] {
        assert!(!schema.contains(forbidden));
    }
    assert!(schema.contains("UNIQUE(integration_sequence,target_revision)"));
    assert!(!schema.contains("UPDATE tickets"));
    assert!(WORK.contains("d.runner_id=$1"));
}

#[test]
fn stateless_missing_target_and_delivery_failures_always_explain_a_recovery_action() {
    assert!(blocker(None).contains("festlegen"));
    assert!(
        blocker(Some(("runner".into(), "/main".into(), false, None))).contains("erneut speichern")
    );
    assert!(blocker(Some(("runner".into(), "/main".into(), true, None))).contains("automatisch"));
    assert!(blocker(Some((
        "runner".into(),
        "/main".into(),
        true,
        Some("Lokale Änderungen sichern".into())
    )))
    .contains("Lokale Änderungen sichern"));
}
