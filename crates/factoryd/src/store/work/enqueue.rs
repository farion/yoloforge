// Stream creation, continuations and durable command enqueueing.
impl Store {
    pub fn create_stream(&self, body: CreateStream) -> Result<Workstream> {
        if body.runner_id == super::factory_merger::actor() {
            return Err(StoreError::Invalid(
                "Factory-Merger über den Projekt-Merger-Tab verwenden",
            ));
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
        let mut selected = std::collections::BTreeMap::new();
        if !body.ticket_ids.is_empty() {
            super::runner_identities::require_intents(tx, body.runner_id)?;
            tx.prepare(
                "SELECT id FROM tickets WHERE id=ANY($1::text[]) ORDER BY id FOR NO KEY UPDATE",
            )?
            .query_map(
                [body
                    .ticket_ids
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()],
                |_| Ok(()),
            )?
            .collect::<pg::Result<Vec<_>>>()?;
            let placeholders = (1..=body.ticket_ids.len())
                .map(|i| format!("${i}"))
                .collect::<Vec<_>>()
                .join(",");
            let values = body
                .ticket_ids
                .iter()
                .map(|id| pg::ToValue::to_value(&id.to_string()))
                .collect::<Vec<_>>();
            let mut statement = tx.prepare(&format!(
                "SELECT t.id,t.project_id,t.draft,
                EXISTS(SELECT 1 FROM stream_tickets st WHERE st.ticket_id=t.id)
                FROM tickets t WHERE t.id IN ({placeholders}) AND {ready}
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                ready = super::scheduler::ready_predicate()
            ))?;
            for row in statement.query_map(values, |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            })? {
                let (id, project, draft, assigned) = row?;
                selected.insert(id, (project, draft, assigned));
            }
        }
        for id in &body.ticket_ids {
            let (project, draft, assigned) =
                selected.get(&id.to_string()).ok_or(StoreError::NotFound)?;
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
            && !super::scheduler::capacity_available(tx, body.project_id, None)?
        {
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
        super::relational::save_stream(tx, &value)?;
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
            return Err(StoreError::Invalid(
                "Command requires a review or orchestrated Git plan",
            ));
        }
        self.mutate(
            body.request_id,
            &format!("stream.enqueue/{id}"),
            &body,
            |tx| {
                let command = Self::enqueue_in(tx, id, &body, None, false)?;
                if command.kind == CommandKind::RunAgent {
                    event(tx, "agent.user_requested", command.id.to_string(), &())?;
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
                let previous = super::command_storage::load(tx, body.previous_command_id)?;
                if previous
                    .agent_spec
                    .as_ref()
                    .is_some_and(|s| factory_agent_name(&s.role).is_some())
                {
                    return Err(StoreError::Invalid(
                        "Factory agents do not accept direct prompts",
                    ));
                }
                let command = Self::enqueue_in(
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
                event(tx, "agent.user_requested", command.id.to_string(), &())?;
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

    pub(super) fn enqueue_project_setup(
        tx: &Transaction<'_>,
        owner: &Workstream,
        project: &Project,
        request_id: RequestId,
    ) -> Result<RunnerCommand> {
        let workspace = WorkspaceSpec {
            project_id: project.id,
            branch: owner.branch.clone(),
            base_branch: project.base_branch.clone(),
            setup: project.setup.clone(),
            checkpoint: None,
            target_git: None,
        };
        Self::enqueue_with_result_origin(
            tx,
            owner.id,
            &EnqueueCommand {
                request_id,
                expected_revision: owner.revision,
                kind: CommandKind::PrepareWorkspace,
                prompt: None,
            },
            None,
            "",
            None,
            None,
            None,
            None,
            false,
            false,
            false,
            Some(&workspace),
            false,
            None,
        )
    }

    pub(super) fn enqueue_workspace_retry(
        tx: &Transaction<'_>,
        owner: &Workstream,
        source: &RunnerCommand,
        request_id: RequestId,
    ) -> Result<RunnerCommand> {
        let workspace = source
            .workspace_spec
            .as_ref()
            .ok_or(StoreError::WorkConflict)?;
        if source.kind != CommandKind::PrepareWorkspace
            || source.state != CommandState::Failed
            || source.stream_id != owner.id
            || source.runner_id != owner.runner_id
            || source.ownership_epoch != owner.ownership_epoch
            || workspace.project_id != owner.project_id
            || workspace.branch != owner.branch
        {
            return Err(StoreError::WorkConflict);
        }
        // The journal pins this preparation already. A newer shared main must
        // not replace its plan or require a new project-sync receipt to resume it.
        Self::enqueue_with_result_origin(
            tx,
            owner.id,
            &EnqueueCommand {
                request_id,
                expected_revision: owner.revision,
                kind: CommandKind::PrepareWorkspace,
                prompt: None,
            },
            None,
            "",
            None,
            None,
            None,
            None,
            false,
            false,
            false,
            Some(workspace),
            false,
            source.intent_key.as_deref(),
        )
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
        Self::enqueue_with_pins(
            tx, id, body, previous, role, pinned, None, None, false, None,
        )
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
        Self::enqueue_with_result_origin(
            tx,
            id,
            body,
            previous,
            role,
            pinned,
            integrations,
            target_git,
            None,
            verbatim,
            false,
            false,
            None,
            false,
            intent_key,
        )
    }

    pub(super) fn enqueue_reviewed_delivery(
        tx: &Transaction<'_>,
        owner: &Workstream,
        body: &EnqueueCommand,
        model: Option<&factory_protocol::models::ModelSelection>,
        source: &RunnerCommand,
        intent_key: &str,
    ) -> Result<RunnerCommand> {
        let workspace = source
            .workspace_spec
            .as_ref()
            .ok_or(StoreError::Invalid("Reviewed workspace is missing"))?;
        if !implementation_complete(source)
            || source.stream_id != owner.id
            || source.runner_id != owner.runner_id
            || source.ownership_epoch != owner.ownership_epoch
            || workspace.project_id != owner.project_id
        {
            return Err(StoreError::WorkConflict);
        }
        Self::enqueue_with_result_origin(
            tx,
            owner.id,
            body,
            None,
            MERGER_ROLE,
            model,
            Some((&Default::default(), &McpProfile::default())),
            None,
            None,
            model.is_none(),
            false,
            false,
            Some(workspace),
            false,
            source.intent_key.as_deref().or(Some(intent_key)),
        )
    }

    pub(super) fn enqueue_checkout_repair(
        tx: &Transaction<'_>,
        owner: &Workstream,
        model: &factory_protocol::models::ModelSelection,
        workspace: &WorkspaceSpec,
        prompt: String,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_result_origin(
            tx,
            owner.id,
            &EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: owner.revision,
                kind: CommandKind::RunAgent,
                prompt: Some(prompt),
            },
            None,
            MERGER_ROLE,
            Some(model),
            Some((&Default::default(), &McpProfile::default())),
            None,
            None,
            true,
            false,
            false,
            Some(workspace),
            false,
            None,
        )
    }

    pub(super) fn enqueue_personal_merger(
        tx: &Transaction<'_>,
        owner: &Workstream,
        body: &EnqueueCommand,
        model: &factory_protocol::models::ModelSelection,
        prepare: &RunnerCommand,
    ) -> Result<RunnerCommand> {
        let workspace = prepare
            .workspace_spec
            .as_ref()
            .ok_or(StoreError::WorkConflict)?;
        if prepare.stream_id != owner.id
            || prepare.runner_id != owner.runner_id
            || prepare.ownership_epoch != owner.ownership_epoch
            || workspace.project_id != owner.project_id
        {
            return Err(StoreError::WorkConflict);
        }
        let mut profile = super::relational::load_project(tx, owner.project_id)?.profile;
        super::models::apply(&mut profile, model);
        profile.reasoning_variant =
            super::models::command_reasoning(tx, owner.project_id, None, MERGER_ROLE, model)?;
        let mut previous = super::command_storage::select(
            tx,
            "SELECT c.id FROM project_mergers m JOIN commands c ON c.id=m.command_id
            JOIN archive_status a ON a.command_id=c.id AND a.final_scan_complete
            WHERE m.stream_id=$1 AND c.state IN ('succeeded','failed')",
            [owner.id.to_string()],
        )?
        .pop();
        if let Some(command) = &previous {
            let selected = super::session_options::model(tx, command.session_root())?;
            if let Some(reasoning) = super::session_options::reasoning(tx, command.session_root())?
            {
                profile.reasoning_variant = super::models::reasoning_for_role(
                    tx,
                    owner.project_id,
                    MERGER_ROLE,
                    model,
                    &reasoning,
                )?
                .variant()
                .map(str::to_owned);
            }
            if !command.agent_spec.as_ref().is_some_and(|spec| {
                let mut prior = spec.profile.clone();
                if let Some(model) = &selected {
                    super::models::apply(&mut prior, model);
                    prior.reasoning_variant = profile.reasoning_variant.clone();
                }
                prior == profile
            }) {
                previous = None;
            }
        }
        if let Some(command) = &previous {
            // Conflict jobs have a distinct Intent/branch scope. Never carry
            // their native history to the next project-wide Merger turn.
            if personal_merger(command).is_some()
                || body.prompt.as_deref().is_some_and(scoped_merger_prompt)
                || super::sessions::closed(tx, command.session_root())?
            {
                previous = None;
            }
        }
        Self::enqueue_with_result_origin(
            tx,
            owner.id,
            body,
            previous.map(|c| c.id),
            MERGER_ROLE,
            Some(model),
            Some((&Default::default(), &McpProfile::default())),
            None,
            None,
            false,
            false,
            false,
            Some(workspace),
            false,
            None,
        )
    }

    pub(super) fn enqueue_manual_turn(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &EnqueueCommand,
        previous: CommandId,
        pinned: &factory_protocol::models::ModelSelection,
        integrations: (&super::skills::SkillProfile, &McpProfile),
        deferred: bool,
        intent_key: &str,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_result_origin(
            tx,
            id,
            body,
            Some(previous),
            "",
            Some(pinned),
            Some(integrations),
            None,
            None,
            true,
            !deferred,
            true,
            None,
            deferred,
            Some(intent_key),
        )
    }

    pub(super) fn enqueue_intent_recovery(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &EnqueueCommand,
        previous: Option<CommandId>,
        pinned: Option<&factory_protocol::models::ModelSelection>,
        integrations: (&super::skills::SkillProfile, &McpProfile),
        intent_key: &str,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_result_origin(
            tx,
            id,
            body,
            previous,
            "",
            pinned,
            Some(integrations),
            None,
            None,
            true,
            true,
            false,
            None,
            false,
            Some(intent_key),
        )
    }

    pub(super) fn enqueue_portable_result(
        tx: &Transaction<'_>,
        owner: &Workstream,
        origin: ProjectCheckpointOrigin,
    ) -> Result<RunnerCommand> {
        Self::enqueue_with_result_origin(
            tx,
            owner.id,
            &EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: owner.revision,
                kind: CommandKind::Checkpoint,
                prompt: None,
            },
            None,
            "",
            None,
            None,
            None,
            Some(origin),
            false,
            false,
            false,
            None,
            false,
            None,
        )
    }

    pub(super) fn enqueue_portable_return(
        tx: &Transaction<'_>,
        owner: &Workstream,
        path: &str,
    ) -> Result<RunnerCommand> {
        let mut command = Self::enqueue_in(
            tx,
            owner.id,
            &EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: owner.revision,
                kind: CommandKind::PrepareWorkspace,
                prompt: None,
            },
            None,
            false,
        )?;
        let spec = command
            .workspace_spec
            .as_mut()
            .ok_or(StoreError::Internal)?;
        let setup = spec.setup.as_mut().ok_or(StoreError::Internal)?;
        setup.repository_source = CHECKPOINT_RETURN.into();
        setup.repository_path = path.into();
        spec.branch = spec.base_branch.clone();
        save_command(tx, &command, "pending")?;
        Ok(command)
    }

    fn enqueue_with_result_origin(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &EnqueueCommand,
        previous: Option<CommandId>,
        role: &str,
        pinned: Option<&factory_protocol::models::ModelSelection>,
        integrations: Option<(&super::skills::SkillProfile, &McpProfile)>,
        target_git: Option<TargetGitPlan>,
        result_origin: Option<ProjectCheckpointOrigin>,
        verbatim: bool,
        intent_recovery: bool,
        manual_turn: bool,
        reviewed_workspace: Option<&WorkspaceSpec>,
        deferred: bool,
        intent_key: Option<&str>,
    ) -> Result<RunnerCommand> {
        Self::enqueue_configured(
            tx,
            id,
            body,
            previous,
            role,
            pinned,
            integrations,
            target_git,
            result_origin,
            verbatim,
            intent_recovery,
            manual_turn,
            reviewed_workspace,
            deferred,
            intent_key,
            |_| Ok(()),
        )
    }

    pub(super) fn enqueue_chat_turn(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &EnqueueCommand,
        previous: Option<CommandId>,
        role: &str,
        pinned: Option<&factory_protocol::models::ModelSelection>,
        integrations: (&super::skills::SkillProfile, &McpProfile),
        configure: impl FnOnce(&mut AgentSpec) -> Result<()>,
    ) -> Result<RunnerCommand> {
        Self::enqueue_configured(
            tx,
            id,
            body,
            previous,
            role,
            pinned,
            Some(integrations),
            None,
            None,
            false,
            false,
            false,
            None,
            false,
            None,
            configure,
        )
    }

    pub(super) fn queue_command(
        tx: &Transaction<'_>,
        owner: &mut Workstream,
        value: &mut RunnerCommand,
    ) -> Result<()> {
        if value.state != CommandState::Pending {
            return Err(StoreError::WorkConflict);
        }
        let intent_preparation = value.kind == CommandKind::PrepareWorkspace
            && !owner.ticket_ids.is_empty()
            && !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM directs WHERE stream_id=$1)",
                [owner.id.to_string()],
                |r| r.get::<_, bool>(0),
            )?;
        if (is_implementer(value) || intent_preparation)
            && !super::scheduler::capacity_available(tx, owner.project_id, Some(owner.id))?
        {
            return Err(StoreError::WorkConflict);
        }
        super::command_storage::insert(tx, value)?;
        // Inbox/run foreign keys require the command to exist first. Assemble
        // its initial requirements before publishing command.created, in this
        // same transaction; deferred turns use this admission boundary too.
        if is_implementer(value)
            && value
                .agent_spec
                .as_ref()
                .is_some_and(|s| !s.read_only || s.discussion)
        {
            if let [ticket] = owner.ticket_ids.as_slice() {
                if super::intent_inputs::bind_initial(tx, *ticket, value)? {
                    super::command_storage::save(tx, value)?;
                }
            }
        }
        if value.kind == CommandKind::RunAgent {
            for ticket in &owner.ticket_ids {
                super::input_purges::remember(tx, *ticket, value.id)?;
            }
        }
        save_stream(tx, owner, StreamState::Queued)?;
        event(tx, "command.created", value.id.to_string(), value)
    }
}

include!("configured.rs");
