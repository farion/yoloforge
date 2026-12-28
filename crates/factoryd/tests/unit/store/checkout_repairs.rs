use super::*;

#[test]
fn stateless_checkout_repair_completion_is_fenced_to_the_report_that_started_it() {
    assert!(completed_same_failure(Some("succeeded"),Some(100),100));
    assert!(!completed_same_failure(Some("succeeded"),Some(100),101));
    assert!(!completed_same_failure(Some("succeeded"),Some(101),100));
    for state in [None,Some("pending"),Some("accepted"),Some("failed")] {
        assert!(!completed_same_failure(state,Some(100),100));
    }
}

#[test]
fn stateless_checkout_repairs_are_relational_owner_runner_commands_not_factory_local_work() {
    let sql=include_str!("../../../postgres/current/checkout_repairs.sql");
    assert!(sql.contains("FOREIGN KEY(project_id,runner_id) REFERENCES project_runner_checkouts"));
    assert!(sql.contains("command_id text PRIMARY KEY REFERENCES commands(id)"));
    for forbidden in ["json","payload","error text","path text"] { assert!(!sql.contains(forbidden)); }
    let source=include_str!("../../../src/store/checkout_repairs.rs");
    assert!(source.contains("FOR UPDATE OF t SKIP LOCKED"));
    assert!(source.contains("c.state IN ('pending','accepted')"));
    assert!(source.contains("runner_id:runner"));
    assert!(source.contains("CHECKOUT_REPAIR_WORKSPACE"));
    let enqueue=include_str!("../../../src/store/work/enqueue.rs");
    assert!(enqueue.contains("requires_prepared_workspace(role) && !checkout_repair"));
    let policy=include_str!("../../../src/store/agent_policy.rs");
    assert!(policy.contains("super::checkout_repairs::permitted(tx,command)"));
    let report=include_str!("../../../src/store/sync_targets.rs");
    assert!(report.contains("factory_background_enqueue('orchestration',$1)"));
    let work=include_str!("../../../src/store/work.rs");
    assert!(work.contains("&& !factory_protocol::project_sync::is_checkout_repair(&value)"));
}
