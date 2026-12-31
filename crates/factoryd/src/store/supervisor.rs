use super::*;

fn policy(tx: &Transaction<'_>, id: ProjectId) -> Result<Option<SupervisorPolicy>> {
    super::supervisor_policy::load(tx, id)
}
fn save_policy(tx: &Transaction<'_>, p: &SupervisorPolicy) -> Result<()> {
    super::supervisor_policy::save(tx, p)?;
    event(tx, "supervisor.policy", p.project_id.to_string(), p)
}
pub(super) fn ensure_automatic(
    tx: &Transaction<'_>,
    project: ProjectId,
    stream: StreamId,
) -> Result<()> {
    if policy(tx, project)?.is_none() {
        save_policy(
            tx,
            &SupervisorPolicy {
                project_id: project,
                stream_id: stream,
                revision: Revision(1),
                enabled: true,
                remaining_evaluations: 12,
                interval_seconds: 300,
                next_unix_ms: super::super::unix_ms().saturating_add(300_000),
            },
        )?;
    }
    Ok(())
}
fn waiting_work(tx: &Transaction<'_>, project: ProjectId) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM tickets t WHERE t.project_id=$1 AND factory_intent_lifecycle(t.status) IN ('backlog','ready') AND NOT EXISTS(SELECT 1 FROM stream_tickets st WHERE st.ticket_id=t.id)) OR EXISTS(SELECT 1 FROM questions q JOIN commands c ON c.id=q.command_id LEFT JOIN command_agents a ON a.command_id=c.id JOIN streams s ON s.id=c.stream_id WHERE s.project_id=$1 AND q.state='pending' AND NOT COALESCE(a.read_only,false) AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id))",[project.to_string()],|r|r.get(0))?)
}
fn load_command(tx: &Transaction<'_>, id: CommandId) -> Result<RunnerCommand> {
    super::command_storage::load(tx, id)
}
fn save_evaluation(tx: &Transaction<'_>, e: &SupervisorEvaluation) -> Result<()> {
    super::workflow_storage::save_supervisor_evaluation(tx, e)?;
    event(tx, "supervisor.evaluation", e.command_id.to_string(), e)
}
impl Store {
    pub fn set_supervisor(&self, id: ProjectId, body: SetSupervisor) -> Result<SupervisorPolicy> {
        self.mutate(body.request_id,&format!("supervisor.configure/{id}"),&body,|tx| {
            let stream=super::work::stream(tx,body.stream_id)?;
            let project=super::relational::load_project(tx,id)?;
            if body.enabled {
                if let Some(model) = super::models::role_selection(tx, id, "supervisor")? {
                    super::models::require_available(tx, &model)?;
                    super::models::require_runner(tx, stream.runner_id, &model.access_id)?;
                } else if project.setup.is_none() || !project.profile.provider_id.is_empty() || !project.profile.model_id.is_empty() {
                    line(&project.profile.provider_id,120)?;
                    line(&project.profile.model_id,200)?;
                }
            }
            if stream.project_id!=id || !stream.ticket_ids.is_empty() || body.evaluation_budget>100 || !(30..=86400).contains(&body.interval_seconds) {return Err(StoreError::Invalid("Supervisor needs a dedicated project stream, budget <=100 and interval 30..86400 seconds"));}
            let old=policy(tx,id)?;let revision=old.as_ref().map_or(Revision(0),|p|p.revision);
            if revision!=body.expected_revision {return Err(StoreError::RevisionConflict(revision));}
            if old.as_ref().is_some_and(|p|p.stream_id!=body.stream_id) {return Err(StoreError::Invalid("Supervisor stream cannot be retargeted"));}
            let manual:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
                WHERE c.stream_id=$1 AND c.kind='run_agent' AND NOT COALESCE(a.read_only,false))",
                [stream.id.to_string()],|r|r.get(0))?;
            if manual {return Err(StoreError::WorkConflict);}
            let p=SupervisorPolicy {project_id:id,stream_id:stream.id,revision:Revision(revision.0.checked_add(1).ok_or(StoreError::Internal)?),enabled:body.enabled,remaining_evaluations:body.evaluation_budget,interval_seconds:body.interval_seconds,next_unix_ms:super::super::unix_ms()};
            save_policy(tx,&p)?;Ok(p)
        })
    }
    pub fn supervisor_policy(&self, id: ProjectId) -> Result<Option<SupervisorPolicy>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        policy(&tx, id)
    }
    pub fn supervisor_evaluations(&self, id: ProjectId) -> Result<Vec<SupervisorEvaluation>> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        super::workflow_storage::query_supervisor_evaluations(
            &db,
            "WHERE project_id=$1 ORDER BY rowid DESC NULLS LAST LIMIT 100",
            [id.to_string()],
        )
    }
    /// One transaction covers observation, knowledge, decision, and action enqueueing.
    pub fn supervisor_tick(&self, now: u64) -> Result<()> {
        self.supervisor_tick_in(now, None)
    }

    pub(crate) fn supervisor_project_tick(&self, now: u64, project: ProjectId) -> Result<()> {
        self.supervisor_tick_in(now, Some(project))
    }

    fn supervisor_tick_in(&self, now: u64, project: Option<ProjectId>) -> Result<()> {
        let mut db = self.0.background("supervisor")?;
        super::agent_policy::retire_untriggered(&mut db, project)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let query = super::supervisor_policy::ACTIONABLE
            .replacen(
                "WHERE",
                &format!(
                    "WHERE {} AND (",
                    crate::background::project_scope(project, "p.project_id")
                ),
                1,
            )
            .replace("ORDER BY", ") ORDER BY");
        let policies = super::supervisor_policy::query(&tx, &query, [now])?;
        for mut p in policies {
            let pending = super::workflow_storage::query_supervisor_evaluations(
                &tx,
                "WHERE project_id=$1 AND resolved=0 ORDER BY rowid NULLS FIRST LIMIT 1",
                [p.project_id.to_string()],
            )?
            .pop();
            if let Some(mut e) = pending {
                let command = load_command(&tx, e.command_id)?;
                if matches!(
                    command.state,
                    CommandState::Succeeded | CommandState::Failed
                ) {
                    resolve(&tx, &p, &command, &mut e)?;
                    save_evaluation(&tx, &e)?;
                }
                continue;
            }
            if !p.enabled || p.remaining_evaluations == 0 || now < p.next_unix_ms {
                continue;
            }
            let automatic: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM orchestrators WHERE project_id=$1 AND stream_id=$2)",
                params![p.project_id.to_string(), p.stream_id.to_string()],
                |r| r.get(0),
            )?;
            if automatic && waiting_work(&tx, p.project_id)? {
                continue;
            }
            let owner = super::work::stream(&tx, p.stream_id)?;
            let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",[p.stream_id.to_string()],|r|r.get(0))?;
            if busy
                || super::controls::load(&tx, p.stream_id)?
                    .is_some_and(|c| c.state != PauseState::Released)
            {
                continue;
            }
            let Some((target, target_stream)) = candidate(&tx, &p)? else {
                continue;
            };
            let prepared:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state='succeeded' AND kind='prepare_workspace')",[p.stream_id.to_string()],|r|r.get(0))?;
            if !prepared {
                let attempted: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1)",
                    [p.stream_id.to_string()],
                    |r| r.get(0),
                )?;
                if !attempted {
                    Self::enqueue_in(
                        &tx,
                        p.stream_id,
                        &EnqueueCommand {
                            request_id: RequestId::new(),
                            expected_revision: owner.revision,
                            kind: CommandKind::PrepareWorkspace,
                            prompt: None,
                        },
                        None,
                        true,
                    )?;
                }
                continue;
            }
            let excerpt = super::excerpts::load(&tx, target.id)?
                .map(|value| serde_json::to_string(&value))
                .transpose()?
                .unwrap_or_default();
            let mut end = excerpt.len().min(2000);
            while !excerpt.is_char_boundary(end) {
                end -= 1;
            }
            let summary = target
                .agent_progress
                .as_ref()
                .map(|p| p.summary.as_str())
                .unwrap_or_default();
            let mut summary_end = summary.len().min(1000);
            while !summary.is_char_boundary(summary_end) {
                summary_end -= 1;
            }
            let runtime = super::termination::binding(&tx, target.id)?.map(|b| b.runtime);
            let reallocation_available = can_reallocate(&tx, &target)?;
            let evidence = serde_json::json!({"command_id":target.id,"state":target.state,"progress_summary":&summary[..summary_end],"goal":target_stream.goal,"excerpt_text_prefix":&excerpt[..end],"terminable_runtime":runtime,"reallocation_available":reallocation_available});
            let mut evidence = evidence.to_string();
            let mut limit = evidence.len().min(8000);
            while !evidence.is_char_boundary(limit) {
                limit -= 1;
            }
            evidence.truncate(limit);
            let prompt = embedded_prompt!("supervisor/evaluate-session.md", evidence = evidence);
            let pins = super::models::for_command(&tx, &target)?;
            let supervisor = match pins.and_then(|m| m.supervisor) {
                Some(model) => Some(model),
                None => match super::models::role_selection(&tx, p.project_id, "supervisor") {
                    Err(StoreError::Invalid(_)) => continue,
                    result => result?,
                },
            };
            if let Some(model) = &supervisor {
                match super::models::require_available(&tx, model) {
                    Err(StoreError::Invalid(_)) => continue,
                    result => result?,
                }
            }
            let provider = match &supervisor {
                Some(model) => model.access_id.clone(),
                None => {
                    super::relational::load_project(&tx, p.project_id)?
                        .profile
                        .provider_id
                }
            };
            let owner = if provider == factory_protocol::models::CLAUDE_AGENT_ACCESS
                && !super::models::claude_runner_ready(&tx, owner.runner_id)?
            {
                let Some(policy) = super::scheduler::policy(&tx, p.project_id)? else {
                    continue;
                };
                let Some(local) = super::question_orchestrator::controller_for_model(
                    &tx,
                    &policy,
                    supervisor.as_ref(),
                    Some(target_stream.runner_id),
                )?
                else {
                    continue;
                };
                if !super::models::claude_runner_ready(&tx, local.runner_id)? {
                    continue;
                }
                local
            } else {
                owner
            };
            let mut command = Self::enqueue_with_model(
                &tx,
                owner.id,
                &EnqueueCommand {
                    request_id: RequestId::new(),
                    expected_revision: owner.revision,
                    kind: CommandKind::RunAgent,
                    prompt: Some(prompt),
                },
                None,
                "supervisor",
                supervisor.as_ref(),
            )?;
            // Preserve the original visual evidence rather than asking the supervisor
            // to verify an image-dependent goal from a text-only excerpt.
            if let (Some(source), Some(spec)) = (&target.agent_spec, &mut command.agent_spec) {
                spec.images = source.images.clone();
                spec.files = source.files.clone();
                super::work::save_command(&tx, &command, "pending")?;
            }
            let e = SupervisorEvaluation {
                followup_command_id: None,
                runtime,
                command_id: command.id,
                project_id: p.project_id,
                target_command_id: target.id,
                target_stream_revision: target_stream.revision,
                policy_revision: p.revision,
                created_unix_ms: now,
                resolved: false,
                outcome: "pending".into(),
                decision: None,
                action_request_id: None,
                knowledge_id: None,
            };
            save_evaluation(&tx, &e)?;
            p.remaining_evaluations -= 1;
            p.next_unix_ms = now.saturating_add(u64::from(p.interval_seconds) * 1000);
            save_policy(&tx, &p)?;
        }
        tx.commit()?;
        Ok(())
    }
}

fn candidate(
    tx: &Transaction<'_>,
    p: &SupervisorPolicy,
) -> Result<Option<(RunnerCommand, Workstream)>> {
    let candidates = super::command_storage::select(
        tx,
         "SELECT c.id FROM commands c JOIN streams s ON s.id=c.stream_id
          JOIN command_agents a ON a.command_id=c.id
         WHERE s.project_id=$1 AND c.stream_id!=$2
           AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id)
            AND c.kind='run_agent' AND c.state='succeeded'
            AND NOT EXISTS(SELECT 1 FROM supervisor_evaluations e WHERE e.target_command_id=c.id)
            AND NOT EXISTS(SELECT 1 FROM supervisor_evaluations e WHERE e.followup_command_id=c.id)
            AND a.role IN ('','implementer','direct','release-agent') AND NOT a.read_only
            AND c.rowid=(SELECT MAX(x.rowid) FROM commands x JOIN command_agents xa ON xa.command_id=x.id
                WHERE x.stream_id=c.stream_id AND x.kind='run_agent'
                    AND xa.role IN ('','implementer','direct','release-agent') AND NOT xa.read_only)
         ORDER BY COALESCE((SELECT MAX(e.rowid) FROM supervisor_evaluations e WHERE e.target_command_id=c.id),0) NULLS FIRST,c.rowid NULLS FIRST LIMIT 256",
        params![p.project_id.to_string(), p.stream_id.to_string()],
    )?;
    for c in candidates {
        if !c
            .agent_spec
            .as_ref()
            .is_some_and(|s| super::agent_policy::primary_role(&s.role, s.read_only))
            || !super::agent_policy::postprocessing_source(tx, c.id)?
            || super::sessions::closed(tx, c.session_root())?
        {
            continue;
        }
        let active = c.state == CommandState::Accepted
            && c.agent_progress
                .as_ref()
                .is_some_and(|v| v.phase == AgentPhase::Running);
        let terminable = c.state == CommandState::Accepted
            && super::termination::binding(tx, c.id)?.is_some()
            && super::termination::load(tx, c.id)?.is_none();
        let reallocation = can_reallocate(tx, &c)?;
        if (super::termination::load(tx, c.id)?.is_some() && !reallocation)
            || (!active && !terminable && c.state != CommandState::Succeeded && !reallocation)
        {
            continue;
        }
        let stream = super::work::stream(tx, c.stream_id)?;
        if super::manual_sessions::held(tx, stream.id)?
            || super::merger::owns_conflict(&c, &stream)
            || super::validation::awaiting(tx, stream.id)?
        {
            continue;
        }
        if !terminable
            && super::controls::load(tx, stream.id)?
                .is_some_and(|c| c.state != PauseState::Released)
        {
            continue;
        }
        if active && !terminable && super::compaction::latest(tx, c.id)?.is_some() {
            continue;
        }
        if c.state == CommandState::Succeeded {
            let automatic: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM orchestrators WHERE project_id=$1 AND stream_id=$2)",
                params![p.project_id.to_string(), p.stream_id.to_string()],
                |r| r.get(0),
            )?;
            let archive = super::archive_state_storage::status(tx, c.id)?;
            if automatic {
                if archive.as_ref().is_none_or(|st| {
                    super::super::unix_ms().saturating_sub(st.captured_unix_ms) < 900_000
                }) {
                    continue;
                }
            }
            if !archive.is_some_and(|st| st.final_scan_complete) {
                continue;
            }
        }
        return Ok(Some((c, stream)));
    }
    Ok(None)
}
fn postprocessing_action(action: SupervisorAction) -> bool {
    matches!(action, SupervisorAction::Wait | SupervisorAction::Close)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/supervisor/support/stateless_supervisor_postprocessing_cannot_spawn_or_control_other_jobs.rs"));

fn resolve(
    tx: &Transaction<'_>,
    p: &SupervisorPolicy,
    command: &RunnerCommand,
    e: &mut SupervisorEvaluation,
) -> Result<()> {
    e.resolved = true;
    if !p.enabled || p.revision != e.policy_revision {
        e.outcome = "policy_changed".into();
        return Ok(());
    }
    let Some(CommandOutput::Agent { agent }) = &command.result else {
        e.outcome = "evaluation_failed".into();
        return Ok(());
    };
    if agent.phase != AgentPhase::Succeeded {
        e.outcome = "evaluation_failed".into();
        return Ok(());
    }
    let Ok(decision) = serde_json::from_str::<SupervisorDecision>(&agent.summary) else {
        e.outcome = "invalid_decision".into();
        return Ok(());
    };
    if decision.reason.trim().is_empty()
        || decision.reason.len() > 512
        || decision.reason.chars().any(char::is_control)
        || decision.memory.len() > 3500
        || decision
            .memory
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
        || (decision.action != SupervisorAction::Wait && decision.memory.trim().is_empty())
        || decision.followup.len() > 16384
        || decision
            .followup
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
        || (decision.action == SupervisorAction::Continue && decision.followup.trim().is_empty())
        || (decision.action != SupervisorAction::Continue && !decision.followup.is_empty())
    {
        e.outcome = "invalid_decision".into();
        return Ok(());
    }
    e.decision = Some(decision.clone());
    // Postprocessing may record observations or close completed work. It must
    // never spawn implementation, compaction or another background task.
    if !postprocessing_action(decision.action) {
        e.outcome = "postprocessing_only".into();
        return Ok(());
    }
    let target = load_command(tx, e.target_command_id)?;
    if decision.action == SupervisorAction::Close && command_publication_blocked(&target) {
        e.outcome = "publication_conflict_preserves_session".into();
        return Ok(());
    }
    if matches!(
        decision.action,
        SupervisorAction::Continue | SupervisorAction::Reallocate
    ) {
        let root = load_command(tx, target.session_root())?;
        if root
            .agent_spec
            .as_ref()
            .is_some_and(|s| super::question_orchestrator::requests_interview(&s.prompt))
        {
            e.outcome = "human_interview_preserves_session".into();
            return Ok(());
        }
    }
    let stream = super::work::stream(tx, target.stream_id)?;
    if super::merger::owns_conflict(&target, &stream) {
        e.outcome = "publication_conflict_preserves_session".into();
        return Ok(());
    }
    if stream.revision != e.target_stream_revision {
        e.outcome = "stale_observation".into();
        return Ok(());
    }
    if decision.action == SupervisorAction::Wait {
        e.outcome = "wait".into();
        return Ok(());
    }
    let waiting_for_answer: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM questions WHERE command_id=$1 AND state IN ('pending','answer_queued','rejected'))",
        [target.id.to_string()],
        |r| r.get(0),
    )?;
    if waiting_for_answer {
        e.outcome = "pending_answer_preserves_session".into();
        return Ok(());
    }
    if matches!(
        decision.action,
        SupervisorAction::Close | SupervisorAction::Terminate | SupervisorAction::Continue
    ) && waiting_work(tx, p.project_id)?
    {
        e.outcome = "pending_work_preserves_session".into();
        return Ok(());
    }
    if (decision.action == SupervisorAction::Compact
        && (target.state != CommandState::Accepted
            || super::compaction::latest(tx, target.id)?.is_some()))
        || (decision.action == SupervisorAction::Close && target.state != CommandState::Succeeded)
        || (decision.action == SupervisorAction::Continue
            && target.state != CommandState::Succeeded)
        || (decision.action == SupervisorAction::Reallocate && !can_reallocate(tx, &target)?)
        || (decision.action == SupervisorAction::Terminate
            && (target.state != CommandState::Accepted
                || e.runtime.is_none()
                || super::termination::binding(tx, target.id)?.map(|b| b.runtime) != e.runtime
                || super::termination::load(tx, target.id)?.is_some()))
    {
        e.outcome = "inapplicable".into();
        return Ok(());
    }
    let request_id = RequestId::new();
    let paused: bool = tx.query_row(
        "SELECT paused FROM active_projects WHERE id=$1",
        [p.project_id.to_string()],
        |r| r.get(0),
    )?;
    if paused {
        e.outcome = "project_paused".into();
        return Ok(());
    }
    // SAVEPOINT ensures neither the memory nor the action survives a rejected action.
    tx.execute_batch("SAVEPOINT supervisor_action")?;
    let applied = (|| -> Result<KnowledgeNote> {
        let note = Store::create_knowledge_in(
            tx,
            &CreateKnowledge {
                branch: Some(stream.branch.clone()),
                supersedes: None,
                request_id: RequestId::new(),
                project_id: e.project_id,
                ticket_id: None,
                title: "Supervisor observation (unverified)".into(),
                content: decision.memory.clone(),
                source: format!(
                    "supervisor evaluation {} for session {}",
                    command.id,
                    target.session_id()
                ),
                source_command: Some(target.id),
                priority: 0,
            },
        )?;
        match decision.action {
            SupervisorAction::Reallocate => reallocate(tx, &target, &decision)?,
            SupervisorAction::Continue => {
                let pins = super::models::for_command(tx, &target)?;
                let mut next = Store::enqueue_with_model(
                    tx,
                    target.stream_id,
                    &EnqueueCommand {
                        request_id,
                        expected_revision: stream.revision,
                        kind: CommandKind::RunAgent,
                        prompt: Some(decision.followup.clone()),
                    },
                    Some(target.id),
                    "",
                    pins.as_ref().and_then(|m| m.implementer.as_ref()),
                )?;
                next.agent_spec
                    .as_mut()
                    .ok_or(StoreError::Internal)?
                    .user_prompt = Some(String::new());
                super::work::save_command(tx, &next, "pending")?;
                e.followup_command_id = Some(next.id);
            }
            SupervisorAction::Terminate => {
                Store::request_termination_in(
                    tx,
                    target.id,
                    &RequestTermination {
                        request_id,
                        expected_stream_revision: stream.revision,
                        runtime: e.runtime.clone().ok_or(StoreError::WorkConflict)?,
                        previous_request: None,
                        reason: decision.reason.clone(),
                    },
                )?;
            }
            SupervisorAction::Compact => {
                Store::request_compaction_in(
                    tx,
                    target.id,
                    &RequestCompaction {
                        request_id,
                        expected_stream_revision: stream.revision,
                        reason: decision.reason.clone(),
                    },
                )?;
            }
            SupervisorAction::Close => {
                Store::close_session_in(
                    tx,
                    target.id,
                    &CloseSession {
                        request_id,
                        expected_stream_revision: stream.revision,
                        reason: decision.reason.clone(),
                    },
                )?;
                if let Some(bound) = super::termination::binding(tx, target.id)? {
                    let current = super::work::stream(tx, stream.id)?;
                    Store::request_termination_in(
                        tx,
                        target.id,
                        &RequestTermination {
                            request_id,
                            expected_stream_revision: current.revision,
                            runtime: bound.runtime,
                            previous_request: None,
                            reason: decision.reason.clone(),
                        },
                    )?;
                }
            }
            SupervisorAction::Wait => unreachable!(),
        }
        Ok(note)
    })();
    match applied {
        Ok(note) => {
            e.knowledge_id = Some(note.id);
            e.action_request_id = Some(request_id);
            e.outcome = "applied".into();
        }
        Err(
            StoreError::WorkConflict | StoreError::RevisionConflict(_) | StoreError::Invalid(_),
        ) => {
            tx.execute_batch("ROLLBACK TO supervisor_action")?;
            e.outcome = "precondition_failed".into();
        }
        Err(error) => return Err(error),
    }
    tx.execute_batch("RELEASE supervisor_action")?;
    Ok(())
}

const REALLOCATION_TICKETS: &str = " FROM tickets t JOIN stream_tickets st ON st.ticket_id=t.id
    WHERE st.stream_id=$1 AND t.execution_command=$2
        AND t.requested_session IS NULL AND t.prompt IS NOT NULL AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued')";
fn reallocation_tickets(tx: &Transaction<'_>, target: &RunnerCommand) -> Result<Vec<Ticket>> {
    super::relational::select_tickets(
        tx,
        &format!("SELECT t.id{REALLOCATION_TICKETS} ORDER BY t.rowid"),
        params![target.stream_id.to_string(), target.id.to_string()],
    )
}
fn can_reallocate(tx: &Transaction<'_>, target: &RunnerCommand) -> Result<bool> {
    if target.kind != CommandKind::RunAgent
        || target.state != CommandState::Failed
        || target.agent_spec.as_ref().is_none_or(|s| s.read_only)
    {
        return Ok(false);
    }
    if !super::termination::load(tx, target.id)?
        .is_some_and(|t| t.state == TerminationState::Stopped && t.proof.is_some())
    {
        return Ok(false);
    }
    let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",[target.stream_id.to_string()],|r|r.get(0))?;
    if busy {
        return Ok(false);
    }
    let root = load_command(tx, target.session_root())?;
    if root
        .agent_spec
        .as_ref()
        .is_some_and(|s| super::question_orchestrator::requests_interview(&s.prompt))
    {
        return Ok(false);
    }
    Ok(tx.query_row(
        &format!("SELECT EXISTS(SELECT 1{REALLOCATION_TICKETS})"),
        params![target.stream_id.to_string(), target.id.to_string()],
        |r| r.get(0),
    )?)
}
fn reallocate(
    tx: &Transaction<'_>,
    target: &RunnerCommand,
    decision: &SupervisorDecision,
) -> Result<()> {
    if !can_reallocate(tx, target)? {
        return Err(StoreError::WorkConflict);
    }
    for mut ticket in reallocation_tickets(tx, target)? {
        Store::create_knowledge_in(tx,&CreateKnowledge {
            request_id:RequestId::new(),project_id:ticket.project_id,ticket_id:Some(ticket.id),branch:None,
            title:"Previous attempt stopped; retained work requires inspection".into(),
            content:format!("Previous command {} in stream {} was stopped with dedicated-runtime removal evidence. Its worktree/history are retained; uncommitted edits are not transferred automatically. Supervisor observation (unverified): {}",target.id,target.stream_id,decision.memory),
            source:format!("supervisor reallocation after {}",target.id),source_command:Some(target.id),priority:1,supersedes:None,
        })?;
        ticket.status = TicketState::Ready;
        ticket.execution_command = None;
        ticket.routing_note = format!(
            "Previous attempt {} stopped; queued for fresh orchestration",
            target.id
        );
        ticket.revision.0 += 1;
        ticket.updated_unix_ms = super::super::unix_ms();
        super::relational::save_ticket_header(tx, &mut ticket)?;
        tx.execute(
            "DELETE FROM stream_tickets WHERE ticket_id=$1",
            [ticket.id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM scheduler_runs WHERE ticket_id=$1",
            [ticket.id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM task_routing WHERE ticket_id=$1",
            [ticket.id.to_string()],
        )?;
        event(
            tx,
            "task.reallocated",
            ticket.id.to_string(),
            &serde_json::json!({"ticket":ticket,"source_command":target.id,"source_stream":target.stream_id,"reason":decision.reason}),
        )?;
    }
    Ok(())
}
