//! Control-plane evaluations run on the Factory, never on a project Runner.
//! Commands retain ordinary history identities, but have no workspace, Git base,
//! skills or MCP profile. Each evaluation gets a fresh native session.
use super::*;

pub fn is_role(role: &str) -> bool {
    matches!(role, "orchestrator" | "orchestrator-question" | "orchestrator-memory")
}

pub fn is_command(command: &RunnerCommand) -> bool {
    command.runner_id == super::factory_merger::actor()
        && command.agent_spec.as_ref().is_some_and(|agent| is_role(&agent.role))
}

pub(super) fn controller(tx: &Transaction<'_>, project: ProjectId) -> Result<Workstream> {
    Store::create_stream_in(tx, &CreateStream {
        request_id: RequestId::new(), project_id: project,
        runner_id: super::factory_merger::actor(), goal: "Orchestrator".into(),
        ticket_ids: vec![],
    })
}

pub(super) fn enqueue(tx: &Transaction<'_>, stream: StreamId, body: &EnqueueCommand,
    role: &str, pinned: Option<&factory_protocol::models::ModelSelection>) -> Result<RunnerCommand> {
    if !is_role(role) || body.kind != CommandKind::RunAgent {
        return Err(StoreError::Invalid("Orchestrator accepts only model evaluations"));
    }
    let mut owner = super::work::stream(tx, stream)?;
    if owner.revision != body.expected_revision {
        return Err(StoreError::RevisionConflict(owner.revision));
    }
    if owner.runner_id != super::factory_merger::actor() {
        return Err(StoreError::Invalid("Orchestrator runs exclusively on the Factory"));
    }
    let mut profile = super::relational::load_project(tx, owner.project_id)?.profile;
    let selected = match pinned {
        Some(model) => Some(model.clone()),
        None => super::models::role_selection(tx, owner.project_id, "orchestrator")?,
    };
    if let Some(model) = selected.as_ref() {
        super::models::require_available(tx, model)?;
        super::models::apply(&mut profile, model);
    }
    if profile.provider_id.is_empty() || profile.model_id.is_empty() {
        return Err(StoreError::Invalid("Orchestrator-Modell in den Factory-Settings konfigurieren."));
    }
    super::token_budgets::admit(tx, owner.project_id, role)?;
    let prompt = body.prompt.clone().ok_or(StoreError::Invalid("Orchestrator prompt missing"))?;
    let mut command = command(&owner, profile, prompt, role);
    Store::queue_command(tx, &mut owner, &mut command)?;
    tx.execute("INSERT INTO factory_merger_executions(command_id,project_id,workspace_path)
        VALUES($1,$2,'')", params![command.id.to_string(), owner.project_id.to_string()])?;
    Ok(command)
}

fn command(owner: &Workstream, profile: ExecutionProfile, prompt: String, role: &str) -> RunnerCommand {
    RunnerCommand {
        id: CommandId::new(), intent_key: None, stream_id: owner.id,
        runner_id: super::factory_merger::actor(), ownership_epoch: owner.ownership_epoch,
        kind: CommandKind::RunAgent, state: CommandState::Pending, result: None,
        workspace_spec: None, agent_progress: None, created_unix_ms: crate::unix_ms(),
        agent_spec: Some(AgentSpec {
            role: role.into(), prompt, profile, read_only: true, continuation: None,
            images: vec![], files: vec![], local_mcps: vec![], remote_mcps: vec![],
            repo_skills: None, factory_skills: vec![], user_prompt: None,
            factory_handoff: false, discussion: false, manual_turn: false,
            defer_publication: false, review_of: None, review_source: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_orchestrator_has_no_runner_workspace_or_mcp_dependencies() {
        let owner: Workstream = serde_json::from_value(serde_json::json!({
            "id":StreamId::new(),"project_id":ProjectId::new(),"revision":1,
            "goal":"Orchestrator","runner_id":super::super::factory_merger::actor(),
            "ownership_epoch":1,"branch":"unused","ticket_ids":[],"status":"queued","created_unix_ms":1
        })).unwrap();
        let profile = ExecutionProfile { toolchain:String::new(), start_command:String::new(),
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
        let scheduler=include_str!("scheduler.rs");
        assert!(!scheduler.contains("prepare_title("));
        let tick=scheduler.split("pub fn scheduler_tick(").nth(1).unwrap();
        assert!(tick.find("advance_queued_titles(").unwrap()
            < tick.find("project_sync::state(").unwrap());
        let routing=include_str!("routing.rs");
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
}
