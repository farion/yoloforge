use super::*;

#[test]
fn stateless_orchestrator_has_no_runner_workspace_or_mcp_dependencies() {
    let owner: Workstream = serde_json::from_value(serde_json::json!({
        "id":StreamId::new(),"project_id":ProjectId::new(),"revision":1,
        "goal":"Orchestrator","runner_id":super::super::factory_merger::actor(),
        "ownership_epoch":1,"branch":"unused","ticket_ids":[],"status":"queued","created_unix_ms":1
    })).unwrap();
    let profile = ExecutionProfile { reasoning_variant: None, toolchain:String::new(), start_command:String::new(),
        test_command:String::new(), provider_id:"factory-test".into(), model_id:"test".into(),
        context_planning: Default::default() };
    for role in ["orchestrator", "orchestrator-question", "orchestrator-memory"] {
        let job = command(&owner, profile.clone(), "Evaluate".into(), role);
        assert!(is_command(&job));
        assert!(job.workspace_spec.is_none());
        let spec = job.agent_spec.unwrap();
        assert!(spec.read_only && spec.continuation.is_none());
        assert!(spec.local_mcps.is_empty() && spec.remote_mcps.is_empty());
        assert!(spec.repo_skills.is_none() && spec.factory_skills.is_empty());
        assert!(spec.images.is_empty() && spec.files.is_empty());
    }
    for role in ["implementer", "reviewer", "supervisor", "memorizer", "direct", MERGER_ROLE] {
        assert!(!is_role(role));
    }
}

#[test]
fn stateless_title_metadata_cannot_block_implementation_dispatch() {
    let scheduler=include_str!("../../../../src/store/scheduler/tick.rs");
    assert!(!scheduler.contains("prepare_title("));
    let tick=scheduler.split("fn scheduler_tick_in(").nth(1).unwrap();
    assert!(tick.find("advance_queued_titles(").unwrap()
        < tick.find("project_sync_storage::query_base(").unwrap());
    let routing=include_str!("../../../../src/store/routing.rs");
    let evaluation=routing.split("fn evaluate(").nth(1).unwrap().split("pub(super) fn assigned_git").next().unwrap();
    for forbidden in ["PrepareWorkspace", "seed_stream(", "claude_model_ready(", "runtime_profile(",
        "p.runner_ids.first()", "skills::for_ticket(", "mcp::for_ticket("] {
        assert!(!evaluation.contains(forbidden), "{forbidden}");
    }
    assert!(evaluation.contains("factory_orchestrator::controller("));
    assert!(evaluation.contains("tasks::stop_closed_command("));
    // Historical attempts remain their own commands; only the current
    // workflow pointer can be replaced. No input or history is purged.
    assert!(!evaluation.contains("DELETE FROM commands"));
}
