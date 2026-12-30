use super::*;

#[path = "work/access.rs"]
mod access;
pub(super) use access::command_access;

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/work/support/stateless_runner_inbox_pages_only_new_work_not_already_accepted_commands.rs"));

const INDEPENDENT_SESSION_ROLES: [&str; 2] = [MERGER_ROLE, factory_protocol::directs::ROLE];

fn scoped_merger_prompt(prompt: &str) -> bool {
    prompt.starts_with(PERSONAL_MERGER_PREFIX) || prompt.starts_with(PROJECT_MERGER_PREFIX)
}

fn requires_synced_runner_receipt(role: &str) -> bool {
    // Interactive sessions use their existing checkout rather than requiring
    // an automatic scheduling/sync receipt.
    !factory_protocol::directs::is_manual_role(role) && !super::factory_orchestrator::is_role(role)
}

fn requires_prepared_workspace(role: &str) -> bool {
    // Both interactive roles use their persistent main checkout. A historical
    // Factory worktree-preparation receipt is not a prerequisite for prompting.
    !factory_protocol::directs::is_manual_role(role) && !super::factory_orchestrator::is_role(role)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/work/support/stateless_chat_starts_without_factory_workspace_preparation.rs"));

fn valid_workspace_result(command: &RunnerCommand, workspace: &Workspace) -> bool {
    let Some(spec) = command.workspace_spec.as_ref() else { return false; };
    let valid_base = if factory_protocol::directs::uses_checkout(command)
        || factory_protocol::project_sync::is_checkout_repair(command) {
        workspace.base_commit.is_empty() && spec.checkpoint.is_none() && spec.target_git.is_none()
    } else {
        matches!(workspace.base_commit.len(), 40 | 64)
            && workspace.base_commit.bytes().all(|b| b.is_ascii_hexdigit())
    };
    spec.branch == workspace.branch && absolute_runner_path(&workspace.path)
        && workspace.path.len() <= 4096 && !workspace.path.chars().any(char::is_control)
        && spec.checkpoint.as_ref().is_none_or(|c| c.commit == workspace.base_commit)
        && valid_base
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/work/support/stateless_chat_workspace_receipt_has_no_head_or_automatic_sync_dependency.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/work/support/stateless_manual_workspace_admission_does_not_depend_on_automatic_runner_sync.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/work/support/stateless_automatic_maintenance_starts_a_fresh_native_turn_context.rs"));

fn uses_factory_session_slot(kind: CommandKind, agent: Option<(&str, bool)>) -> bool {
    kind == CommandKind::RunAgent && agent.is_some_and(|(role, read_only)|
        !read_only && !INDEPENDENT_SESSION_ROLES.contains(&role))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/work/support/stateless_directs_do_not_need_a_factory_session_slot.rs"));

/// Only an unstarted, fresh workspace/implementation can follow a newer sync
/// head by starting over. Continuations and delivery jobs own an existing
/// worktree (and possibly a reviewed snapshot), not the latest project checkout.
pub(super) fn sync_first_turn(command: &RunnerCommand) -> bool {
    if command.requires_target_git() || factory_protocol::directs::uses_checkout(command)
        || factory_protocol::project_sync::is_checkout_repair(command)
        || command.workspace_spec.as_ref().is_some_and(|spec| spec.checkpoint.is_some())
    {
        return false;
    }
    command.kind == CommandKind::PrepareWorkspace
        || is_implementer(command) && command.agent_spec.as_ref().is_some_and(|spec|
            spec.continuation.is_none() && !spec.manual_turn)
}

pub(super) fn unsent_discussion_reply(command: &RunnerCommand) -> bool {
    command.state == CommandState::Failed
        && command.agent_spec.as_ref().is_some_and(|s| s.discussion && s.manual_turn && s.continuation.is_some())
        && matches!(&command.result, Some(CommandOutput::Agent { agent }) if workspace_identity_failure(&agent.summary))
}

pub(super) fn published_worktree(tx: &Connection, stream: StreamId) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
        JOIN command_results r ON r.command_id=c.id WHERE c.stream_id=$1 AND c.state='succeeded'
        AND a.role=$2 AND r.kind='agent' AND r.publication_confirmed)",
        params![stream.to_string(),MERGER_ROLE],|row|row.get(0))?)
}
pub(super) fn published_worktrees(tx: &Connection,project: ProjectId) -> Result<std::collections::BTreeSet<String>> {
    let mut statement=tx.prepare("SELECT DISTINCT c.stream_id FROM commands c JOIN streams s ON s.id=c.stream_id
        JOIN command_agents a ON a.command_id=c.id JOIN command_results r ON r.command_id=c.id
        WHERE s.project_id=$1 AND c.state='succeeded' AND a.role=$2 AND r.kind='agent' AND r.publication_confirmed")?;
    Ok(statement.query_map(params![project.to_string(),MERGER_ROLE],|row|row.get::<_,String>(0))?
        .collect::<pg::Result<std::collections::BTreeSet<_>>>()?)
}

pub(super) fn stream(tx: &Transaction<'_>, id: StreamId) -> Result<Workstream> {
    super::relational::load_stream(tx,id)
}
pub(super) fn save_stream(
    tx: &Transaction<'_>,
    value: &mut Workstream,
    state: StreamState,
) -> Result<()> {
    let state = super::controls::stream_status(tx, value.id, state)?;
    value.revision.0 = value
        .revision
        .0
        .checked_add(1)
        .ok_or(StoreError::Internal)?;
    value.status = state;
    super::relational::save_stream(tx,value)?;
    event(tx, "stream.updated", value.id.to_string(), value)
}
pub(super) fn command(
    tx: &Transaction<'_>,
    id: CommandId,
    runner: RunnerId,
    epoch: u64,
) -> Result<RunnerCommand> {
    command_access(tx,id,runner,epoch,true)?;
    super::command_storage::load(tx,id)
}

// An ACK receipt deduplicates admission; it is not a permanent state snapshot.
// In particular, returning its old Accepted state after completion makes a
// recovering Runner publish start/progress forever against a terminal command.
fn acknowledgement_needs_admission(applied:bool,state:CommandState)->Result<bool> {
    if applied&&state==CommandState::Pending {
        return Err(StoreError::WorkState("An admitted command returned to pending; Factory lifecycle reconciliation is required"));
    }
    Ok(!applied&&state==CommandState::Pending)
}

fn require_agent_observation(kind: CommandKind, state: CommandState, phase: AgentPhase) -> Result<()> {
    if kind != CommandKind::RunAgent {
        return Err(StoreError::WorkState("Agent progress was sent for a non-agent command; do not retry this transition"));
    }
    match state {
        CommandState::Pending => return Err(StoreError::WorkState("Agent command is pending; acknowledge admission before publishing progress")),
        CommandState::Succeeded => return Err(StoreError::WorkState("Agent command already succeeded; reconcile its completed result through ACK")),
        CommandState::Failed => return Err(StoreError::WorkState("Agent command already failed; reconcile its completed result through ACK")),
        CommandState::Accepted => {},
    }
    if matches!(phase, AgentPhase::Succeeded | AgentPhase::Failed | AgentPhase::Interrupted) {
        return Err(StoreError::WorkState("Terminal agent phases must use result delivery, not progress observation"));
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/work/support/stateless_agent_observation_conflicts_name_the_rejected_transition.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/work/support/stateless_ack_replay_returns_current_completion_and_never_resurrects_cached_progress.rs"));
pub(super) fn save_command(tx: &Transaction<'_>, value: &RunnerCommand, state: &str) -> Result<()> {
    if super::command_storage::state_name(value.state)!=state {return Err(StoreError::WorkConflict);}
    super::command_storage::save(tx,value)?;
    event(tx, "command.updated", value.id.to_string(), value)
}

impl Store {
    pub(crate) fn require_intent_recovery_support(&self, runner: RunnerId, id: CommandId, epoch: u64, supported: bool) -> Result<()> {
        if supported { return Ok(()); }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        if is_intent_recovery(&command(&tx, id, runner, epoch)?) {
            return Err(StoreError::Invalid("Runner does not support intent recovery"));
        }
        Ok(())
    }
    pub(crate) fn require_merger_support(&self, runner: RunnerId, id: CommandId, epoch: u64,
        supported: bool, recovery: bool, checkout_repair: bool) -> Result<()> {
        if supported && recovery && checkout_repair { return Ok(()); }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let command = command(&tx, id, runner, epoch)?;
        if !checkout_repair && factory_protocol::project_sync::is_checkout_repair(&command) {
            return Err(StoreError::Invalid("Runner unterstützt die Integrator-Checkout-Reparatur nicht; Runner aktualisieren"));
        }
        if (!supported && command.agent_spec.as_ref().is_some_and(|s| s.role == MERGER_ROLE))
            || (!recovery && is_merger_recovery(&command)) {
            return Err(StoreError::Invalid("Runner does not support the Merger"));
        }
        Ok(())
    }
    pub(crate) fn require_direct_support(&self, runner: RunnerId, id: CommandId, epoch: u64, supported: bool) -> Result<()> {
        if supported { return Ok(()); }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let command = command(&tx, id, runner, epoch)?;
        let direct: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM directs WHERE stream_id=$1)",
            [command.stream_id.to_string()], |row| row.get(0))?;
        if direct { return Err(StoreError::Invalid("Runner does not support chats")); }
        Ok(())
    }
    pub fn require_context_planning_support(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        supported: bool,
    ) -> Result<()> {
        if supported {return Ok(());}
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let c = command(&tx, id, runner, epoch)?;
        if !supported
            && c.agent_spec
                .as_ref()
                .is_some_and(|s| s.profile.context_planning.is_some())
        {
            return Err(StoreError::Invalid(
                "Runner lacks context-planning-v1 capability",
            ));
        }
        Ok(())
    }
    /// Historical archive reads follow the immutable execution assignment, not
    /// a stream's later scheduling owner. The purge fence remains authoritative.
    pub(crate) fn require_archive_access(&self, runner: RunnerId, id: CommandId, epoch: u64) -> Result<()> {
        let mut db_lease=self.0.read().map_err(|_|StoreError::Internal)?;
        let db=db_lease.read_transaction().map_err(|_|StoreError::Internal)?;
        command_access(&db,id,runner,epoch,false)?;
        Ok(())
    }
    pub fn update_profile(&self, id: ProjectId, body: UpdateProfile) -> Result<Project> {
        super::knowledge::validate_plan(&body.profile)?;
        self.mutate(
            body.request_id,
            &format!("project.profile/{id}"),
            &body,
            |tx| {
                for text in [
                    &body.profile.toolchain,
                    &body.profile.start_command,
                    &body.profile.test_command,
                ] {
                    if text.len() > 2048
                        || text
                            .chars()
                            .any(|c| c.is_control() && c != '\n' && c != '\t')
                    {
                        return Err(StoreError::Invalid("Invalid execution profile text"));
                    }
                }
                if !body.profile.provider_id.is_empty() || !body.profile.model_id.is_empty() {
                    line(&body.profile.provider_id, 120)?;
                    line(&body.profile.model_id, 200)?;
                }
                let mut value=super::relational::load_project(tx,id)?;
                if value.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(value.revision));
                }
                value.profile = body.profile.clone();
                value.revision.0 = value
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                super::relational::save_project(tx,&value)?;
                event(tx, "project.updated", id.to_string(), &value)?;
                Ok(value)
            },
        )
    }

    pub fn observe_agent(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ObserveAgent,
    ) -> Result<RunnerCommand> {
        self.observe_agent_report(runner,id,ObserveAgentReport {
            ownership_epoch:body.ownership_epoch,progress:body.progress,recovery:None,
        })
    }

    pub fn observe_agent_report(&self, runner:RunnerId,id:CommandId,body:ObserveAgentReport) -> Result<RunnerCommand> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut value = command(&tx, id, runner, body.ownership_epoch)?;
        validate_agent(&value, &body.progress)?;
        if let Some((step, _)) = factory_protocol::directs::startup_step(Some(&body.progress)) {
            if factory_protocol::directs::accepts_startup_step(&value, step)
                && value.agent_progress.as_ref() != Some(&body.progress) {
                value.agent_progress = Some(body.progress);
                super::command_storage::progress(&tx, &value)?;
                event(&tx,"command.updated",value.id.to_string(),&value)?;
            }
            tx.commit()?;
            return Ok(value);
        }
        if matches!(value.state, CommandState::Succeeded | CommandState::Failed)
            && value.agent_progress.as_ref() == Some(&body.progress) && body.recovery.is_none() {
            // A response lost after an accepted observation is not new work.
            tx.commit()?;
            return Ok(value);
        }
        require_agent_observation(value.kind, value.state, body.progress.phase)?;
        let recovery=body.recovery.map(|a|serde_json::to_value(a).expect("unit action enum")
            .as_str().expect("action string").to_owned());
        let old:Option<String>=tx.query_row("SELECT action FROM command_recovery_actions WHERE command_id=$1",
            [id.to_string()],|r|r.get(0)).optional()?;
        if old!=recovery {
            if let Some(action)=&recovery {
                tx.execute("INSERT INTO command_recovery_actions(command_id,action) VALUES($1,$2)
                    ON CONFLICT(command_id) DO UPDATE SET action=excluded.action",
                    params![id.to_string(),action])?;
            } else {
                tx.execute("DELETE FROM command_recovery_actions WHERE command_id=$1",[id.to_string()])?;
            }
        }
        if body.progress.phase == AgentPhase::Starting && body.progress.summary == AGENT_START_GRANT
        {
            if super::controls::holds_execution(super::controls::load(&tx,value.stream_id)?.map(|control|control.state)) {
                return Err(StoreError::WorkBusy("Agent start is held by a stream control; reconcile the pause before requesting a start grant"));
            }
            if !super::agent_policy::permitted(&tx,&value)? {
                super::agent_policy::stop(&tx,&value)?;
                tx.commit()?;
                return Err(StoreError::Invalid("Agentenstart ohne freigegebenen auftragsbezogenen Auslöser gesperrt"));
            }
            if super::tasks::deletion_stop_requested(&tx, id)? {
                return Err(StoreError::WorkBusy("Intent deletion is stopping this command; wait for its stop reconciliation"));
            }
            if value.agent_progress.is_none() || factory_protocol::directs::startup_step(value.agent_progress.as_ref()).is_some() {
                super::checkpoints::pin_native_start(&tx, &value)?;
            }
        }
        if value.agent_progress.as_ref() != Some(&body.progress) || old!=recovery {
            let status = match body.progress.phase {
                AgentPhase::WaitingInput => StreamState::WaitingInput,
                AgentPhase::Unknown => StreamState::Blocked,
                _ => StreamState::Running,
            };
            let phase_changed=value.agent_progress.as_ref().map(|p|p.phase)!=Some(body.progress.phase);
            value.agent_progress = Some(body.progress);
            super::command_storage::progress(&tx,&value)?;
            if phase_changed || recovery.is_some() || old.is_some() {
                super::intent_state::observe(&tx,id)?;
            }
            super::intent_inputs::observe(&tx,&value)?;
            event(&tx,"command.updated",value.id.to_string(),&value)?;
            let mut owner = stream(&tx, value.stream_id)?;
            if owner.status != status {
                save_stream(&tx, &mut owner, status)?;
            }
        }
        tx.commit()?;
        Ok(value)
    }

}

include!("work/enqueue.rs");

impl Store {
    pub fn pending(&self, runner: RunnerId) -> Result<Vec<RunnerCommand>> {
        self.pending_with_direct_support(runner, true)
    }

    pub(crate) fn command_wakeup(&self, runner: RunnerId) -> std::sync::Arc<tokio::sync::Notify> {
        self.0.work_wakeups.channel(runner)
    }
    pub(crate) fn command_work_revision(&self,runner:RunnerId)->u64 {
        self.0.work_wakeups.revision(runner)
    }

    pub(crate) fn pending_with_direct_support(&self, runner: RunnerId, directs: bool) -> Result<Vec<RunnerCommand>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        // Reconcile the entire admitted working set. Only new admissions are
        // paged: accepted commands must never fill a global page forever and
        // make later reviews or Implementers invisible to the Runner.
        super::command_storage::select(&db,"WITH eligible AS (
             SELECT c.id,c.state,c.rowid,
                 EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id) AS chat,
                 EXISTS(SELECT 1 FROM validations v WHERE v.rework_id=c.id) AS rework
             FROM commands c JOIN streams s ON s.id=c.stream_id
             JOIN active_projects p ON p.id=s.project_id WHERE c.runner_id=$1
             AND (c.state='accepted' OR (c.state='pending' AND NOT p.paused))
             AND ($2 OR NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id))
             AND (c.state='accepted' OR NOT EXISTS(
                 SELECT 1 FROM command_agents a WHERE a.command_id=c.id AND a.provider_id=$3
                 AND NOT EXISTS(SELECT 1 FROM factory_model_settings f
                      JOIN live_automatic_runners l ON l.runner_id=c.runner_id
                     JOIN claude_runner_catalogs k ON k.runner_id=l.runner_id
                     JOIN claude_runner_models m ON m.runner_id=k.runner_id
                      WHERE f.id=1 AND f.claude_runner_id IS NOT NULL AND l.server_runner=0 AND l.seen_ms >= $4
                           AND k.verified_ms > 0 AND m.model_id=a.model_id))))
             SELECT id FROM eligible WHERE state='accepted' OR id IN (
                 SELECT id FROM eligible WHERE state='pending'
                 ORDER BY chat DESC,rework DESC,rowid NULLS FIRST,id LIMIT 16)
             ORDER BY CASE WHEN chat THEN 0 WHEN state='accepted' THEN 1 WHEN rework THEN 2 ELSE 3 END,
                 rowid NULLS FIRST,id",
             params![runner.to_string(), directs, factory_protocol::models::CLAUDE_AGENT_ACCESS, super::models::fresh_after()])
    }

    pub fn acknowledge(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: AckCommand,
    ) -> Result<RunnerCommand> {
        self.acknowledge_checked(runner,id,body,|_,_|Ok(()))
    }

    pub(crate) fn acknowledge_checked(
        &self,runner:RunnerId,id:CommandId,body:AckCommand,
        check:impl FnOnce(&Transaction<'_>,&RunnerCommand)->Result<()>,
    )->Result<RunnerCommand> {
        self.mutate_current(
            body.request_id,
            &format!("command.ack/{runner}/{id}"),
            &body,
            |tx,applied| {
                let mut value = command(tx, id, runner, body.ownership_epoch)?;
                check(tx,&value)?;
                if acknowledgement_needs_admission(applied,value.state)? {
                    if let Some(spec) = value.agent_spec.as_ref().filter(|spec|
                        spec.profile.provider_id == factory_protocol::models::CLAUDE_AGENT_ACCESS) {
                        if !super::models::claude_model_ready(tx, runner, &spec.profile.model_id)? {
                            return Err(StoreError::Invalid("Claude Agent benötigt den zugeordneten lokalen Runner und das ausgewählte Modell."));
                        }
                    }
                    super::tasks::require_no_publication_recovery(tx, stream(tx, value.stream_id)?.project_id)?;
                    if let Some(spec) = value.workspace_spec.as_ref().filter(|_| sync_first_turn(&value)) {
                        if spec.setup.as_ref().and_then(|s| sync_commit(&s.repository_source)).is_some() {
                            let scheduled_first: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduler_runs WHERE COALESCE(agent_id,prepare_id)=$1)",
                                [value.id.to_string()], |row| row.get(0))?;
                            let sync = super::project_sync::state(tx, spec.project_id)?;
                            if scheduled_first && sync.as_ref().is_none_or(|s|
                                !s.conflict.is_empty() || s.blocked.contains_key(&runner.to_string()))
                            {
                                return Err(StoreError::WorkConflict);
                            }
                        }
                    }
                    if let Some(setup) = value.workspace_spec.as_ref().and_then(|spec| spec.setup.as_ref())
                        .filter(|setup| setup.repository_source == CHECKPOINT_RETURN)
                    {
                        let owner = stream(tx, value.stream_id)?;
                        if !super::checkpoints::portable_return_is_current(tx, &owner, &setup.repository_path)? {
                            return Err(StoreError::WorkConflict);
                        }
                    }
                     if value.kind == CommandKind::RunAgent {
                         let owner=stream(tx,value.stream_id)?;
                         if let Some(agent) = &value.agent_spec {
                             if !agent.read_only && !super::checkpoints::offline_seed_is_current(tx, &owner)? {
                                 return Err(StoreError::WorkConflict);
                             }
                         }
                        super::token_budgets::admit(tx,owner.project_id,value.agent_spec.as_ref().map_or("",|a|a.role.as_str()))
                            .map_err(|e| match e { StoreError::Invalid(_) => StoreError::WorkConflict, other => other })?;
                    }
                    let paused:bool=tx.query_row("SELECT p.paused FROM active_projects p JOIN streams s ON s.project_id=p.id WHERE s.id=$1",[value.stream_id.to_string()],|r|r.get(0))?;if paused{return Err(StoreError::WorkConflict);}
                    // Directs and the Project Engineer are started by the user, not
                    // by the Factory scheduler. They neither need nor take its slots.
                    if is_implementer(&value) || uses_factory_session_slot(value.kind, value.agent_spec.as_ref().map(|a| (a.role.as_str(), a.read_only))) {
                        let owner=stream(tx,value.stream_id)?;
                        if !super::scheduler::capacity_available(tx, owner.project_id, Some(owner.id))? {
                            return Err(StoreError::WorkBusy("Factory session capacity is occupied; admission will be retried after a slot is released"));
                        }
                    }
                    value.state = CommandState::Accepted;
                    super::command_storage::save_observation(tx,&value)?;
                    event(tx,"command.updated",value.id.to_string(),&value)?;
                    let mut owner = stream(tx, value.stream_id)?;
                    save_stream(tx, &mut owner, StreamState::Running)?;
                }
                Ok(value)
            },
        )
    }

    pub fn require_target_git_support(&self, runner: RunnerId, id: CommandId, epoch: u64, supported: bool) -> Result<()> {
        if !supported {
            let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
            let tx = db.read_transaction()?;
            if command(&tx, id, runner, epoch)?.requires_target_git() {
                return Err(StoreError::WorkConflict);
            }
        }
        Ok(())
    }

    pub(crate) fn require_reviewed_publication_support(&self, runner: RunnerId, id: CommandId, epoch: u64, supported: bool) -> Result<()> {
        if !supported {
            let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
            let tx = db.read_transaction()?;
            if requires_reviewed_publication(&command(&tx, id, runner, epoch)?) {
                return Err(StoreError::WorkConflict);
            }
        }
        Ok(())
    }

    /// Check immutable command capabilities even for an idempotent acknowledgement replay.
    pub fn acknowledge_supported(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: AckCommand,
        lifecycle: bool,
    ) -> Result<RunnerCommand> {
        self.acknowledge_checked(runner,id,body,|_,command| {
            if !lifecycle && command.requires_session_lifecycle() {
                return Err(StoreError::WorkConflict);
            }
            Ok(())
        })
    }

    pub fn complete(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: CommandResult,
    ) -> Result<RunnerCommand> {
        let result = self.mutate(
            body.request_id,
            &format!("command.result/{runner}/{id}"),
            &body,
            |tx| {
                let mut value = command(tx, id, runner, body.ownership_epoch)?;
                let mut result = body.result.clone();
                if is_implementer(&value) {
                    normalize_implementation_result(&mut result);
                }
                if matches!(value.state, CommandState::Succeeded | CommandState::Failed) {
                    if value.result.as_ref() != Some(&result) {
                        return Err(StoreError::WorkConflict);
                    }
                    // A replayed completion is also a reconciliation point.
                    // Never replay completion side effects or touch a successor.
                    if let Some(direct) = super::workflow_storage::direct_by_stream(tx, value.stream_id)? {
                        if direct.current_command_id == Some(id) {
                            super::directs::reconcile_current(tx, &direct)?;
                            value = super::command_storage::load(tx, id)?;
                        }
                    }
                    return Ok(value);
                }
                if value.state != CommandState::Accepted {
                    return Err(StoreError::WorkState("Result delivery requires an accepted command; reconcile current command state through ACK"));
                }
                if super::termination::active(tx, value.stream_id)? {
                    return Err(StoreError::WorkBusy("Result delivery waits for runtime termination reconciliation"));
                }
                let control=super::controls::load(tx, value.stream_id)?;
                if control.as_ref().is_some_and(|c| {
                    c.state != PauseState::Released
                        && (c.proof.is_some() || c.state == PauseState::ResumeRequested)
                }) {
                    return Err(StoreError::WorkBusy("Result delivery waits for the current pause or resume observation"));
                }
                let lost_session = worker_session_lost(&Some(result.clone()));
                if lost_session {
                    if !worker_session_recovery_scope(&value) { return Err(StoreError::WorkConflict); }
                    // There is no native source left to compact or deliver into.
                    // Keep the queued input/history; the new context reconciles
                    // it instead of sending it a second time to the old ID.
                    super::compaction::native_context_lost(tx, id)?;
                    super::session_prompt_queue::seal_lost_source(tx, id)?;
                }
                if super::compaction::latest(tx, id)?.is_some_and(|v| !v.state.terminal()) {
                    return Err(StoreError::WorkBusy("Result delivery waits for the active compaction to finish"));
                }
                let stopped_chat=control.as_ref().is_some_and(|c|super::controls::confirmed_chat_stop(&value,c));
                if stopped_chat {
                    // Idle native session and empty inbox were confirmed for this
                    // command. Preserve queued inputs without claiming delivery.
                    super::session_prompt_queue::seal_lost_source(tx,id)?;
                    tx.execute("UPDATE session_interrupts SET settled=TRUE WHERE command_id=$1 AND NOT settled",
                        [id.to_string()])?;
                }
                super::session_prompt_queue::require_drained(tx, id)?;
                let ok = match (&value.kind, &result) {
                    (CommandKind::TargetGit, CommandOutput::TargetGit { git_summary, git_succeeded }) => {
                        line(git_summary, 1024)?;
                        *git_succeeded
                    }
                    (CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview, output) => {
                        super::reviews::validate(tx, &value, output)?
                    }
                    (CommandKind::Checkpoint, CommandOutput::Checkpoint { checkpoint }) => {
                        super::checkpoints::validate(checkpoint)?;
                        super::checkpoints::verify_bundle(tx, id, checkpoint)?;
                        true
                    }
                    (
                        CommandKind::Checkpoint,
                        CommandOutput::CheckpointError { checkpoint_error },
                    ) => {
                        line(checkpoint_error, 240)?;
                        false
                    }
                    (CommandKind::RunAgent, CommandOutput::Agent { agent }) => {
                        validate_agent(&value, agent)?;
                        if !matches!(
                            agent.phase,
                            AgentPhase::Succeeded | AgentPhase::Failed | AgentPhase::Interrupted
                        ) {
                            return Err(StoreError::WorkConflict);
                        }
                        if agent.phase == AgentPhase::Interrupted
                            && control.as_ref().is_none_or(|c| {
                                c.command_id != Some(id)
                                    || c.state != PauseState::SessionInterrupted
                            })
                        {
                            return Err(StoreError::WorkConflict);
                        }
                        value.agent_progress = Some(agent.clone());
                        agent.phase == AgentPhase::Succeeded
                    }
                    (CommandKind::CheckOpenCode, CommandOutput::OpenCode(status)) => {
                        matches!(status, OpenCodeStatus::Ready { .. })
                    }
                    (CommandKind::PrepareWorkspace, CommandOutput::Workspace { workspace }) => {
                        if value.workspace_spec.as_ref().and_then(|s| s.checkpoint.as_ref())
                            .is_some_and(|c| c.commit != workspace.base_commit) {
                            return Err(StoreError::WorkConflict);
                        }
                        if !valid_workspace_result(&value, workspace) {
                            return Err(StoreError::Invalid("Invalid workspace result"));
                        }
                        true
                    }
                    (
                        CommandKind::PrepareWorkspace,
                        CommandOutput::WorkspaceError { workspace_error },
                    ) => {
                        line(workspace_error, 240)?;
                        false
                    }
                    _ => return Err(StoreError::Invalid("Result does not match command kind")),
                };
                value.state = if ok {
                    CommandState::Succeeded
                } else {
                    CommandState::Failed
                };
                value.result = Some(result);
                if implementation_complete(&value) {
                    super::session_prompt_queue::require_delivered(tx,id)?;
                }
                if value.kind == CommandKind::PrepareWorkspace
                    && factory_protocol::directs::startup_step(value.agent_progress.as_ref()).is_some() {
                    value.agent_progress = None;
                }
                super::controls::completed(tx, &value)?;
                super::questions::close(tx, id)?;
                super::command_storage::save_result(tx,&value)?;
                super::intent_inputs::observe(tx,&value)?;
                event(tx,"command.updated",value.id.to_string(),&value)?;
                if ok {
                    super::validation::completed(tx, &value)?;
                }
                let mut owner = stream(tx, value.stream_id)?;
                let manually_held = super::manual_sessions::held(tx, value.stream_id)?;
                if !ok && !manually_held && is_implementer(&value) && !value.requires_target_git()
                    && matches!(&value.result, Some(CommandOutput::Agent { agent }) if workspace_identity_failure(&agent.summary))
                {
                    super::tasks::recover_missing_worktree(tx, &owner, &value)?;
                }
                let merger = value.agent_spec.as_ref().is_some_and(|spec| spec.role == MERGER_ROLE)
                    && !factory_protocol::project_sync::is_checkout_repair(&value);
                let approved_publication = value.agent_spec.as_ref().is_some_and(|spec| spec.role == APPROVED_PUBLICATION_ROLE);
                  let snapshot_retry = review_snapshot_retry_pending(&value)
                    && !super::validation::legacy_dirty_checkout(&value)
                    && tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduler_runs WHERE agent_id=$1)",
                        [value.id.to_string()], |r| r.get::<_, bool>(0))?;
                 let reviewed_merge = merger && super::merger::reviewed_source(tx, &value)?.is_some();
                let publication_blocked = command_publication_blocked(&value)
                    || ((merger || approved_publication) && (!ok || !matches!(&value.result, Some(CommandOutput::Agent { agent })
                        if publication_was_confirmed(&agent.summary))));
                if merger || approved_publication {
                    let (state, note) = if publication_blocked {
                        if approved_publication || reviewed_merge {
                            (TicketState::IntegrationRetry, INTEGRATION_RETRY_NOTE)
                        } else {
                            (TicketState::RecoveryQueued, "Übernahme nicht abgeschlossen; der geprüfte Stand bleibt erhalten.")
                        }
                    } else {
                        (TicketState::Done, "Ergebnis auf dem Zielbranch bestätigt.")
                    };
                    super::tasks::set_publication_state(tx, &owner, value.id, state, note)?;
                } else if publication_blocked && !manually_held {
                    super::tasks::block_unpublished_intents(
                        tx, &owner, value.id,
                        snapshot_retry,
                    )?;
                } else if !manually_held && session_stopped_without_result(&value.result) {
                    super::tasks::set_publication_state(tx, &owner, value.id, TicketState::RecoveryQueued,
                        "OpenCode-Session ohne Ergebnis gestoppt; Arbeitsstand bleibt erhalten.")?;
                }
                 if publication_blocked && !manually_held && !(snapshot_retry || approved_publication || reviewed_merge) {
                     if let Some(reason) = super::merger::publication_attention_reason(tx, &value)? {
                        super::desktop::require_execution_attention(tx, &owner, value.id, reason)?;
                    }
                }
                if !ok {
                    super::desktop::report_mcp_blocker(tx, &owner, &value)?;
                }
                let exported_result = value.kind == CommandKind::Checkpoint
                    && super::checkpoints::load(tx, id)?.is_some_and(|spec| spec.project_result.is_some());
                save_stream(
                    tx,
                    &mut owner,
                    if stopped_chat {
                        StreamState::Idle
                    } else if exported_result {
                        // Export is maintenance on an already completed agent result.
                        StreamState::Review
                    } else if publication_blocked && !(snapshot_retry || approved_publication || reviewed_merge) {
                        StreamState::Blocked
                    } else if ok {
                        if matches!(
                            value.kind,
                            CommandKind::RunAgent | CommandKind::ReviewCheckpoint
                        ) {
                            StreamState::Review
                        } else {
                            StreamState::Idle
                        }
                    } else {
                        StreamState::Blocked
                    },
                )?;
                super::directs::completed(tx, &value)?;
                Ok(value)
            },
        );
        result
    }
}

fn continuation_profile_matches(
    previous: &ExecutionProfile, next: &ExecutionProfile,
    selected: Option<&factory_protocol::models::ModelSelection>,
) -> bool {
    let mut previous = previous.clone();
    if let Some(model) = selected {
        super::models::apply(&mut previous, model);
        previous.reasoning_variant = next.reasoning_variant.clone();
    }
    previous == *next
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/work/support/stateless_rework_admits_session_model_override_without_relaxing_profile_checks.rs"));

pub(super) fn can_continue_after(parent: &RunnerCommand, recover_failed: bool) -> bool {
    parent.state == CommandState::Succeeded || (parent.state == CommandState::Failed
        && (session_stopped_without_result(&parent.result)
            || matches!(&parent.result, Some(CommandOutput::Agent { agent })
                if agent.phase == AgentPhase::Interrupted || (recover_failed && agent.phase == AgentPhase::Failed))))
}

fn continuation_requires_archive(
    parent: &RunnerCommand, intent_recovery: bool, manual_turn: bool, deferred: bool,
) -> bool {
    let failed_implementation = intent_recovery && parent.state==CommandState::Failed
        && is_implementer(parent) && !parent.requires_target_git()
        && parent.agent_spec.as_ref().is_some_and(|spec|!spec.read_only);
    let queued_discussion_reply=manual_turn && parent.state==CommandState::Succeeded
        && parent.agent_spec.as_ref().is_some_and(|spec|spec.discussion);
    !(failed_implementation || queued_discussion_reply || deferred
        || factory_protocol::interactive::background_archive(parent))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/work/support/stateless_failed_implementer_continuation_does_not_wait_for_archive_delivery.rs"));

pub(crate) use factory_core::absolute_runner_path;

fn validate_agent(command: &RunnerCommand, progress: &AgentProgress) -> Result<()> {
    let id = command.id;
    if progress.session_id != command.session_id()
        || progress.message_id != agent_message_id(id)
        || progress.summary.len() > 32768
    {
        return Err(StoreError::Invalid("Invalid agent progress"));
    }
    Ok(())
}
