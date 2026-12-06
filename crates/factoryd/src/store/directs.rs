use super::*;
use factory_protocol::{directs::*, models::ModelSelection};
use factory_protocol::releases as release_protocol;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Turn {
    pub prompt: String,
    pub images: Vec<PromptImage>,
    pub files: Vec<PromptFile>,
    pub mcps: Option<McpProfile>,
}

impl Store {
    pub fn list_directs(&self, project: ProjectId) -> Result<Vec<Direct>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        list(&db, Some(project))
    }

    pub fn create_direct(&self, body: CreateDirect) -> Result<Direct> {
        self.mutate(body.request_id, "direct.create", &body, |tx| {
            project(tx, body.project_id)?;
            insert(tx, body.project_id, false)
        })
    }

    pub(crate) fn release_agent(&self, project_id: ProjectId, candidates: Vec<release_protocol::AvailableRunner>) -> Result<Direct> {
        self.mutate(RequestId::new(), "release.agent", &project_id, |tx| {
            let p = project(tx, project_id)?;
            let id: Option<String> = tx.query_row("SELECT direct_id FROM release_agents WHERE project_id=$1",
                [project_id.to_string()], |r| r.get(0)).optional()?;
            if let Some(id) = id { return load(tx, id.parse().map_err(|_| StoreError::Internal)?); }
            if !candidates.into_iter().any(|r| super::releases::checkout(&p, r.id).as_ref() == Some(&r.checkout)) {
                return Err(StoreError::Invalid("Connect an OpenCode runner with an existing target-branch checkout"));
            }
            let direct = insert(tx, project_id, true)?;
            tx.execute("INSERT INTO release_agents(project_id,direct_id) VALUES($1,$2)",
                params![project_id.to_string(), direct.id.to_string()])?;
            Ok(direct)
        })
    }

    pub fn prompt_direct(&self, id: CommandId, body: PromptDirect) -> Result<Direct> {
        self.prompt_direct_with_runner_support(id, body, true)
    }

    pub(crate) fn prompt_direct_with_runner_support(&self, id: CommandId, body: PromptDirect, runner_supports_directs: bool) -> Result<Direct> {
        self.mutate(body.request_id, &format!("direct.prompt/{id}"), &body, |tx| {
            let mut direct = load(tx, id)?;
            if direct.state != DirectState::Open || busy(tx, &direct)? {
                return Err(StoreError::WorkConflict);
            }
            validate_turn(&body)?;
            let project = project(tx, direct.project_id)?;
            if project.paused {
                return Err(StoreError::WorkConflict);
            }
            if direct.selection.is_some() != body.selection.is_none() {
                return Err(StoreError::Invalid("Direct settings can only be set on the first prompt"));
            }
            let mut pinned_mcps = None;
            if let Some(selection) = &body.selection {
                if !runner_supports_directs {
                    return Err(StoreError::Invalid("Runner does not support Directs"));
                }
                if !project.runner_bindings.contains_key(&selection.runner_id) {
                    return Err(StoreError::Invalid("Runner is not bound to the project"));
                }
                if direct.release_agent && super::releases::checkout(&project, selection.runner_id).is_none() {
                    return Err(StoreError::Invalid("Runner requires an existing target-branch checkout"));
                }
                let model = match &selection.model {
                    Some(model) => Some(model.clone()),
                    None => super::models::role_selection(tx, project.id, "implementer")?,
                };
                if let Some(model) = &model {
                    super::models::require_available(tx, model)?;
                }
                let model = model.unwrap_or_else(|| ModelSelection {
                    access_id: project.profile.provider_id.clone(),
                    model_id: project.profile.model_id.clone(),
                });
                line(&model.access_id, 120)?;
                line(&model.model_id, 200)?;
                let optional = match &selection.optional_mcps {
                    Some(mcps) => mcps.clone(),
                    None => super::mcp::default_optional(tx, project.id)?,
                };
                let mcps = super::mcp::resolve(tx, project.id, &optional)?;
                if !super::mcp::runner_ready(tx, selection.runner_id, &mcps)? {
                    return Err(StoreError::Invalid("Runner cannot use the selected MCPs"));
                }
                pinned_mcps = Some(mcps);
                let owner = Store::create_stream_in(tx, &CreateStream {
                    request_id: body.request_id,
                    project_id: project.id,
                    goal: if direct.release_agent { "Release Agent" } else { "Direct" }.into(),
                    runner_id: selection.runner_id,
                    ticket_ids: vec![],
                })?;
                direct.stream_id = Some(owner.id);
                direct.selection = Some(DirectSelection {
                    runner_id: selection.runner_id,
                    model: Some(model),
                    optional_mcps: Some(optional),
                });
            }
            if direct.preparation_failed {
                if let Some(old) = super::workflow_storage::load_direct_pending_turn(tx, id)? {
                    pinned_mcps = old.mcps;
                }
            }
            if direct.release_agent && direct.root_command_id.is_some() {
                let previous=super::command_storage::load(tx,direct.current_command_id.ok_or(StoreError::WorkConflict)?)?;
                if release_protocol::unsent_agent_turn(&previous)
                    && previous.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_none())
                {
                    // The initial workspace preflight failed before a native session
                    // could be created. Preserve the chosen configuration, not a dead root.
                    pinned_mcps = Some(McpProfile::from_agent(previous.agent_spec.as_ref().ok_or(StoreError::Internal)?));
                    direct.root_command_id = None;
                }
            }
            let turn = Turn { prompt: body.prompt.clone(), images: body.images.clone(), files: body.files.clone(), mcps: pinned_mcps };
            let stream_id = direct.stream_id.ok_or(StoreError::Internal)?;
            if direct.root_command_id.is_none() {
                let owner = super::work::stream(tx, stream_id)?;
                let prepare = Store::enqueue_role(tx, stream_id, &EnqueueCommand {
                    request_id: body.request_id, expected_revision: owner.revision,
                    kind: CommandKind::PrepareWorkspace, prompt: None,
                }, None, role(&direct))?;
                direct.current_command_id = Some(prepare.id);
                direct.preparation_failed = false;
                super::workflow_storage::save_direct_pending_turn(tx, id, &turn)?;
            } else {
                enqueue_turn(tx, &mut direct, turn)?;
            }
            save(tx, &direct)?;
            event(tx, "direct.prompted", id.to_string(), &direct)?;
            Ok(direct)
        })
    }

    pub fn set_direct_archived(&self, id: CommandId, body: SetDirectArchived) -> Result<Direct> {
        self.mutate(body.request_id, &format!("direct.archive/{id}"), &body, |tx| {
            let mut direct = load(tx, id)?;
            if direct.release_agent { return Err(StoreError::Invalid("Release Agent cannot be archived here")); }
            direct.state = if !body.archived {
                DirectState::Open
            } else if busy(tx, &direct)? {
                DirectState::Archiving
            } else {
                DirectState::Archived
            };
            save(tx, &direct)?;
            event(tx, "direct.state", id.to_string(), &direct)?;
            Ok(direct)
        })
    }
}

fn role(direct: &Direct) -> &'static str {
    if direct.release_agent { release_protocol::AGENT_ROLE } else { ROLE }
}

fn insert(tx: &Transaction<'_>, project_id: ProjectId, release_agent: bool) -> Result<Direct> {
    let direct = Direct { id: CommandId::new(), project_id, release_agent, state: DirectState::Open,
        created_unix_ms: crate::unix_ms(), stream_id: None, selection: None, root_command_id: None,
        current_command_id: None, preparation_failed: false };
    super::workflow_storage::save_direct(tx, &direct)?;
    event(tx, "direct.created", direct.id.to_string(), &direct)?;
    Ok(direct)
}

pub(super) fn list(db: &Connection, project: Option<ProjectId>) -> Result<Vec<Direct>> {
    super::workflow_storage::list_directs(db, project)
}

fn project(tx: &Transaction<'_>, id: ProjectId) -> Result<Project> {
    super::relational::load_project(tx,id)
}

fn load(tx: &Transaction<'_>, id: CommandId) -> Result<Direct> {
    super::workflow_storage::load_direct(tx, id)
}

fn save(tx: &Transaction<'_>, direct: &Direct) -> Result<()> {
    super::workflow_storage::save_direct(tx, direct)
}

fn busy(tx: &Transaction<'_>, direct: &Direct) -> Result<bool> {
    if let Some(stream) = direct.stream_id {
        return Ok(tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",
            [stream.to_string()], |row| row.get(0),
        )?);
    }
    Ok(false)
}

fn validate_turn(body: &PromptDirect) -> Result<()> {
    if (body.prompt.trim().is_empty() && body.images.is_empty() && body.files.is_empty())
        || body.prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(StoreError::Invalid("Invalid agent prompt"));
    }
    validate_images(&body.images).map_err(StoreError::Invalid)?;
    validate_files(&body.files).map_err(StoreError::Invalid)?;
    Ok(())
}

fn enqueue_turn(tx: &Transaction<'_>, direct: &mut Direct, turn: Turn) -> Result<()> {
    let stream_id = direct.stream_id.ok_or(StoreError::Internal)?;
    let owner = super::work::stream(tx, stream_id)?;
    let selection = direct.selection.as_ref().ok_or(StoreError::Internal)?;
    let previous = direct.root_command_id.and(direct.current_command_id);
    let mut skills = super::skills::selected(tx, direct.project_id)?;
    let mcps = if let Some(root) = direct.root_command_id {
        let first=super::command_storage::load(tx,root)?;
        let spec = first.agent_spec.ok_or(StoreError::Internal)?;
        skills = skills.for_session_prompt(&spec).ok_or(StoreError::Invalid("Direct skills are no longer granted"))?;
        McpProfile { local: spec.local_mcps, remote: spec.remote_mcps }
    } else {
        turn.mcps.ok_or(StoreError::Internal)?
    };
    let user_prompt = if turn.prompt.trim().is_empty() { String::new() } else { turn.prompt };
    let prompt = if user_prompt.is_empty() { embedded_prompt!("shared/direct-attachments.md") } else { &user_prompt };
    let prompt = if direct.release_agent && previous.is_none() {
        format!("{}\n\n{prompt}", release_protocol::AGENT_INSTRUCTIONS)
    } else { prompt.into() };
    let original = (prompt != user_prompt).then_some(user_prompt);
    let mut command = Store::enqueue_with_pins(tx, stream_id, &EnqueueCommand {
        request_id: RequestId::new(),
        expected_revision: owner.revision,
        kind: CommandKind::RunAgent,
        prompt: Some(prompt),
    }, previous, role(direct), selection.model.as_ref(), Some((&skills, &mcps)), None, false, None)?;
    let agent = command.agent_spec.as_mut().ok_or(StoreError::Internal)?;
    agent.user_prompt = original;
    agent.files = turn.files;
    agent.images = turn.images;
    super::work::save_command(tx, &command, "pending")?;
    direct.root_command_id.get_or_insert(command.id);
    direct.current_command_id = Some(command.id);
    direct.preparation_failed = false;
    Ok(())
}

pub(super) fn completed(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    let Some(mut direct) = super::workflow_storage::direct_by_stream(tx, command.stream_id)? else {
        return Ok(());
    };
    if direct.current_command_id != Some(command.id) {
        return Ok(());
    }
    if command.kind == CommandKind::PrepareWorkspace {
        direct.preparation_failed = true;
        if command.state == CommandState::Succeeded {
            if let Some(turn) = super::workflow_storage::load_direct_pending_turn(tx, direct.id)? {
                // Settings can be revoked while the workspace is preparing. Do not
                // roll back a valid runner receipt if the queued turn now fails admission.
                tx.execute_batch("SAVEPOINT direct_start")?;
                match enqueue_turn(tx, &mut direct, turn) {
                    Ok(()) => tx.execute_batch("RELEASE direct_start")?,
                    Err(StoreError::Invalid(_) | StoreError::WorkConflict) => {
                        tx.execute_batch("ROLLBACK TO direct_start; RELEASE direct_start")?;
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        if !direct.preparation_failed {
            super::workflow_storage::clear_direct_pending_turn(tx, direct.id)?;
        }
    }
    if direct.release_agent && matches!(&command.result, Some(CommandOutput::Agent { agent })
        if agent.phase == AgentPhase::Failed
            && matches!(agent.summary.as_str(), release_protocol::AGENT_SESSION_MISSING | release_protocol::AGENT_LOCATION_CHANGED))
        && command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_some())
    {
        let spec = command.agent_spec.as_ref().ok_or(StoreError::Internal)?;
        // Older first turns stored the composed prompt without its original input.
        let prompt = spec.user_prompt.as_deref().unwrap_or_else(|| {
            if spec.continuation.is_none() {
                spec.prompt.strip_prefix(release_protocol::AGENT_INSTRUCTIONS)
                    .and_then(|text| text.strip_prefix("\n\n")).unwrap_or(&spec.prompt)
            } else { &spec.prompt }
        });
        let turn = Turn { prompt: prompt.into(), images: spec.images.clone(), files: spec.files.clone(),
            mcps: Some(McpProfile { local: spec.local_mcps.clone(), remote: spec.remote_mcps.clone() }) };
        let fallback_turn = Turn { prompt: turn.prompt.clone(), images: turn.images.clone(), files: turn.files.clone(), mcps: turn.mcps.clone() };
        direct.root_command_id = None;
        tx.execute_batch("SAVEPOINT release_agent_reopen")?;
        match enqueue_turn(tx, &mut direct, turn) {
            Ok(()) => tx.execute_batch("RELEASE release_agent_reopen")?,
            Err(StoreError::Invalid(_) | StoreError::WorkConflict) => {
                tx.execute_batch("ROLLBACK TO release_agent_reopen; RELEASE release_agent_reopen")?;
                direct.preparation_failed = true;
                super::workflow_storage::save_direct_pending_turn(tx, direct.id, &fallback_turn)?;
            }
            Err(e) => return Err(e),
        }
    }
    if direct.state == DirectState::Archiving && !busy(tx, &direct)? {
        direct.state = DirectState::Archived;
    }
    save(tx, &direct)?;
    event(tx, "direct.state", direct.id.to_string(), &direct)?;
    Ok(())
}

pub(super) fn intent_request(
    tx: &Transaction<'_>, command: &RunnerCommand, question: &Question,
) -> Result<Option<DirectIntent>> {
    if question.external.kind != QuestionKind::Permission || question.external.payload["action"] != INTENT_APPROVAL {
        return Ok(None);
    }
    let valid_direct: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM directs WHERE stream_id=$1 AND current_command_id=$2)",
        params![command.stream_id.to_string(), command.id.to_string()], |row| row.get(0),
    )?;
    if !valid_direct || command.agent_spec.as_ref().is_none_or(|spec| spec.role != ROLE) {
        return Err(StoreError::Invalid("Only an active Direct can propose an Intent"));
    }
    let intent = DirectIntent::from_permission(&question.external).ok_or(StoreError::Invalid("Invalid Direct Intent"))?;
    validate_intent(&intent)?;
    Ok(Some(intent))
}

fn validate_intent(intent: &DirectIntent) -> Result<()> {
    line(&intent.title, 80)?;
    if intent.prompt.trim().is_empty() || intent.prompt.len() > 24 * 1024
        || intent.prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    {
        return Err(StoreError::Invalid("Invalid Direct Intent text"));
    }
    Ok(())
}

/// Both the binding and the ticket commit in the same transaction as the
/// decision. Delivery retries to OpenCode cannot create a second Intent.
pub(super) fn save_intent(
    tx: &Transaction<'_>, command: &RunnerCommand, question: &Question, intent: &DirectIntent,
) -> Result<()> {
    let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM direct_intents WHERE question_id=$1)",
        [question.id.to_string()], |row| row.get(0))?;
    if exists { return Ok(()); }
    let owner = super::work::stream(tx, command.stream_id)?;
    project(tx, owner.project_id)?;
    let now = super::super::unix_ms();
    let mut ticket = Ticket {
        state_changed_unix_ms:now,
        id: TicketId::new(), key: super::numbering::next_reference(tx, owner.project_id)?,
        project_id: owner.project_id, revision: Revision(1), title: intent.title.clone(),
        description: intent.prompt.clone(), acceptance_criteria: String::new(),
        prompt: Some(format!("{}\n\n{}", intent.title, intent.prompt)),
        priority: 1, status: if intent.enqueue {TicketState::Backlog} else {TicketState::Draft}, draft: !intent.enqueue,
        created_unix_ms: now, updated_unix_ms: now, depends_on: vec![], images: vec![], files: vec![],
        execution_command: None, requested_session: None, session_prompt_request: None,
        intent_title: None, intent_title_requested_unix_ms: intent.enqueue.then_some(now),
        routing_note: if intent.enqueue { "Wartet auf Orchestrator" } else { "Entwurf — noch nicht freigegeben" }.into(),
    };
    let models = super::models::for_task(tx, ticket.id, owner.project_id, None, ticket.draft)?;
    let skills = super::skills::selected(tx, owner.project_id)?;
    let optional = super::mcp::default_optional(tx, owner.project_id)?;
    let mcps = super::mcp::resolve(tx, owner.project_id, &optional)?;
    super::relational::save_ticket(tx,&mut ticket)?;
    if !ticket.draft { super::skills::pin(tx, ticket.id, &skills)?; }
    super::mcp::pin(tx, ticket.id, mcps, optional)?;
    if let Some(models) = models { super::models::save_ticket(tx, ticket.id, &models)?; }
    tx.execute("INSERT INTO direct_intents(question_id,ticket_id) VALUES($1,$2)",
        params![question.id.to_string(), ticket.id.to_string()])?;
    event(tx, "task.saved", ticket.id.to_string(), &ticket)
}
