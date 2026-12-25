use super::*;
#[test]
fn stateless_runner_observations_do_not_schedule_proactive_maintenance() {
    let listener=include_str!("../../../../src/releases.rs")
        .split("async fn dispatch_engineer_release").next().unwrap();
    assert!(!listener.contains("integrator_observe"));
    assert!(!listener.contains("project_merger::enqueue"));
    // include_str! preserves checkout line endings, including Windows CRLF.
    let source=include_str!("../../../../src/store/project_checks.rs").replace("\r\n","\n");
    assert!(!source.contains("fn integrator_observe"));
    assert!(!source.contains("SETUP_AUTOMATION"));
    assert!(source.contains("DELETE FROM project_engineer_requests"));
    assert!(source.contains("AND validation_run IS NULL AND release_id IS NULL"));
    assert!(source.contains("project_scope(project,\"project_id\")"));
    assert!(source.contains("request_source(db,project,None,None,Some(release))"));
}

#[test]
fn stateless_legacy_transport_errors_are_retried_without_relabeling_real_script_failures() {
    let log=b"\nValidation execution error: Runner validation lease could not be renewed; execution stopped\n";
    assert!(legacy_lease_interruption("script_error",Some(2),log));
    assert!(!legacy_lease_interruption("failed",Some(2),log));
    assert!(!legacy_lease_interruption("script_error",Some(1),log));
    assert!(!legacy_lease_interruption("script_error",Some(2),b"compiler failed\n"));
    let mut extended=log.to_vec();extended.extend_from_slice(b"project script failed\n");
    assert!(!legacy_lease_interruption("script_error",Some(2),&extended));
}
#[test]
fn stateless_candidate_validation_reuse_requires_exact_commit_same_project_and_latest_result() {
    assert!(CANDIDATE_SUCCEEDED.contains("checked.project_id=candidate.project_id"));
    assert!(CANDIDATE_SUCCEEDED.contains("candidate.sequence=$1 AND v.commit_oid=$2"));
    assert!(CANDIDATE_SUCCEEDED.contains("v.state='succeeded'"));
    assert!(CANDIDATE_SUCCEEDED.contains("v.state IN ('succeeded','failed','script_error')"));
    assert!(CANDIDATE_SUCCEEDED.contains("ORDER BY v.sequence DESC LIMIT 1"));
    assert!(!CANDIDATE_SUCCEEDED.contains("log_utf8"));
}
#[test]
fn stateless_proposal_without_a_validation_is_schedulable_but_active_and_failed_runs_are_not_repeated() {
    assert!(validation_required(true,false,None),"a repaired candidate needs its first validation");
    assert!(validation_required(true,false,Some("interrupted")));
    for state in ["queued","running","succeeded","failed","script_error"] {
        assert!(!validation_required(true,false,Some(state)),"must not reschedule {state}");
    }
    assert!(CANDIDATE_NEEDS_VALIDATION.contains("checked.project_id=candidate.project_id"));
    assert!(CANDIDATE_NEEDS_VALIDATION.contains("candidate.sequence=$1 AND v.commit_oid=$2"));
    assert!(CANDIDATE_NEEDS_VALIDATION.contains("ORDER BY v.sequence DESC LIMIT 1),true)"));
    assert!(CANDIDATE_NEEDS_VALIDATION.contains("v.state='interrupted'"));
    assert!(!CANDIDATE_NEEDS_VALIDATION.contains("AND v.state"),
        "queued and running checks must participate in the latest-state selection");
}

#[test]
fn stateless_validation_log_retries_are_idempotent_and_cannot_rewrite_output() {
    let mut log=Vec::new();
    let first=wire::Update {offset:0,log:"prüfen\n".into(),..Default::default()};
    assert!(append_output(&mut log,&first).unwrap());
    assert!(!append_output(&mut log,&first).unwrap());
    assert_eq!(String::from_utf8(log.clone()).unwrap(),"prüfen\n");
    let bad=wire::Update{log:"rewrite".into(),..first.clone()};
    assert!(append_output(&mut log,&bad).is_err());
    let gap=wire::Update{offset:100,..first.clone()};
    assert!(append_output(&mut log,&gap).is_err());
    let next=wire::Update{offset:log.len() as u64,log:"ok\n".into(),..Default::default()};
    assert!(append_output(&mut log,&next).unwrap());
    assert_eq!(String::from_utf8(log).unwrap(),"prüfen\nok\n");
}
#[test]
fn stateless_engineer_migration_preserves_existing_sessions_and_uses_typed_relations() {
    let sql=include_str!("../../../../postgres/100_project_engineer.sql");
    assert!(sql.contains("REFERENCES project_integrations(sequence)"));
    assert!(sql.contains("WHERE state IN ('queued','running','succeeded')"));
    assert!(!sql.to_lowercase().contains("json"));
    assert!(!sql.contains("DROP TABLE"));
    assert!(!sql.contains("DELETE FROM release_agents"));
}
