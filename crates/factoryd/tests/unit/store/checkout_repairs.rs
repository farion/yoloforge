use super::*;

#[test]
fn stateless_checkout_repair_completion_is_fenced_to_the_report_that_started_it() {
    assert!(completed_same_failure(Some("succeeded"), Some(100), 100));
    assert!(!completed_same_failure(Some("succeeded"), None, 100));
    assert!(!completed_same_failure(Some("succeeded"), Some(100), 101));
    assert!(!completed_same_failure(Some("succeeded"), Some(101), 100));
    for state in [None, Some("pending"), Some("accepted"), Some("failed")] {
        assert!(!completed_same_failure(state, Some(100), 100));
    }
}

#[test]
fn stateless_checkout_repairs_are_relational_owner_runner_commands_not_factory_local_work() {
    let sql = include_str!("../../../postgres/current/checkout_repairs.sql");
    assert!(sql.contains("FOREIGN KEY(project_id,runner_id) REFERENCES project_runner_checkouts"));
    assert!(sql.contains("command_id text PRIMARY KEY REFERENCES commands(id)"));
    for forbidden in ["json", "payload", "error text", "path text"] {
        assert!(!sql.contains(forbidden));
    }
    let project = ProjectId::new();
    let runner = RunnerId::new();
    let (stream, workspace) = repair_target(project, runner, "trunk".into());
    assert_eq!(stream.runner_id, runner);
    assert_eq!(stream.project_id, project);
    assert!(stream.ticket_ids.is_empty());
    assert_eq!(workspace.project_id, project);
    assert_eq!(workspace.branch, wire::CHECKOUT_REPAIR_WORKSPACE);
    assert_eq!(workspace.base_branch, "trunk");
    assert!(workspace.target_git.is_none() && workspace.checkpoint.is_none());
    assert!(workspace.setup.is_none());
}
