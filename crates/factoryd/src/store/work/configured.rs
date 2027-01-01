impl Store {
    fn enqueue_configured(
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
        configure: impl FnOnce(&mut AgentSpec) -> Result<()>,
    ) -> Result<RunnerCommand> {
        if super::factory_orchestrator::is_role(role) {
            if previous.is_some() {
                return Err(StoreError::Invalid(
                    "Orchestrator evaluations use fresh Factory sessions",
                ));
            }
            return super::factory_orchestrator::enqueue(tx, id, body, role, pinned, intent_key);
        }
        if role == factory_protocol::releases::AGENT_ROLE {
            return Err(StoreError::Invalid(
                "Der Projekt-Engineer wurde entfernt. Bitte einen neuen Chat öffnen.",
            ));
        }
        let direct = factory_protocol::directs::is_manual_role(role);
        let chat = role == factory_protocol::directs::ROLE;
        let project_merger = role == MERGER_ROLE
            && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_mergers WHERE stream_id=$1)",
                [id.to_string()],
                |r| r.get::<_, bool>(0),
            )?;
        let publication = role == MERGER_ROLE
            && body
                .prompt
                .as_deref()
                .is_some_and(|prompt| prompt.starts_with(DIRECT_MERGE_PREFIX));
        let supervised = !role.is_empty() && !direct && role != MERGER_ROLE && !publication;
        let mut owner = stream(tx, id)?;
        if body.kind == CommandKind::RunAgent && matches!(role, "" | "implementer") {
            super::scheduler::required_base(tx, &owner)?;
        }
        if owner.runner_id == super::factory_merger::actor() && !project_merger {
            return Err(StoreError::Invalid(
                "Factory-Merger über den Projekt-Merger-Tab verwenden",
            ));
        }
        if super::manual_sessions::held(tx, id)? != manual_turn {
            return Err(StoreError::WorkConflict);
        }
        if super::draft_resets::retired(tx, owner.id)? {
            return Err(StoreError::WorkConflict);
        }
        if !chat {
            super::tasks::require_no_publication_recovery(tx, owner.project_id)?;
        }
        if !direct
            && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM directs WHERE stream_id=$1)",
                [id.to_string()],
                |row| row.get::<_, bool>(0),
            )?
        {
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
                return Err(StoreError::Invalid(
                    "Start a new session from the target branch after publication",
                ));
            }
            if !supervised
                && !publication
                && role != MERGER_ROLE
                && super::validation::awaiting(tx, id)?
            {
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
        let chat_project = chat
            .then(|| super::relational::load_project(tx, owner.project_id))
            .transpose()?;
        let mut workspace_spec = if let Some(project) = &chat_project {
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
            let project = super::relational::load_project(tx, owner.project_id)?;
            let required = if body.kind == CommandKind::PrepareWorkspace {
                super::scheduler::required_base(tx, &owner)?
            } else {
                None
            };
            if required.is_some() && owner.checkpoint.is_some() {
                return Err(StoreError::Invalid(
                    "Arbeitsbereich mit Abhängigkeiten benötigt den integrierten Projektstand",
                ));
            }
            let synced = if body.kind == CommandKind::PrepareWorkspace && owner.checkpoint.is_none()
            {
                super::project_sync::state(tx, project.id)?
            } else {
                None
            };
            if required.is_some()
                && synced.as_ref().and_then(|s| s.head.as_ref()) != required.as_ref()
            {
                return Err(StoreError::WorkConflict);
            }
            let setup = if let Some(sync) = synced {
                let head = sync.head.ok_or(StoreError::Invalid(
                    "Git-Projektstand fehlt; Quelle und Projektsynchronisierung prüfen",
                ))?;
                if requires_synced_runner_receipt(role)
                    && super::project_sync::ready(tx, project.id, Some(owner.runner_id), &head)?
                        .is_empty()
                {
                    return Err(StoreError::Invalid("Runner hat den bestätigten Projektstand noch nicht; Runner und Git-Quelle prüfen"));
                }
                Some(ProjectSetup {
                    runner_id: owner.runner_id,
                    repository_source: format!("{SYNC_REPOSITORY_PREFIX}{head}"),
                    repository_path: String::new(),
                    service_registration: project
                        .runner_bindings
                        .get(&owner.runner_id)
                        .map(|b| b.service_registration.clone())
                        .unwrap_or_default(),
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
                    if body.kind != CommandKind::RunAgent
                        && !super::scheduler::has_runner_repository_source(
                            tx,
                            &project,
                            owner.runner_id,
                        )?
                    {
                        return Err(StoreError::Invalid(
                            "No runner-local repository or verified checkpoint configured",
                        ));
                    }
                    if let Some(binding) = binding {
                        setup.repository_path = binding.repository_path.clone();
                        setup.service_registration = binding.service_registration.clone();
                    } else if body.kind == CommandKind::RunAgent
                        || !super::scheduler::is_local_repository(&project.repository)
                    {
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
        if requires_prepared_workspace(role, None)
            && reviewed_workspace.is_none()
            && workspace_spec.is_some()
            && body.kind != CommandKind::PrepareWorkspace
        {
            let prepared = super::command_storage::select(
                tx,
                "SELECT id FROM commands WHERE stream_id=$1
                AND state='succeeded' AND kind='prepare_workspace' AND ownership_epoch=$2
                ORDER BY rowid DESC NULLS LAST,id DESC LIMIT 1",
                params![id.to_string(), owner.ownership_epoch],
            )?
            .pop();
            if let Some(c) = prepared {
                if let Some(spec) = c.workspace_spec {
                    workspace_spec = Some(spec);
                }
            }
        }
        if let Some(plan) = target_git {
            let spec = workspace_spec.as_mut().ok_or(StoreError::Internal)?;
            if !plan.valid()
                || !spec
                    .setup
                    .as_ref()
                    .is_some_and(ProjectSetup::has_local_target)
            {
                return Err(StoreError::Invalid(
                    "Target Git requires a local project checkout and a valid plan",
                ));
            }
            spec.target_git = Some(plan);
        } else if body.kind == CommandKind::TargetGit {
            return Err(StoreError::Invalid("Target Git plan required"));
        }
        let agent_spec = if body.kind == CommandKind::RunAgent {
            let merged_stream: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
                 WHERE c.stream_id=$1 AND a.role=$2 AND NOT a.direct_merge_prompt)",
                params![id.to_string(), MERGER_ROLE],
                |row| row.get(0),
            )?;
            if merged_stream
                && !project_merger
                && !(role == MERGER_ROLE
                    && body.prompt.as_ref().is_some_and(|prompt| {
                        prompt.starts_with(DIRECT_MERGE_PREFIX)
                            || prompt.lines().nth(1) == Some(MERGER_RECOVERY_PROMPT_MARKER)
                    }))
            {
                return Err(StoreError::Invalid(
                    "Start a new session from the target branch after a Merger run",
                ));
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
            if requires_prepared_workspace(
                role,
                workspace_spec.as_ref().map(|spec| spec.branch.as_str()),
            ) {
                let prepared: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1
                AND state='succeeded' AND kind='prepare_workspace' AND ownership_epoch=$2)",
                    params![id.to_string(), owner.ownership_epoch],
                    |r| r.get(0),
                )?;
                if !prepared {
                    return Err(StoreError::Invalid(
                        "Prepare workspace before starting an agent",
                    ));
                }
            }
            let mut project = match chat_project {
                Some(project) => project,
                None => super::relational::load_project(tx, owner.project_id)?,
            };
            let predecessor=previous.map(|_|super::command_storage::select(tx,"SELECT c.id FROM commands c
                LEFT JOIN command_agents a ON a.command_id=c.id LEFT JOIN command_results r ON r.command_id=c.id
                WHERE c.stream_id=$1 AND c.kind='run_agent'
                AND NOT ((COALESCE(a.role,'')=$2 OR COALESCE(a.direct_merge_prompt,false))
                    AND c.state='succeeded' AND COALESCE(r.publication_confirmed_prefix,false))
                ORDER BY c.rowid DESC NULLS LAST,c.id DESC LIMIT 1",
                params![id.to_string(),APPROVED_PUBLICATION_ROLE])?.pop().ok_or(StoreError::NotFound)).transpose()?;
            if predecessor.as_ref().map(|p| p.id) != previous {
                return Err(StoreError::WorkConflict);
            }
            if let Some(parent) = predecessor.as_ref().filter(|_| direct || manual_turn) {
                project.profile = parent
                    .agent_spec
                    .as_ref()
                    .ok_or(StoreError::WorkConflict)?
                    .profile
                    .clone();
            }
            let (repo_skills, local_mcps) = if supervised {
                (
                    super::skills::SkillProfile::default(),
                    McpProfile::default(),
                )
            } else if let Some((skills, mcps)) = integrations {
                (
                    super::skills::SkillProfile {
                        repo: skills.repo.clone(),
                        factory: skills.factory.clone(),
                    },
                    mcps.clone(),
                )
            } else {
                (
                    super::skills::selected(tx, owner.project_id)?,
                    super::mcp::selected(tx, owner.project_id)?,
                )
            };
            let model = match pinned {
                _ if publication => None,
                Some(model) => Some(model.clone()),
                None => super::models::role_selection(tx, owner.project_id, role)?,
            };
            if let Some(model) = &model {
                if !(direct || manual_turn)
                    || super::models::factory(tx)?.is_some()
                    || project.profile.provider_id != model.access_id
                    || project.profile.model_id != model.model_id
                {
                    super::models::require_available(tx, model)?;
                }
                super::models::apply(&mut project.profile, model);
                if !(direct || manual_turn) || previous.is_none() {
                    project.profile.reasoning_variant = super::models::command_reasoning(
                        tx,
                        owner.project_id,
                        intent_key,
                        role,
                        model,
                    )?;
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
                while manual_turn && unsent_discussion_reply(&parent) {
                    let Some(prior) = parent
                        .agent_spec
                        .as_ref()
                        .and_then(|s| s.continuation.as_ref())
                    else {
                        break;
                    };
                    let predecessor = super::command_storage::select(
                        tx,
                        "SELECT id FROM commands WHERE id=$1 AND stream_id=$2
                        AND rowid < (SELECT rowid FROM commands WHERE id=$3)",
                        params![
                            prior.previous_command_id.to_string(),
                            id.to_string(),
                            parent.id.to_string()
                        ],
                    )?
                    .pop()
                    .ok_or(StoreError::WorkConflict)?;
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
                let model_override = super::session_options::model(tx, parent.session_root())?;
                if let Some(reasoning) =
                    super::session_options::reasoning(tx, parent.session_root())?
                {
                    let selection = factory_protocol::models::ModelSelection {
                        access_id: project.profile.provider_id.clone(),
                        model_id: project.profile.model_id.clone(),
                    };
                    project.profile.reasoning_variant = super::models::reasoning_for_role(
                        tx,
                        owner.project_id,
                        if role.is_empty() { "implementer" } else { role },
                        &selection,
                        &reasoning,
                    )?
                    .variant()
                    .map(str::to_owned);
                }
                if !(can_continue_after(&parent, direct || intent_recovery || project_merger)
                    || deferred
                        && matches!(parent.state, CommandState::Pending | CommandState::Accepted))
                    || parent.runner_id != owner.runner_id
                    || parent.ownership_epoch != owner.ownership_epoch
                    || parent.agent_spec.as_ref().is_none_or(|s| {
                        // Optional integrations may disappear without
                        // invalidating the native session continuation.
                        !continuation_profile_matches(
                            &s.profile,
                            &project.profile,
                            model_override.as_ref(),
                        ) || !repo_skills.can_continue(s)
                    })
                {
                    return Err(StoreError::WorkConflict);
                }
                if continuation_requires_archive(&parent, intent_recovery, manual_turn, deferred) {
                    let archived:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$1 AND final_scan_complete)",[previous.to_string()],|r|r.get(0))?;
                    if !archived {
                        return Err(StoreError::WorkConflict);
                    }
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
                embedded_prompt!(
                    "shared/read-only-context.md",
                    prompt = prompt,
                    purpose = purpose
                )
            } else {
                let git = if workspace_spec
                    .as_ref()
                    .is_some_and(|s| s.target_git.is_some())
                {
                    embedded_prompt!("implementer/target-git-handoff.md")
                } else {
                    embedded_prompt!("implementer/worktree-tag-policy.md")
                };
                let mut prompt =
                    factory_core::prompts::implementer_prompt(prompt, &project.profile, git);
                if role.is_empty() && previous.is_none() {
                    if let [ticket] = owner.ticket_ids.as_slice() {
                        if super::tasks::interview_enabled(tx, *ticket)? {
                            prompt.push_str(embedded_prompt!("implementer/grill-me.md"));
                        }
                    }
                }
                prompt
            };
            let mut prompt = if let Some(import) = owner
                .checkpoint
                .as_ref()
                .filter(|_| !verbatim && role != "reviewer")
            {
                let saved = super::checkpoints::load(tx, import.command_id)?
                    .ok_or(StoreError::WorkConflict)?;
                embedded_prompt!(
                    "shared/checkpoint-context.md",
                    prompt = prompt,
                    command_id = import.command_id,
                    commit = import.commit,
                    context = super::checkpoints::prompt_metadata(&saved.context)?
                )
            } else {
                prompt
            };
            if !supervised
                && workspace_spec
                    .as_ref()
                    .and_then(|spec| spec.setup.as_ref())
                    .is_some_and(|setup| setup.repository_source == CHECKPOINT_REPOSITORY)
            {
                prompt.push_str(embedded_prompt!("implementer/checkpoint-commit.md"));
            }
            let mut images = Vec::new();
            let mut files = Vec::new();
            let input_ids = if previous.is_none() && role != MERGER_ROLE && !publication {
                &owner.ticket_ids[..]
            } else {
                &[]
            };
            for t in super::relational::tickets_for_ids(tx, input_ids)? {
                if t.draft {
                    return Err(StoreError::Invalid(
                        "Entwurf muss zuerst freigegeben werden",
                    ));
                }
                images.extend(t.images);
                files.extend(t.files);
            }
            validate_images(&images).map_err(StoreError::ValueInput)?;
            validate_files(&files).map_err(StoreError::Invalid)?;
            let factory_handoff = !supervised
                && !direct
                && !publication
                && role.is_empty()
                && workspace_spec
                    .as_ref()
                    .is_some_and(|w| w.target_git.is_none());
            let local_mcps =
                super::mcp::runtime_profile(tx, owner.project_id, owner.runner_id, &local_mcps)?;
            Some(AgentSpec {
                factory_handoff,
                user_prompt: if intent_recovery && !manual_turn {
                    Some(String::new())
                } else {
                    (role.is_empty() && &prompt != original_prompt).then(|| original_prompt.clone())
                },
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
            } else {
                CommandId::new()
            },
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
        if value.kind == CommandKind::PrepareWorkspace
            && (role == factory_protocol::directs::ROLE
                || matches!(role, "" | "implementer") && !owner.ticket_ids.is_empty())
        {
            value.agent_progress = Some(factory_protocol::directs::startup_progress(
                &value, "runner", "",
            ));
        }
        if let Some(agent) = value.agent_spec.as_mut() {
            configure(agent)?;
        }
        if !deferred {
            Self::queue_command(tx, &mut owner, &mut value)?;
            if value.kind == CommandKind::Checkpoint {
                super::checkpoints::create(tx, &value, &owner, result_origin)?;
            }
        }
        Ok(value)
    }
}
