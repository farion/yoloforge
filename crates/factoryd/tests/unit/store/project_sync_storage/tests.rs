use super::*;

#[test]
fn stateless_general_integrator_jobs_and_prompts_do_not_change_git_sync() {
    let mut state=wire::State {head:Some("a".repeat(40)),..Default::default()};
    for (working,blocked) in [(true,false),(false,false),(false,true),(true,true)] {
        add_integrator_activity(&mut state,1,working,blocked);
        assert!(state.integration.is_empty());
    }
    assert_eq!(state.integrator.waiting,4);
    assert!(state.integrator.working && state.integrator.blocked);
    // A candidate is still pending even when all visible commits match.
    state.integration=wire::IntegrationActivity {waiting:1,..Default::default()};
    add_integrator_activity(&mut state,1,true,false);
    assert_eq!(state.integration.waiting,1);
    assert!(!state.integration.working);
    state.integration.working=true;
    state.integration.blocked=true;
    add_integrator_activity(&mut state,1,false,false);
    assert!(state.integration.working && state.integration.blocked);
}




#[test]
fn stateless_project_sync_primary_schema_has_only_domain_specific_columns() {
    let schema=include_str!("../../../../postgres/current/project_sync.sql");
    for forbidden in ["json","payload","CREATE VIEW","CREATE TRIGGER"] {
        assert!(!schema.contains(forbidden));
    }
    assert!(schema.contains("PRIMARY KEY(project_id,source_key)"));
    assert!(schema.contains("PRIMARY KEY(project_id,runner_key)"));
    assert!(schema.contains("PRIMARY KEY(project_id,position)"));
    assert!(schema.contains("observed_oid IS NOT NULL OR replaced_oid IS NOT NULL"));
    assert!(schema.contains("blocked_reason IS NOT NULL OR repair_request IS NOT NULL"));
}


// Compile-only without explicit database test permission.
