use super::*;
#[test]
fn stateless_typed_waits_remain_pending_and_real_errors_remain_blocked() {
    assert_eq!(delivery_state(false,true),"pending");
    assert_eq!(delivery_state(false,false),"blocked");
    assert_eq!(delivery_state(true,false),"confirmed");
    let source=include_str!("../../../../src/store/project_integrations.rs");
    assert!(!source.contains("integration_main_deliveries"));
    assert!(!source.contains("project_main_targets"));
}

#[test]
fn stateless_personal_copies_never_create_runner_completion_work_or_implicit_submissions() {
    let source=include_str!("../../../../src/store/main_delivery.rs");
    let tick=source.rsplit("pub fn main_delivery_tick").next().unwrap()
        .split("pub(crate) fn next_main_delivery").next().unwrap();
    assert!(!tick.contains("INSERT"));
    let claim=source.rsplit("pub(crate) fn next_main_delivery").next().unwrap()
        .split("pub(crate) fn finish_main_delivery").next().unwrap();
    assert!(claim.contains("Ok(None)"));
    let offer=source.rsplit("pub(crate) fn offer_main_delivery").next().unwrap()
        .split("#[cfg(test)]").next().unwrap();
    assert!(!offer.contains("import_integration("));
    assert!(!offer.contains("queue_integration("));
}
#[test]
fn stateless_main_completion_requires_durable_destination_identity_not_cache_readiness() {
    for field in ["mt.revision=md.target_revision","mt.runner_id=md.runner_id",
        "mt.path=md.path","mt.branch=md.branch","mp.base_branch=md.branch",
        "md.required_oid=i.result_oid","md.state='confirmed'"] {
        assert!(CONFIRMED_SQL.contains(field),"{field}");
    }
    assert!(!CONFIRMED_SQL.contains("project_sync_ready"));
    let schema=include_str!("../../../../postgres/084_target_main_delivery.sql");
    for forbidden in ["json","payload","CREATE VIEW","CREATE TRIGGER"] {assert!(!schema.contains(forbidden));}
    assert!(schema.contains("UNIQUE(integration_sequence,target_revision)"));
    assert!(schema.contains("tickets_legacy_factory_completion"));
    assert!(WORK.contains("d.runner_id=$1"));
}

#[test]
fn stateless_missing_target_and_delivery_failures_always_explain_a_recovery_action() {
    assert!(blocker(None).contains("festlegen"));
    assert!(blocker(Some(("runner".into(),"/main".into(),false,None))).contains("erneut speichern"));
    assert!(blocker(Some(("runner".into(),"/main".into(),true,None))).contains("automatisch"));
    assert!(blocker(Some(("runner".into(),"/main".into(),true,Some("Lokale Änderungen sichern".into()))))
        .contains("Lokale Änderungen sichern"));
}
