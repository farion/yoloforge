use super::*;

#[test]
fn stateless_intent_validation_and_repair_never_count_as_sync_work() {
    let mut state = wire::State::default();
    for (working, blocked) in [(true, false), (false, true), (true, true)] {
        add_sync_integration_activity(
            &mut state,
            true,
            wire::IntegrationActivity {
                waiting: 1,
                working,
                blocked,
                ..Default::default()
            },
        );
        assert!(state.integration.is_empty());
    }
    add_sync_integration_activity(
        &mut state,
        false,
        wire::IntegrationActivity {
            waiting: 2,
            working: true,
            blocked: false,
            ..Default::default()
        },
    );
    assert_eq!(state.integration.waiting, 2);
    assert!(state.integration.working);
    assert!(!state.integration.blocked);
    assert!(state.integration.check.is_none());
}

#[test]
fn stateless_general_integrator_jobs_and_prompts_do_not_change_git_sync() {
    let mut state = wire::State {
        head: Some("a".repeat(40)),
        ..Default::default()
    };
    for (working, blocked) in [(true, false), (false, false), (false, true), (true, true)] {
        add_integrator_activity(&mut state, 1, working, blocked);
        assert!(state.integration.is_empty());
    }
    assert_eq!(state.integrator.waiting, 4);
    assert!(state.integrator.working && state.integrator.blocked);
    // A candidate is still pending even when all visible commits match.
    state.integration = wire::IntegrationActivity {
        waiting: 1,
        ..Default::default()
    };
    add_integrator_activity(&mut state, 1, true, false);
    assert_eq!(state.integration.waiting, 1);
    assert!(!state.integration.working);
    state.integration.working = true;
    state.integration.blocked = true;
    add_integrator_activity(&mut state, 1, false, false);
    assert!(state.integration.working && state.integration.blocked);
}

#[test]
fn stateless_project_sync_primary_schema_has_only_domain_specific_columns() {
    let schema = include_str!("../../../../postgres/current/project_sync.sql");
    for forbidden in ["json", "payload", "CREATE VIEW", "CREATE TRIGGER"] {
        assert!(!schema.contains(forbidden));
    }
    assert!(schema.contains("PRIMARY KEY(project_id,source_key)"));
    assert!(schema.contains("PRIMARY KEY(project_id,runner_key)"));
    assert!(schema.contains("PRIMARY KEY(project_id,position)"));
    assert!(schema.contains("observed_oid IS NOT NULL OR replaced_oid IS NOT NULL"));
    assert!(schema.contains("blocked_reason IS NOT NULL OR repair_request IS NOT NULL"));
}

#[test]
fn stateless_local_activity_uses_desktop_transport_membership_and_independent_runner_leases() {
    let (desktop, runner) = LOCAL_ACTIVITY.split_once("UNION ALL").unwrap();
    assert!(desktop.contains("desktop_id=ANY($2::text[])"));
    assert!(!desktop.contains("seen_ms"));
    assert!(runner.contains("JOIN automatic_runner_contacts r ON r.runner_id=t.runner_id"));
    assert!(runner.contains("r.seen_ms >= $3"));
    assert!(runner.contains("t.project_id=ANY($1::text[])"));
    assert!(desktop.contains("t.commit_oid IS DISTINCT FROM s.head"));
    let args = activity_values(vec!["p".into()], vec!["online".into()], 3);
    for (argument, expected) in [(&args[0], "p"), (&args[1], "online")] {
        assert!(
            matches!(argument,pg::Value::Array(values) if matches!(values.as_slice(),[pg::Value::Text(value)] if value==expected))
        );
    }
    assert!(matches!(args[2], pg::Value::Integer(0)));
    let args = activity_values(vec![], vec![], factory_core::RUNNER_LEASE_MS + 42);
    assert!(matches!(args[2], pg::Value::Integer(42)));
    assert!(matches!(&args[1],pg::Value::Array(items) if items.is_empty()));
}
