// Stream creation, continuations and durable command enqueueing.
impl Store {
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
            tx.prepare("SELECT id FROM tickets WHERE id=ANY($1::text[]) ORDER BY id FOR NO KEY UPDATE")?
                .query_map([body.ticket_ids.iter().map(ToString::to_string).collect::<Vec<_>>()],|_|Ok(()))?
                .collect::<pg::Result<Vec<_>>>()?;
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

    pub(super) fn enqueue_checkout_repair(
        tx: &Transaction<'_>, owner: &Workstream, model: &factory_protocol::models::ModelSelection,
        workspace: &WorkspaceSpec, prompt: String,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_result_origin(tx,owner.id,&EnqueueCommand {
            request_id:RequestId::new(),expected_revision:owner.revision,
            kind:CommandKind::RunAgent,prompt:Some(prompt),
        },None,MERGER_ROLE,Some(model),Some((&Default::default(),&McpProfile::default())),
            None,None,true,false,false,Some(workspace),false,None)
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
        profile.reasoning_variant=super::models::command_reasoning(tx,owner.project_id,None,MERGER_ROLE,model)?;
        let mut previous=super::command_storage::select(tx,"SELECT c.id FROM project_mergers m JOIN commands c ON c.id=m.command_id
            JOIN archive_status a ON a.command_id=c.id AND a.final_scan_complete
            WHERE m.stream_id=$1 AND c.state IN ('succeeded','failed')",
            [owner.id.to_string()])?.pop();
        if let Some(command) = &previous {
            let selected = super::session_options::model(tx,command.session_root())?;
            if let Some(reasoning) = super::session_options::reasoning(tx,command.session_root())? {
                profile.reasoning_variant = super::models::reasoning_for_role(tx,owner.project_id,MERGER_ROLE,model,&reasoning)?
                    .variant().map(str::to_owned);
            }
            if !command.agent_spec.as_ref().is_some_and(|spec| {
                let mut prior = spec.profile.clone();
                if let Some(model) = &selected {
                    super::models::apply(&mut prior,model);
                    prior.reasoning_variant=profile.reasoning_variant.clone();
                }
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
        Self::enqueue_configured(tx,id,body,previous,role,pinned,integrations,target_git,result_origin,
            verbatim,intent_recovery,manual_turn,reviewed_workspace,deferred,intent_key,|_|Ok(()))
    }

    pub(super) fn enqueue_chat_turn(
        tx:&Transaction<'_>,id:StreamId,body:&EnqueueCommand,previous:Option<CommandId>,role:&str,
        pinned:Option<&factory_protocol::models::ModelSelection>,
        integrations:(&super::skills::SkillProfile,&McpProfile),
        configure:impl FnOnce(&mut AgentSpec)->Result<()>,
    )->Result<RunnerCommand> {
        Self::enqueue_configured(tx,id,body,previous,role,pinned,Some(integrations),None,None,
            false,false,false,None,false,None,configure)
    }

    fn enqueue_configured(
        tx: &Transaction<'_>, id: StreamId, body: &EnqueueCommand, previous: Option<CommandId>,
        role: &str, pinned: Option<&factory_protocol::models::ModelSelection>,
        integrations: Option<(&super::skills::SkillProfile, &McpProfile)>,
        target_git: Option<TargetGitPlan>, result_origin: Option<ProjectCheckpointOrigin>, verbatim: bool,
        intent_recovery: bool, manual_turn: bool, reviewed_workspace: Option<&WorkspaceSpec>, deferred: bool,
        intent_key: Option<&str>, configure:impl FnOnce(&mut AgentSpec)->Result<()>,
    ) -> Result<RunnerCommand> {
        if super::factory_orchestrator::is_role(role) {
            if previous.is_some() {
                return Err(StoreError::Invalid("Orchestrator evaluations use fresh Factory sessions"));
            }
            return super::factory_orchestrator::enqueue(tx, id, body, role, pinned, intent_key);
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
        let chat_project=chat.then(||super::relational::load_project(tx,owner.project_id)).transpose()?;
        let mut workspace_spec = if let Some(project)=&chat_project {
            Some(super::directs::chat_workspace(project))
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
            let checkout_repair=role==MERGER_ROLE && workspace_spec.as_ref()
                .is_some_and(|spec|spec.branch==factory_protocol::project_sync::CHECKOUT_REPAIR_WORKSPACE);
            if requires_prepared_workspace(role) && !checkout_repair {
                let prepared:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1
                AND state='succeeded' AND kind='prepare_workspace' AND ownership_epoch=$2)",
                params![id.to_string(),owner.ownership_epoch],|r|r.get(0))?;
                if !prepared {
                    return Err(StoreError::Invalid(
                        "Prepare workspace before starting an agent",
                    ));
                }
            }
            let mut project=match chat_project {Some(project)=>project,None=>super::relational::load_project(tx,owner.project_id)?};
            let predecessor=previous.map(|_|super::command_storage::select(tx,"SELECT c.id FROM commands c
                LEFT JOIN command_agents a ON a.command_id=c.id LEFT JOIN command_results r ON r.command_id=c.id
                WHERE c.stream_id=$1 AND c.kind='run_agent'
                AND NOT ((COALESCE(a.role,'')=$2 OR COALESCE(a.direct_merge_prompt,false))
                    AND c.state='succeeded' AND COALESCE(r.publication_confirmed_prefix,false))
                ORDER BY c.rowid DESC NULLS LAST,c.id DESC LIMIT 1",
                params![id.to_string(),APPROVED_PUBLICATION_ROLE])?.pop().ok_or(StoreError::NotFound)).transpose()?;
            if predecessor.as_ref().map(|p|p.id)!=previous {return Err(StoreError::WorkConflict);}
            if let Some(parent) = predecessor.as_ref().filter(|_| direct || manual_turn) {
                project.profile = parent.agent_spec.as_ref().ok_or(StoreError::WorkConflict)?.profile.clone();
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
                if !(direct || manual_turn) || previous.is_none() {
                    project.profile.reasoning_variant = super::models::command_reasoning(tx, owner.project_id, intent_key, role, model)?;
                }
            }
            // Publishing an approved snapshot is a Git-only runner operation.
            if !publication {
                super::models::require_runner(tx, owner.runner_id, &project.profile.provider_id)?;
                line(&project.profile.provider_id, 120)?;
                line(&project.profile.model_id, 200)?;
            }
            let continuation = if let Some(parent) = predecessor {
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
                if let Some(reasoning) = super::session_options::reasoning(tx, parent.session_root())? {
                    let selection = factory_protocol::models::ModelSelection {
                        access_id:project.profile.provider_id.clone(),model_id:project.profile.model_id.clone(),
                    };
                    project.profile.reasoning_variant = super::models::reasoning_for_role(tx,owner.project_id,
                        if role.is_empty() {"implementer"} else {role},&selection,&reasoning)?.variant().map(str::to_owned);
                }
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
        if let Some(agent)=value.agent_spec.as_mut() {configure(agent)?;}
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

}
