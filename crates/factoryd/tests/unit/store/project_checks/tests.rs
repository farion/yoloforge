use super::*;
#[test]
fn stateless_failed_run_reports_unchecked_integration_without_claiming_another_check() {
    for state in ["failed", "script_error", "interrupted"] {
        for repair in [false, true] {
            for script_repair in [false, true] {
                assert_eq!(
                    run_next_action(state, false, true, repair, script_repair),
                    "integrated_without_retry"
                );
                assert_eq!(
                    run_next_action(state, true, true, repair, script_repair),
                    "rechecked"
                );
                assert_eq!(
                    run_next_action(state, true, false, repair, script_repair),
                    "rechecked"
                );
            }
        }
    }
    assert_eq!(
        run_next_action("interrupted", false, false, false, false),
        "automatic_repair"
    );
    assert_eq!(
        run_next_action("interrupted", false, false, true, false),
        "repair_product"
    );
    assert_eq!(
        run_next_action("succeeded", false, true, false, false),
        "validated"
    );
}
#[test]
fn stateless_runner_observations_do_not_schedule_proactive_maintenance() {
    let project = ProjectId::new();
    let scoped = cleanup_requests_sql(Some(project));
    assert_eq!(scoped,format!("DELETE FROM project_engineer_requests WHERE project_id='{project}' AND validation_run IS NULL AND release_id IS NULL"));
    assert_eq!(cleanup_requests_sql(None),"DELETE FROM project_engineer_requests WHERE TRUE AND validation_run IS NULL AND release_id IS NULL");
    let release = RequestId::new();
    let values = release_request(project, release, 42);
    assert!(matches!(&values[0], pg::Value::Text(value) if value == &project.to_string()));
    assert!(matches!(&values[1], pg::Value::Text(value) if value == &release.to_string()));
    assert!(matches!(values[2], pg::Value::Integer(42)));
}

#[test]
fn stateless_legacy_transport_errors_are_retried_without_relabeling_real_script_failures() {
    let log=b"\nValidation execution error: Runner validation lease could not be renewed; execution stopped\n";
    assert!(legacy_lease_interruption("script_error", Some(2), log));
    assert!(!legacy_lease_interruption("failed", Some(2), log));
    assert!(!legacy_lease_interruption("script_error", Some(1), log));
    assert!(!legacy_lease_interruption(
        "script_error",
        Some(2),
        b"compiler failed\n"
    ));
    let mut extended = log.to_vec();
    extended.extend_from_slice(b"project script failed\n");
    assert!(!legacy_lease_interruption(
        "script_error",
        Some(2),
        &extended
    ));
}
#[test]
fn stateless_intent_result_and_completed_repair_allow_integration_without_changing_the_result() {
    for state in [
        "queued",
        "running",
        "succeeded",
        "failed",
        "script_error",
        "interrupted",
    ] {
        assert_eq!(check_allows_integration(state, false), state == "succeeded");
        assert_eq!(
            check_allows_integration(state, true),
            matches!(
                state,
                "succeeded" | "failed" | "script_error" | "interrupted"
            )
        );
    }
    assert!(!check_allows_integration("missing", true));
}

#[test]
fn stateless_prestart_delivery_is_retried_but_started_and_legacy_runs_consume_the_budget() {
    assert!(interruption_requeues(true, None));
    for started in [Some(0), Some(42), Some(u64::MAX)] {
        assert!(!interruption_requeues(true, started));
        assert!(!interruption_requeues(false, started));
    }
    assert!(!interruption_requeues(false, None));
}
#[test]
fn stateless_proposal_without_a_validation_is_schedulable_but_active_and_failed_runs_are_not_repeated(
) {
    assert!(
        validation_required(true, false, None),
        "a repaired candidate needs its first validation"
    );
    for state in [
        "queued",
        "running",
        "succeeded",
        "failed",
        "script_error",
        "interrupted",
    ] {
        assert!(
            !validation_required(true, false, Some(state)),
            "must not reschedule {state}"
        );
    }
}

#[test]
fn stateless_validation_log_retries_are_idempotent_and_cannot_rewrite_output() {
    let mut log = Vec::new();
    let first = wire::Update {
        offset: 0,
        log: "prüfen\n".into(),
        ..Default::default()
    };
    assert!(append_output(&mut log, &first).unwrap());
    assert!(!append_output(&mut log, &first).unwrap());
    assert_eq!(String::from_utf8(log.clone()).unwrap(), "prüfen\n");
    let bad = wire::Update {
        log: "rewrite".into(),
        ..first.clone()
    };
    assert!(append_output(&mut log, &bad).is_err());
    let gap = wire::Update {
        offset: 100,
        ..first.clone()
    };
    assert!(append_output(&mut log, &gap).is_err());
    let next = wire::Update {
        offset: log.len() as u64,
        log: "ok\n".into(),
        ..Default::default()
    };
    assert!(append_output(&mut log, &next).unwrap());
    assert_eq!(String::from_utf8(log).unwrap(), "prüfen\nok\n");
}
#[test]
fn stateless_engineer_migration_preserves_existing_sessions_and_uses_typed_relations() {
    let sql = include_str!("../../../../postgres/current/validation.sql");
    assert!(sql.contains("REFERENCES project_integrations(sequence)"));
    assert!(sql.contains("WHERE state IN ('queued','running','succeeded')"));
    assert!(!sql.to_lowercase().contains("json"));
    assert!(!sql.contains("DROP TABLE"));
    assert!(!sql.contains("DELETE FROM release_agents"));
}
