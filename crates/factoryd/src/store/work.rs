use super::*;

#[test]
fn stateless_runner_inbox_pages_only_new_work_not_already_accepted_commands() {
    let source=include_str!("work.rs");
    let inbox=source.split("\n    pub(crate) fn pending_with_direct_support(").nth(1).unwrap()
        .split("pub fn acknowledge(").next().unwrap();
    assert!(inbox.contains("WHERE state='accepted' OR id IN ("));
    let pending=inbox.split("OR id IN (").nth(1).unwrap().split("LIMIT 16)").next().unwrap();
    assert!(pending.contains("WHERE state='pending'"));
    assert_eq!(inbox.matches("LIMIT 16").count(),1,
        "Sixteen historical accepted turns must not hide a new Review or Implementer");
    assert!(!inbox.contains("c.id LIMIT 16"));
    let validation=include_str!("validation.rs");
    let controller=validation.split("fn controller(").nth(1).unwrap()
        .split("pub(super) fn retry(").next().unwrap();
    assert!(controller.contains("controller_lifecycle::runner_online(tx,source.runner_id)?"),
        "An offline implementation owner must not pin fresh Reviews to an unavailable Runner");
}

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

#[test]
fn stateless_chat_starts_without_factory_workspace_preparation() {
    assert!(!requires_prepared_workspace(factory_protocol::directs::ROLE));
    assert!(!requires_prepared_workspace(factory_protocol::releases::AGENT_ROLE));
    for role in ["orchestrator", "orchestrator-question", "orchestrator-memory"] {
        assert!(!requires_prepared_workspace(role));
        assert!(!requires_synced_runner_receipt(role));
    }
    for role in ["", "implementer", "reviewer", MERGER_ROLE] {
        assert!(requires_prepared_workspace(role), "{role}: Factory execution retains workspace preparation");
    }
    let source = include_str!("directs.rs");
    let admission = source.split("let turn = Turn { request_id: Some(body.request_id)").nth(1).unwrap()
        .split("event(tx, \"direct.prompted\"").next().unwrap();
    assert!(admission.contains("enqueue_turn(tx, &mut direct, turn)?"));
    assert!(!admission.contains("prepare_turn("));
    assert!(!admission.contains("save_direct_pending_turn("));
}

fn valid_workspace_result(command: &RunnerCommand, workspace: &Workspace) -> bool {
    let Some(spec) = command.workspace_spec.as_ref() else { return false; };
    let valid_base = if factory_protocol::directs::uses_checkout(command) {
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

#[test]
fn stateless_chat_workspace_receipt_has_no_head_or_automatic_sync_dependency() {
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"prepare_workspace","state":"accepted","created_unix_ms":1,
        "workspace_spec":{"project_id":ProjectId::new(),"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,
            "base_branch":"main"}
    })).unwrap();
    let mut workspace = Workspace { path:"/existing/checkout".into(),
        branch:factory_protocol::directs::CHECKOUT_WORKSPACE.into(), base_commit:String::new() };
    assert!(valid_workspace_result(&command, &workspace));
    assert!(!sync_first_turn(&command));
    workspace.base_commit = "a".repeat(40);
    assert!(!valid_workspace_result(&command, &workspace), "Chat cannot produce a Git snapshot receipt");
    command.workspace_spec.as_mut().unwrap().branch = "factory/work".into();
    workspace.branch = "factory/work".into();
    assert!(valid_workspace_result(&command, &workspace));
    workspace.base_commit.clear();
    assert!(!valid_workspace_result(&command, &workspace), "Implementations still require a verified Git base");
}

#[test]
fn stateless_manual_workspace_admission_does_not_depend_on_automatic_runner_sync() {
    for role in [factory_protocol::directs::ROLE, factory_protocol::releases::AGENT_ROLE] {
        assert!(!requires_synced_runner_receipt(role));
    }
    for role in ["", "implementer", MERGER_ROLE] {
        assert!(requires_synced_runner_receipt(role));
    }
}

#[test]
fn stateless_automatic_maintenance_starts_a_fresh_native_turn_context() {
    assert!(scoped_merger_prompt(&format!("{PROJECT_MERGER_PREFIX}{}", "a".repeat(40))));
    assert!(scoped_merger_prompt(&format!("{PERSONAL_MERGER_PREFIX}1 base source")));
    assert!(!scoped_merger_prompt("Continue an interactive Merger conversation"));
}

fn uses_factory_session_slot(kind: CommandKind, agent: Option<(&str, bool)>) -> bool {
    kind == CommandKind::RunAgent && agent.is_some_and(|(role, read_only)|
        !read_only && !INDEPENDENT_SESSION_ROLES.contains(&role))
}

#[test]
fn stateless_directs_do_not_need_a_factory_session_slot() {
    for role in [factory_protocol::directs::ROLE, MERGER_ROLE] {
        assert!(!uses_factory_session_slot(CommandKind::RunAgent, Some((role, false))));
    }
    assert!(!uses_factory_session_slot(CommandKind::PrepareWorkspace, None));
    assert!(!uses_factory_session_slot(CommandKind::RunAgent, Some(("reviewer", true))));
    for role in ["", "implementer"] {
        assert!(uses_factory_session_slot(CommandKind::RunAgent, Some((role, false))));
    }
}

/// Only an unstarted, fresh workspace/implementation can follow a newer sync
/// head by starting over. Continuations and delivery jobs own an existing
/// worktree (and possibly a reviewed snapshot), not the latest project checkout.
pub(super) fn sync_first_turn(command: &RunnerCommand) -> bool {
    if command.requires_target_git() || factory_protocol::directs::uses_checkout(command)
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
    let value=super::command_storage::load(tx,id)?;
    if super::input_purges::requested(tx, value.session_root())? {
        return Err(StoreError::SessionPurging);
    }
    let owner = stream(tx, value.stream_id)?;
    if value.runner_id != runner
        || owner.runner_id != runner
        || value.ownership_epoch != epoch
        || owner.ownership_epoch != epoch
    {
        return Err(StoreError::WorkOwnership("Command or stream ownership changed; wait for the current runner assignment and epoch"));
    }
    Ok(value)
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

#[test]
fn stateless_agent_observation_conflicts_name_the_rejected_transition() {
    assert!(require_agent_observation(CommandKind::RunAgent, CommandState::Accepted, AgentPhase::Running).is_ok());
    for (state, expected) in [(CommandState::Pending,"pending"),
        (CommandState::Succeeded,"already succeeded"),(CommandState::Failed,"already failed")] {
        assert!(matches!(require_agent_observation(CommandKind::RunAgent,state,AgentPhase::Starting),
            Err(StoreError::WorkState(reason)) if reason.contains(expected)));
    }
    for phase in [AgentPhase::Succeeded, AgentPhase::Failed, AgentPhase::Interrupted] {
        assert!(matches!(require_agent_observation(CommandKind::RunAgent,CommandState::Accepted,phase),
            Err(StoreError::WorkState(reason)) if reason.contains("result delivery")));
    }
    assert!(matches!(require_agent_observation(CommandKind::PrepareWorkspace,CommandState::Accepted,AgentPhase::Starting),
        Err(StoreError::WorkState(reason)) if reason.contains("non-agent")));
}

#[test]
fn stateless_ack_replay_returns_current_completion_and_never_resurrects_cached_progress() {
    for state in [CommandState::Accepted, CommandState::Succeeded, CommandState::Failed] {
        assert!(!acknowledgement_needs_admission(true,state).unwrap());
        assert!(!acknowledgement_needs_admission(false,state).unwrap());
    }
    assert!(acknowledgement_needs_admission(false,CommandState::Pending).unwrap());
    assert!(acknowledgement_needs_admission(true,CommandState::Pending).is_err());
    let body=AckCommand {request_id:RequestId::new(),ownership_epoch:1};
    let fingerprint=super::mutation::fingerprint("command.ack/runner/command",&body).unwrap();
    assert_ne!(fingerprint,super::mutation::fingerprint("command.ack/runner/other",&body).unwrap());
    assert_ne!(fingerprint,super::mutation::fingerprint("command.ack/runner/command",
        &AckCommand {ownership_epoch:2,..body}).unwrap());
}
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
    pub(crate) fn require_merger_support(&self, runner: RunnerId, id: CommandId, epoch: u64, supported: bool, recovery: bool) -> Result<()> {
        if supported && recovery { return Ok(()); }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let command = command(&tx, id, runner, epoch)?;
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
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let value=super::command_storage::load(&db,id)?;
        if value.runner_id!=runner || value.ownership_epoch!=epoch {
            return Err(StoreError::WorkOwnership("Archive belongs to a different execution assignment"));
        }
        if super::input_purges::requested(&db,value.session_root())? {
            return Err(StoreError::SessionPurging);
        }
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
        if let Some(action)=&recovery {
            tx.execute("INSERT INTO command_recovery_actions(command_id,action) VALUES($1,$2)
                ON CONFLICT(command_id) DO UPDATE SET action=excluded.action",
                params![id.to_string(),action])?;
        } else {
            tx.execute("DELETE FROM command_recovery_actions WHERE command_id=$1",[id.to_string()])?;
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
            value.agent_progress = Some(body.progress);
            super::command_storage::save_observation(&tx,&value)?;
            super::intent_inputs::observe(&tx,&value)?;
            event(&tx,"command.updated",value.id.to_string(),&value)?;
            let mut owner = stream(&tx, value.stream_id)?;
            save_stream(&tx, &mut owner, status)?;
        }
        tx.commit()?;
        Ok(value)
    }

    pub fn create_stream(&self, body: CreateStream) -> Result<Workstream> {
        if body.runner_id==super::factory_merger::actor() {
            return Err(StoreError::Invalid("Factory-Merger über den Projekt-Merger-Tab verwenden"));
        }
        self.mutate(body.request_id, "stream.create", &body, |tx| {
            Self::create_stream_in(tx, &body)
        })
    }
    pub(super) fn create_stream_in(
        tx: &Transaction<'_>,
        body: &CreateStream,
    ) -> Result<Workstream> {
        line(&body.goal, 240)?;
        if body.ticket_ids.len() > 100 {
            return Err(StoreError::Invalid("Too many tickets"));
        }
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
            [body.project_id.to_string()],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound);
        }
        let mut unique = std::collections::HashSet::new();
        for id in &body.ticket_ids {
            if !unique.insert(*id) {
                return Err(StoreError::Invalid("Duplicate ticket"));
            }
        }
        let mut selected=std::collections::BTreeMap::new();
        if !body.ticket_ids.is_empty() {
            super::runner_identities::require_intents(tx,body.runner_id)?;
            let placeholders=(1..=body.ticket_ids.len()).map(|i|format!("${i}")).collect::<Vec<_>>().join(",");
            let values=body.ticket_ids.iter().map(|id|pg::ToValue::to_value(&id.to_string())).collect::<Vec<_>>();
            let mut statement=tx.prepare(&format!("SELECT t.id,t.project_id,t.draft,
                EXISTS(SELECT 1 FROM stream_tickets st WHERE st.ticket_id=t.id)
                FROM tickets t WHERE t.id IN ({placeholders})
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)"))?;
            for row in statement.query_map(values,|r|Ok((r.get::<_,String>(0)?,
                r.get::<_,String>(1)?,r.get::<_,bool>(2)?,r.get::<_,bool>(3)?)))? {
                let (id,project,draft,assigned)=row?;
                selected.insert(id,(project,draft,assigned));
            }
        }
        for id in &body.ticket_ids {
            let (project,draft,assigned)=selected.get(&id.to_string()).ok_or(StoreError::NotFound)?;
            if *draft {
                return Err(StoreError::Invalid(
                    "Entwurf muss zuerst freigegeben werden",
                ));
            }
            if project != &body.project_id.to_string() {
                return Err(StoreError::Invalid("Ticket does not belong to project"));
            }
            if *assigned {
                return Err(StoreError::WorkConflict);
            }
        }
        // Linking active Intents reserves capacity even before the first
        // command exists. Fence this admission too, including the public API.
        if !body.ticket_ids.is_empty()
            && !super::scheduler::capacity_available(tx, body.project_id, None)? {
            return Err(StoreError::WorkConflict);
        }
        let id = StreamId::new();
        let value = Workstream {
            checkpoint: None,
            id,
            project_id: body.project_id,
            revision: Revision(1),
            goal: body.goal.clone(),
            runner_id: body.runner_id,
            ownership_epoch: 1,
            branch: format!("factory/{id}"),
            ticket_ids: body.ticket_ids.clone(),
            status: StreamState::Idle,
            created_unix_ms: super::super::unix_ms(),
        };
        super::relational::save_stream(tx,&value)?;
        for ticket in &value.ticket_ids {
            tx.execute(
                "INSERT INTO stream_tickets(ticket_id,stream_id) VALUES($1,$2)",
                params![ticket.to_string(), id.to_string()],
            )?;
        }
        event(tx, "stream.created", id.to_string(), &value)?;
        Ok(value)
    }

    pub fn enqueue(&self, id: StreamId, body: EnqueueCommand) -> Result<RunnerCommand> {
        if matches!(
            body.kind,
            CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview | CommandKind::TargetGit
        ) {
            return Err(StoreError::Invalid("Command requires a review or orchestrated Git plan"));
        }
        self.mutate(
            body.request_id,
            &format!("stream.enqueue/{id}"),
            &body,
            |tx| {
                let command=Self::enqueue_in(tx,id,&body,None,false)?;
                if command.kind==CommandKind::RunAgent {
                    event(tx,"agent.user_requested",command.id.to_string(),&())?;
                }
                Ok(command)
            },
        )
    }

    pub fn continue_agent(&self, id: StreamId, body: ContinueAgent) -> Result<RunnerCommand> {
        self.mutate(
            body.request_id,
            &format!("stream.continue/{id}"),
            &body,
            |tx| {
                let previous=super::command_storage::load(tx,body.previous_command_id)?;
                if previous.agent_spec.as_ref().is_some_and(|s|factory_agent_name(&s.role).is_some()) {
                    return Err(StoreError::Invalid("Factory agents do not accept direct prompts"));
                }
                let command=Self::enqueue_in(
                    tx,
                    id,
                    &EnqueueCommand {
                        request_id: body.request_id,
                        expected_revision: body.expected_revision,
                        kind: CommandKind::RunAgent,
                        prompt: Some(body.prompt.clone()),
                    },
                    Some(body.previous_command_id),
                    false,
                )?;
                event(tx,"agent.user_requested",command.id.to_string(),&())?;
                Ok(command)
            },
        )
    }

    pub(super) fn enqueue_in(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &EnqueueCommand,
        previous: Option<CommandId>,
        supervised: bool,
    ) -> Result<RunnerCommand> {
        Self::enqueue_role(
            tx,
            id,
            body,
            previous,
            if supervised { "supervisor" } else { "" },
        )
    }

    pub(super) fn enqueue_project_setup(tx: &Transaction<'_>, owner: &Workstream, project: &Project,
        request_id: RequestId) -> Result<RunnerCommand> {
        let workspace = WorkspaceSpec { project_id: project.id, branch: owner.branch.clone(), base_branch: project.base_branch.clone(),
            setup: project.setup.clone(), checkpoint: None, target_git: None };
        Self::enqueue_with_result_origin(tx, owner.id, &EnqueueCommand { request_id,
            expected_revision: owner.revision, kind: CommandKind::PrepareWorkspace, prompt: None },
            None, "", None, None, None, None, false, false, false, Some(&workspace), false, None)
    }

    pub(super) fn enqueue_workspace_retry(tx: &Transaction<'_>, owner: &Workstream,
        source: &RunnerCommand, request_id: RequestId) -> Result<RunnerCommand> {
        let workspace = source.workspace_spec.as_ref().ok_or(StoreError::WorkConflict)?;
        if source.kind != CommandKind::PrepareWorkspace || source.state != CommandState::Failed
            || source.stream_id != owner.id || source.runner_id != owner.runner_id
            || source.ownership_epoch != owner.ownership_epoch
            || workspace.project_id != owner.project_id || workspace.branch != owner.branch {
            return Err(StoreError::WorkConflict);
        }
        // The journal pins this preparation already. A newer shared main must
        // not replace its plan or require a new project-sync receipt to resume it.
        Self::enqueue_with_result_origin(tx, owner.id, &EnqueueCommand {
            request_id, expected_revision: owner.revision,
            kind: CommandKind::PrepareWorkspace, prompt: None,
        }, None, "", None, None, None, None, false, false, false, Some(workspace), false,
            source.intent_key.as_deref())
    }
    pub(super) fn enqueue_role(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &EnqueueCommand,
        previous: Option<CommandId>,
        role: &str,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_model(tx, id, body, previous, role, None)
    }

    pub(super) fn enqueue_with_model(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &EnqueueCommand,
        previous: Option<CommandId>,
        role: &str,
        pinned: Option<&factory_protocol::models::ModelSelection>,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_pins(tx, id, body, previous, role, pinned, None, None, false, None)
    }

    pub(super) fn enqueue_with_pins(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &EnqueueCommand,
        previous: Option<CommandId>,
        role: &str,
        pinned: Option<&factory_protocol::models::ModelSelection>,
        integrations: Option<(&super::skills::SkillProfile, &McpProfile)>,
        target_git: Option<TargetGitPlan>,
        verbatim: bool,
        intent_key: Option<&str>,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_result_origin(tx, id, body, previous, role, pinned, integrations, target_git, None, verbatim, false, false, None, false, intent_key)
    }

    pub(super) fn enqueue_reviewed_delivery(
        tx: &Transaction<'_>, owner: &Workstream, body: &EnqueueCommand,
        model: Option<&factory_protocol::models::ModelSelection>,
        source: &RunnerCommand,
        intent_key: &str,
    ) -> Result<RunnerCommand> {
        let workspace = source.workspace_spec.as_ref().ok_or(StoreError::Invalid("Reviewed workspace is missing"))?;
        if !implementation_complete(source) || source.stream_id != owner.id || source.runner_id != owner.runner_id
            || source.ownership_epoch != owner.ownership_epoch || workspace.project_id != owner.project_id
        {
            return Err(StoreError::WorkConflict);
        }
        Self::enqueue_with_result_origin(tx, owner.id, body, None, MERGER_ROLE, model,
            Some((&Default::default(), &McpProfile::default())), None, None, model.is_none(), false, false, Some(workspace), false,
            source.intent_key.as_deref().or(Some(intent_key)))
    }

    pub(super) fn enqueue_personal_merger(
        tx: &Transaction<'_>, owner: &Workstream, body: &EnqueueCommand,
        model: &factory_protocol::models::ModelSelection, prepare: &RunnerCommand,
    ) -> Result<RunnerCommand> {
        let workspace = prepare.workspace_spec.as_ref().ok_or(StoreError::WorkConflict)?;
        if prepare.stream_id != owner.id || prepare.runner_id != owner.runner_id
            || prepare.ownership_epoch != owner.ownership_epoch || workspace.project_id != owner.project_id {
            return Err(StoreError::WorkConflict);
        }
        let mut profile=super::relational::load_project(tx,owner.project_id)?.profile;
        super::models::apply(&mut profile,model);
        let mut previous=super::command_storage::select(tx,"SELECT c.id FROM project_mergers m JOIN commands c ON c.id=m.command_id
            JOIN archive_status a ON a.command_id=c.id AND a.final_scan_complete
            WHERE m.stream_id=$1 AND c.state IN ('succeeded','failed')",
            [owner.id.to_string()])?.pop();
        if let Some(command) = &previous {
            let selected = super::session_options::model(tx,command.session_root())?;
            if !command.agent_spec.as_ref().is_some_and(|spec| {
                let mut prior = spec.profile.clone();
                if let Some(model) = &selected {super::models::apply(&mut prior,model);}
                prior == profile
            }) {previous=None;}
        }
        if let Some(command)=&previous {
            // Conflict jobs have a distinct Intent/branch scope. Never carry
            // their native history to the next project-wide Merger turn.
            if personal_merger(command).is_some() || body.prompt.as_deref().is_some_and(scoped_merger_prompt)
                || super::sessions::closed(tx,command.session_root())? {previous=None;}
        }
        Self::enqueue_with_result_origin(tx, owner.id, body, previous.map(|c|c.id), MERGER_ROLE, Some(model),
            Some((&Default::default(), &McpProfile::default())), None, None, false, false, false, Some(workspace), false, None)
    }

    pub(super) fn enqueue_manual_turn(
        tx: &Transaction<'_>, id: StreamId, body: &EnqueueCommand, previous: CommandId,
        pinned: &factory_protocol::models::ModelSelection,
        integrations: (&super::skills::SkillProfile, &McpProfile),
        deferred: bool,
        intent_key: &str,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_result_origin(tx, id, body, Some(previous), "", Some(pinned), Some(integrations), None, None, true, !deferred, true, None, deferred, Some(intent_key))
    }

    pub(super) fn enqueue_intent_recovery(
        tx: &Transaction<'_>, id: StreamId, body: &EnqueueCommand, previous: Option<CommandId>,
        pinned: Option<&factory_protocol::models::ModelSelection>,
        integrations: (&super::skills::SkillProfile, &McpProfile),
        intent_key: &str,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_result_origin(tx, id, body, previous, "", pinned, Some(integrations), None, None, true, true, false, None, false, Some(intent_key))
    }

    pub(super) fn enqueue_portable_result(
        tx: &Transaction<'_>, owner: &Workstream, origin: ProjectCheckpointOrigin,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_result_origin(tx, owner.id, &EnqueueCommand {
            request_id: RequestId::new(), expected_revision: owner.revision,
            kind: CommandKind::Checkpoint, prompt: None,
        }, None, "", None, None, None, Some(origin), false, false, false, None, false, None)
    }

    pub(super) fn enqueue_portable_return(
        tx: &Transaction<'_>, owner: &Workstream, path: &str,
    ) -> Result<RunnerCommand> {
        let mut command = Self::enqueue_in(tx, owner.id, &EnqueueCommand {
            request_id: RequestId::new(), expected_revision: owner.revision,
            kind: CommandKind::PrepareWorkspace, prompt: None,
        }, None, false)?;
        let spec = command.workspace_spec.as_mut().ok_or(StoreError::Internal)?;
        let setup = spec.setup.as_mut().ok_or(StoreError::Internal)?;
        setup.repository_source = CHECKPOINT_RETURN.into();
        setup.repository_path = path.into();
        spec.branch = spec.base_branch.clone();
        save_command(tx, &command, "pending")?;
        Ok(command)
    }

    fn enqueue_with_result_origin(
        tx: &Transaction<'_>, id: StreamId, body: &EnqueueCommand, previous: Option<CommandId>,
        role: &str, pinned: Option<&factory_protocol::models::ModelSelection>,
        integrations: Option<(&super::skills::SkillProfile, &McpProfile)>,
        target_git: Option<TargetGitPlan>, result_origin: Option<ProjectCheckpointOrigin>, verbatim: bool,
        intent_recovery: bool, manual_turn: bool, reviewed_workspace: Option<&WorkspaceSpec>, deferred: bool,
        intent_key: Option<&str>,
    ) -> Result<RunnerCommand> {
        if super::factory_orchestrator::is_role(role) {
            if previous.is_some() {
                return Err(StoreError::Invalid("Orchestrator evaluations use fresh Factory sessions"));
            }
            return super::factory_orchestrator::enqueue(tx, id, body, role, pinned);
        }
        if role == factory_protocol::releases::AGENT_ROLE {
            return Err(StoreError::Invalid("Der Projekt-Engineer wurde entfernt. Bitte einen neuen Chat öffnen."));
        }
        let direct = factory_protocol::directs::is_manual_role(role);
        let chat = role == factory_protocol::directs::ROLE;
        let project_merger=role==MERGER_ROLE && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_mergers WHERE stream_id=$1)",[id.to_string()],|r|r.get::<_,bool>(0))?;
        let publication = role == MERGER_ROLE
            && body.prompt.as_deref().is_some_and(|prompt| prompt.starts_with(DIRECT_MERGE_PREFIX));
        let supervised = !role.is_empty() && !direct && role != MERGER_ROLE && !publication;
        let mut owner = stream(tx, id)?;
        if owner.runner_id==super::factory_merger::actor() && !project_merger {
            return Err(StoreError::Invalid("Factory-Merger über den Projekt-Merger-Tab verwenden"));
        }
        if super::manual_sessions::held(tx, id)? != manual_turn {
            return Err(StoreError::WorkConflict);
        }
        if super::draft_resets::retired(tx, owner.id)? {
            return Err(StoreError::WorkConflict);
        }
        if !chat { super::tasks::require_no_publication_recovery(tx, owner.project_id)?; }
        if !direct && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM directs WHERE stream_id=$1)",
            [id.to_string()], |row| row.get::<_, bool>(0),
        )? {
            return Err(StoreError::WorkConflict);
        }
        let return_stream: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM commands c
            JOIN command_workspaces w ON w.command_id=c.id WHERE c.stream_id=$1 AND w.setup_source=$2)",
            params![id.to_string(), CHECKPOINT_RETURN], |row| row.get(0))?;
        if return_stream {
            return Err(StoreError::WorkConflict);
        }
        if body.kind == CommandKind::RunAgent {
            if previous.is_some() && !project_merger && !chat && published_worktree(tx, id)? {
                return Err(StoreError::Invalid("Start a new session from the target branch after publication"));
            }
            if !supervised && !publication && role != MERGER_ROLE && super::validation::awaiting(tx, id)? {
                return Err(StoreError::WorkConflict);
            }
            if !publication {
                super::token_budgets::admit(tx, owner.project_id, role)?;
            }
        }
        let paused: bool = tx.query_row(
            "SELECT paused FROM active_projects WHERE id=$1",
            [owner.project_id.to_string()],
            |r| r.get(0),
        )?;
        // Accept Chat prompts durably while paused. Pending commands are picked
        // up only after resume; no workspace preparation is needed for a Chat.
        if paused && !chat && !(direct && body.kind == CommandKind::PrepareWorkspace) {
            return Err(StoreError::WorkConflict);
        }
        if super::termination::active(tx, id)? {
            return Err(StoreError::WorkConflict);
        }
        if !supervised {
            let reserved: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM supervisor_policies WHERE stream_id=$1 UNION ALL SELECT 1 FROM orchestrators WHERE stream_id=$1 UNION ALL SELECT 1 FROM validation_controllers WHERE stream_id=$1)",
                [id.to_string()],
                |r| r.get(0),
            )?;
            if reserved {
                return Err(StoreError::WorkConflict);
            }
        }
        if owner.revision != body.expected_revision {
            return Err(StoreError::RevisionConflict(owner.revision));
        }
        if super::controls::load(tx, id)?.is_some_and(|c| c.state != PauseState::Released) {
            return Err(StoreError::WorkConflict);
        }
        let busy: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))", [id.to_string()], |r| r.get(0))?;
        if busy && !deferred {
            return Err(StoreError::WorkConflict);
        }
        let mut workspace_spec = if chat {
            let project = super::relational::load_project(tx, owner.project_id)?;
            Some(super::directs::chat_workspace(&project))
        } else if let Some(workspace) = reviewed_workspace {
            Some(workspace.clone())
        } else if matches!(
            body.kind,
            CommandKind::PrepareWorkspace
                | CommandKind::RunAgent
                | CommandKind::Checkpoint
                | CommandKind::ReviewCheckpoint
                | CommandKind::IntegrateReview
                | CommandKind::TargetGit
        ) {
            let project=super::relational::load_project(tx,owner.project_id)?;
            let synced = if body.kind == CommandKind::PrepareWorkspace && owner.checkpoint.is_none() {
                super::project_sync::state(tx, project.id)?
            } else { None };
            let setup = if let Some(sync) = synced {
                let head = sync.head.ok_or(StoreError::Invalid("Git-Projektstand fehlt; Quelle und Projektsynchronisierung prüfen"))?;
                if requires_synced_runner_receipt(role)
                    && super::project_sync::ready(tx, project.id, Some(owner.runner_id), &head)?.is_empty() {
                    return Err(StoreError::Invalid("Runner hat den bestätigten Projektstand noch nicht; Runner und Git-Quelle prüfen"));
                }
                Some(ProjectSetup {
                    runner_id: owner.runner_id,
                    repository_source: format!("{SYNC_REPOSITORY_PREFIX}{head}"),
                    repository_path: String::new(),
                    service_registration: project.runner_bindings.get(&owner.runner_id).map(|b| b.service_registration.clone()).unwrap_or_default(),
                    harness: project.setup.as_ref().and_then(|s| s.harness.clone()),
                })
            } else if let Some(mut setup) = project.setup.clone() {
                let binding = project.runner_bindings.get(&owner.runner_id);
                let from_checkpoint = if let Some(import) = &owner.checkpoint {
                    super::checkpoints::load(tx, import.command_id)?
                        .is_some_and(|checkpoint| checkpoint.committed_only)
                } else {
                    false
                };
                setup.runner_id = owner.runner_id;
                if from_checkpoint {
                    setup.repository_source = CHECKPOINT_REPOSITORY.into();
                    setup.repository_path.clear();
                    setup.service_registration.clear();
                } else {
                    if body.kind != CommandKind::RunAgent && !super::scheduler::has_runner_repository_source(tx, &project, owner.runner_id)? {
                        return Err(StoreError::Invalid("No runner-local repository or verified checkpoint configured"));
                    }
                    if let Some(binding) = binding {
                        setup.repository_path = binding.repository_path.clone();
                        setup.service_registration = binding.service_registration.clone();
                    } else if body.kind == CommandKind::RunAgent
                        || !super::scheduler::is_local_repository(&project.repository) {
                        setup.repository_path.clear();
                        setup.service_registration.clear();
                    } else {
                        return Err(StoreError::Invalid("Configure project setup for the target runner before preparing new work"));
                    }
                }
                Some(setup)
            } else {
                None
            };
            Some(WorkspaceSpec {
                target_git: None,
                setup,
                checkpoint: owner.checkpoint.clone(),
                project_id: project.id,
                branch: owner.branch.clone(),
                base_branch: project.base_branch,
            })
        } else {
            None
        };
        if requires_prepared_workspace(role) && reviewed_workspace.is_none()
            && workspace_spec.is_some() && body.kind != CommandKind::PrepareWorkspace {
            let prepared=super::command_storage::select(tx,"SELECT id FROM commands WHERE stream_id=$1
                AND state='succeeded' AND kind='prepare_workspace' AND ownership_epoch=$2
                ORDER BY rowid DESC NULLS LAST,id DESC LIMIT 1",params![id.to_string(),owner.ownership_epoch])?.pop();
            if let Some(c) = prepared {
                if let Some(spec) = c.workspace_spec {
                    workspace_spec = Some(spec);
                }
            }
        }
        if let Some(plan) = target_git {
            let spec = workspace_spec.as_mut().ok_or(StoreError::Internal)?;
            if !plan.valid() || !spec.setup.as_ref().is_some_and(ProjectSetup::has_local_target) {
                return Err(StoreError::Invalid("Target Git requires a local project checkout and a valid plan"));
            }
            spec.target_git = Some(plan);
        } else if body.kind == CommandKind::TargetGit {
            return Err(StoreError::Invalid("Target Git plan required"));
        }
        let agent_spec = if body.kind == CommandKind::RunAgent {
            let merged_stream: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
                 WHERE c.stream_id=$1 AND a.role=$2 AND NOT a.direct_merge_prompt)",
                params![id.to_string(), MERGER_ROLE], |row| row.get(0),
            )?;
            if merged_stream && !project_merger && !(role == MERGER_ROLE && body.prompt.as_ref().is_some_and(|prompt|
                prompt.starts_with(DIRECT_MERGE_PREFIX) || prompt.lines().nth(1) == Some(MERGER_RECOVERY_PROMPT_MARKER))) {
                return Err(StoreError::Invalid("Start a new session from the target branch after a Merger run"));
            }
            let prompt = body
                .prompt
                .as_ref()
                .ok_or(StoreError::Invalid("Agent prompt required"))?;
            if (!verbatim && prompt.trim().is_empty())
                || prompt
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
            {
                return Err(StoreError::Invalid("Invalid agent prompt"));
            }
            if requires_prepared_workspace(role) {
                let prepared:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1
                AND state='succeeded' AND kind='prepare_workspace' AND ownership_epoch=$2)",
                params![id.to_string(),owner.ownership_epoch],|r|r.get(0))?;
                if !prepared {
                    return Err(StoreError::Invalid(
                        "Prepare workspace before starting an agent",
                    ));
                }
            }
            let mut project=super::relational::load_project(tx,owner.project_id)?;
            if let Some(previous) = previous.filter(|_| direct || manual_turn) {
                let previous=super::command_storage::select(tx,"SELECT id FROM commands WHERE id=$1 AND stream_id=$2",
                    params![previous.to_string(),id.to_string()])?.pop().ok_or(StoreError::WorkConflict)?;
                project.profile = previous.agent_spec.ok_or(StoreError::WorkConflict)?.profile;
            }
            let (repo_skills, local_mcps) = if supervised {
                (super::skills::SkillProfile::default(), McpProfile::default())
            } else if let Some((skills, mcps)) = integrations {
                (super::skills::SkillProfile {repo:skills.repo.clone(),factory:skills.factory.clone()}, mcps.clone())
            } else {
                (super::skills::selected(tx, owner.project_id)?, super::mcp::selected(tx, owner.project_id)?)
            };
            let model = match pinned {
                _ if publication => None,
                Some(model) => Some(model.clone()),
                None => super::models::role_selection(tx, owner.project_id, role)?,
            };
            if let Some(model) = &model {
                if !(direct || manual_turn) || super::models::factory(tx)?.is_some()
                    || project.profile.provider_id != model.access_id
                    || project.profile.model_id != model.model_id
                {
                    super::models::require_available(tx, model)?;
                }
                super::models::apply(&mut project.profile, model);
            }
            // Publishing an approved snapshot is a Git-only runner operation.
            if !publication {
                super::models::require_runner(tx, owner.runner_id, &project.profile.provider_id)?;
                line(&project.profile.provider_id, 120)?;
                line(&project.profile.model_id, 200)?;
            }
            let continuation = if let Some(previous) = previous {
                let parent=super::command_storage::select(tx,"SELECT c.id FROM commands c
                    LEFT JOIN command_agents a ON a.command_id=c.id LEFT JOIN command_results r ON r.command_id=c.id
                    WHERE c.stream_id=$1 AND c.kind='run_agent'
                    AND NOT ((COALESCE(a.role,'')=$2 OR COALESCE(a.direct_merge_prompt,false))
                        AND c.state='succeeded' AND COALESCE(r.publication_confirmed_prefix,false))
                    ORDER BY c.rowid DESC NULLS LAST,c.id DESC LIMIT 1",
                    params![id.to_string(),APPROVED_PUBLICATION_ROLE])?.pop().ok_or(StoreError::NotFound)?;
                if parent.id != previous {
                    return Err(StoreError::WorkConflict);
                }
                // A turn rejected before submission never changed the native
                // session and has no archive to wait for.
                let mut parent = parent;
                while manual_turn && unsent_discussion_reply(&parent)
                {
                    let Some(prior) = parent.agent_spec.as_ref().and_then(|s| s.continuation.as_ref()) else {
                        break;
                    };
                    let predecessor=super::command_storage::select(tx,"SELECT id FROM commands WHERE id=$1 AND stream_id=$2
                        AND rowid < (SELECT rowid FROM commands WHERE id=$3)",
                        params![prior.previous_command_id.to_string(), id.to_string(), parent.id.to_string()])?
                        .pop().ok_or(StoreError::WorkConflict)?;
                    if predecessor.session_root() != parent.session_root() {
                        return Err(StoreError::WorkConflict);
                    }
                    parent = predecessor;
                }
                let previous = parent.id;
                if super::sessions::closed(tx, parent.session_root())? {
                    return Err(StoreError::WorkConflict);
                }
                if super::termination::load(tx, parent.id)?.is_some() {
                    return Err(StoreError::WorkConflict);
                }
                // Session settings apply to automatic rework as well as manual
                // turns; both continue the same native session.
                let model_override = super::session_options::model(tx,parent.session_root())?;
                if !(can_continue_after(&parent, direct || intent_recovery || project_merger)
                        || deferred && matches!(parent.state, CommandState::Pending | CommandState::Accepted))
                    || parent.runner_id != owner.runner_id
                    || parent.ownership_epoch != owner.ownership_epoch
                    || parent
                        .agent_spec
                        .as_ref()
                        .is_none_or(|s| {
                            // Optional integrations may disappear without
                            // invalidating the native session continuation.
                            !continuation_profile_matches(&s.profile, &project.profile, model_override.as_ref())
                                || !repo_skills.can_continue(s)
                        })
                {
                    return Err(StoreError::WorkConflict);
                }
                if continuation_requires_archive(&parent,intent_recovery,manual_turn,deferred) {
                    let archived:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$1 AND final_scan_complete)",[previous.to_string()],|r|r.get(0))?;
                    if !archived { return Err(StoreError::WorkConflict); }
                }
                Some(SessionContinuation {
                    root_command_id: parent.session_root(),
                    previous_command_id: previous,
                })
            } else {
                None
            };
            let original_prompt = prompt;
            let prompt = if verbatim || direct || role == MERGER_ROLE || publication {
                prompt.clone()
            } else if supervised {
                let purpose = if role == "supervisor" {
                    embedded_prompt!("supervisor/evaluation-purpose.md")
                } else {
                    embedded_prompt!("shared/read-only-purpose.md")
                };
                embedded_prompt!("shared/read-only-context.md", prompt = prompt, purpose = purpose)
            } else {
                let git = if workspace_spec.as_ref().is_some_and(|s| s.target_git.is_some()) {
                    embedded_prompt!("implementer/target-git-handoff.md")
                } else {
                    embedded_prompt!("implementer/worktree-tag-policy.md")
                };
                let mut prompt = factory_core::prompts::implementer_prompt(
                    prompt, &project.profile, git);
                if role.is_empty() && previous.is_none() {
                    if let [ticket] = owner.ticket_ids.as_slice() {
                        if super::tasks::interview_enabled(tx, *ticket)? {
                            prompt.push_str(embedded_prompt!("implementer/grill-me.md"));
                        }
                    }
                }
                prompt
            };
            let mut prompt = if let Some(import) = owner.checkpoint.as_ref().filter(|_| !verbatim && role != "reviewer") {
                let saved = super::checkpoints::load(tx, import.command_id)?
                    .ok_or(StoreError::WorkConflict)?;
                embedded_prompt!("shared/checkpoint-context.md", prompt = prompt,
                    command_id = import.command_id, commit = import.commit,
                    context = super::checkpoints::prompt_metadata(&saved.context)?)
            } else {
                prompt
            };
            if !supervised && workspace_spec.as_ref().and_then(|spec| spec.setup.as_ref())
                .is_some_and(|setup| setup.repository_source == CHECKPOINT_REPOSITORY)
            {
                prompt.push_str(embedded_prompt!("implementer/checkpoint-commit.md"));
            }
            let mut images = Vec::new();
            let mut files = Vec::new();
            let input_ids=if previous.is_none() && role!=MERGER_ROLE && !publication {&owner.ticket_ids[..]} else {&[]};
            for t in super::relational::tickets_for_ids(tx,input_ids)? {
                if t.draft {
                    return Err(StoreError::Invalid(
                        "Entwurf muss zuerst freigegeben werden",
                    ));
                }
                images.extend(t.images);
                files.extend(t.files);
            }
            validate_images(&images).map_err(StoreError::Invalid)?;
            validate_files(&files).map_err(StoreError::Invalid)?;
            let factory_handoff = !supervised && !direct && !publication && role.is_empty()
                && workspace_spec.as_ref().is_some_and(|w| w.target_git.is_none());
            let local_mcps = super::mcp::runtime_profile(tx, owner.project_id, owner.runner_id, &local_mcps)?;
            Some(AgentSpec {
                factory_handoff,
                user_prompt: if intent_recovery && !manual_turn { Some(String::new()) }
                    else { (role.is_empty() && &prompt != original_prompt).then(|| original_prompt.clone()) },
                discussion: false,
                manual_turn,
                defer_publication: manual_turn,
                repo_skills: repo_skills.repo,
                factory_skills: repo_skills.factory,
                local_mcps: local_mcps.local,
                remote_mcps: local_mcps.remote,
                files,
                role: role.into(),
                review_of: None,
                review_source: None,
                images,
                read_only: supervised,
                continuation,
                prompt,
                profile: project.profile,
            })
        } else {
            if body.prompt.is_some() {
                return Err(StoreError::Invalid("Prompt only valid for agent commands"));
            }
            None
        };
        let mut value = RunnerCommand {
            id: if direct && body.kind == CommandKind::RunAgent {
                factory_protocol::directs::prompt_command_id(body.request_id)
            } else { CommandId::new() },
            intent_key: intent_key.filter(|key| !key.is_empty()).map(str::to_owned),
            stream_id: id,
            runner_id: owner.runner_id,
            ownership_epoch: owner.ownership_epoch,
            kind: body.kind,
            state: CommandState::Pending,
            result: None,
            workspace_spec,
            agent_spec,
            agent_progress: None,
            created_unix_ms: super::super::unix_ms(),
        };
        if value.kind == CommandKind::PrepareWorkspace && (role == factory_protocol::directs::ROLE
            || matches!(role, "" | "implementer") && !owner.ticket_ids.is_empty()) {
            value.agent_progress = Some(factory_protocol::directs::startup_progress(&value, "runner", ""));
        }
        if !deferred {
            Self::queue_command(tx, &mut owner, &mut value)?;
            if value.kind == CommandKind::Checkpoint {
                super::checkpoints::create(tx, &value, &owner, result_origin)?;
            }
        }
        Ok(value)
    }

    pub(super) fn queue_command(tx: &Transaction<'_>, owner: &mut Workstream, value: &mut RunnerCommand) -> Result<()> {
        if value.state!=CommandState::Pending {return Err(StoreError::WorkConflict);}
        let intent_preparation = value.kind == CommandKind::PrepareWorkspace && !owner.ticket_ids.is_empty()
            && !tx.query_row("SELECT EXISTS(SELECT 1 FROM directs WHERE stream_id=$1)",
                [owner.id.to_string()], |r|r.get::<_,bool>(0))?;
        if (is_implementer(value) || intent_preparation)
            && !super::scheduler::capacity_available(tx, owner.project_id, Some(owner.id))? {
            return Err(StoreError::WorkConflict);
        }
        super::command_storage::insert(tx,value)?;
        // Inbox/run foreign keys require the command to exist first. Assemble
        // its initial requirements before publishing command.created, in this
        // same transaction; deferred turns use this admission boundary too.
        if is_implementer(value) && value.agent_spec.as_ref().is_some_and(|s|!s.read_only || s.discussion) {
            if let [ticket] = owner.ticket_ids.as_slice() {
                if super::intent_inputs::bind_initial(tx,*ticket,value)? {
                    super::command_storage::save(tx,value)?;
                }
            }
        }
        if value.kind == CommandKind::RunAgent {
            for ticket in &owner.ticket_ids { super::input_purges::remember(tx, *ticket, value.id)?; }
        }
        save_stream(tx, owner, StreamState::Queued)?;
        event(tx, "command.created", value.id.to_string(), value)
    }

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
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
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
                          AND k.verified_ms >= $4 AND m.model_id=a.model_id))))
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
        self.mutate_current(
            body.request_id,
            &format!("command.ack/{runner}/{id}"),
            &body,
            |tx,applied| {
                let mut value = command(tx, id, runner, body.ownership_epoch)?;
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
        if !lifecycle {
            let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
            let tx = db.read_transaction()?;
            if command(&tx, id, runner, body.ownership_epoch)?.requires_session_lifecycle() {
                return Err(StoreError::WorkConflict);
            }
        }
        self.acknowledge(runner, id, body)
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
                if super::controls::load(tx, value.stream_id)?.is_some_and(|c| {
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
                            && super::controls::load(tx, value.stream_id)?.is_none_or(|c| {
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
                super::controls::completed(tx, value.stream_id, id)?;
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
                let merger = value.agent_spec.as_ref().is_some_and(|spec| spec.role == MERGER_ROLE);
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
                    if exported_result {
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
        if result.as_ref().is_ok_and(|command| matches!(command.kind, CommandKind::PrepareWorkspace | CommandKind::Checkpoint | CommandKind::RunAgent | CommandKind::TargetGit)) {
            self.wake_scheduler();
        }
        result
    }
}

fn continuation_profile_matches(
    previous: &ExecutionProfile, next: &ExecutionProfile,
    selected: Option<&factory_protocol::models::ModelSelection>,
) -> bool {
    let mut previous = previous.clone();
    if let Some(model) = selected { super::models::apply(&mut previous, model); }
    previous == *next
}

#[test]
fn stateless_rework_admits_session_model_override_without_relaxing_profile_checks() {
    let previous = ExecutionProfile {
        provider_id: "factory-google".into(), model_id: "gemini-4-carbon".into(),
        ..ExecutionProfile::default()
    };
    let selected = factory_protocol::models::ModelSelection {
        access_id: "factory-openai".into(), model_id: "gpt-6.1-sol".into(),
    };
    let mut next = previous.clone();
    super::models::apply(&mut next, &selected);
    assert!(continuation_profile_matches(&previous, &next, Some(&selected)));
    assert!(!continuation_profile_matches(&previous, &next, None));
    assert!(continuation_profile_matches(&next, &next, None));
    next.test_command = "different toolchain configuration".into();
    assert!(!continuation_profile_matches(&previous, &next, Some(&selected)));
}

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

#[test]
fn stateless_failed_implementer_continuation_does_not_wait_for_archive_delivery() {
    let mut parent: RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
        "agent_spec":{"role":"implementer","prompt":"Implement","profile":ExecutionProfile::default()}
    })).unwrap();
    assert!(!continuation_requires_archive(&parent,true,false,false),
        "Automatic recovery must not reintroduce the archive gate at final admission");
    assert!(continuation_requires_archive(&parent,false,false,false));
    parent.agent_spec.as_mut().unwrap().manual_turn=true;
    assert!(!continuation_requires_archive(&parent,true,true,false));
    for role in ["reviewer","orchestrator",MERGER_ROLE] {
        let spec=parent.agent_spec.as_mut().unwrap();
        spec.role=role.into();
        spec.manual_turn=false;
        spec.read_only=true;
        assert!(continuation_requires_archive(&parent,true,false,false),
            "Recovery does not bypass automatic review/integration requirements: {role}");
    }
}

pub(crate) fn absolute_runner_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/') || path.starts_with("\\\\")
        || (bytes.first().is_some_and(u8::is_ascii_alphabetic)
            && matches!(bytes.get(1..3), Some(b":\\" | b":/")))
}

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
