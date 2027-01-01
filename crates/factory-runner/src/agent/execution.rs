use super::*;

pub(super) async fn advance(
    client: &OpenCodeClient,
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    factory: Option<(&FactoryClient, RegistrationId)>,
    startup: &crate::startup::Updates,
    admission: Option<&PromptAdmission>,
) -> Result<AgentProgress> {
    let command = record.command.clone();
    let initial_cancelled =
        tokio::task::block_in_place(|| journal.initial_prompt_cancelled(command.id))?;
    crate::containment::ready(record, args).await?;
    let spec = command
        .agent_spec
        .as_ref()
        .context("Agent specification missing")?;
    let mcp_names = crate::local_mcp::runtime_names(
        spec,
        args.id,
        args.managed_opencode.is_some(),
        args.containment.is_some(),
        Some(command.id),
    );
    let skill_names = spec
        .factory_skills
        .iter()
        .map(FactorySkillRef::runtime_id)
        .collect::<Vec<_>>();
    let mut permissions = factory_opencode::session_permissions(
        spec.read_only,
        spec.repo_skills.as_deref(),
        &skill_names,
        &mcp_names,
        args.managed_opencode.is_some(),
    );
    if spec.discussion {
        permissions = Some(factory_opencode::discussion_permissions());
    }
    let legacy_read_only = permissions.clone();
    if args.managed_opencode.is_some()
        && (spec.read_only || spec.discussion)
        && spec.role != factory_protocol::directs::ROLE
    {
        let rules = permissions
            .as_mut()
            .and_then(|rules| rules.as_array_mut())
            .context("Missing read-only permissions")?;
        rules.push(project_knowledge_permission());
        for action in &factory_protocol::settings_values::TOOLS[..2] {
            rules.push(serde_json::json!({"action":action,"resource":"*","effect":"allow"}));
        }
        for action in [
            "factory_list_runners",
            "factory_runner_logs",
            "factory_project_log",
            "factory_server_logs",
        ] {
            rules.push(serde_json::json!({"action":action,"resource":"*","effect":"allow"}));
        }
    }
    if args.managed_opencode.is_some() && spec.role == factory_protocol::directs::ROLE {
        let rules = permissions.get_or_insert_with(|| serde_json::json!([]));
        rules
            .as_array_mut()
            .context("Session permissions must be an array")?
            .extend(chat_analysis_permissions());
    }
    if args.managed_opencode.is_some() && agent_can_handoff(&command) {
        let rules = permissions.get_or_insert_with(|| serde_json::json!([]));
        rules
            .as_array_mut()
            .context("Session permissions must be an array")?
            .push(
                serde_json::json!({"action":FACTORY_HANDOFF_ACTION,"resource":"*","effect":"ask"}),
            );
    }
    if spec.role == factory_protocol::directs::ROLE || reviewed_merger(&command) {
        if permissions.is_none() {
            permissions = Some(serde_json::json!([]));
        }
        let rules = permissions
            .as_mut()
            .and_then(|rules| rules.as_array_mut())
            .context("Session permissions must be an array")?;
        if reviewed_merger(&command) {
            rules.push(serde_json::json!({"action":"question","resource":"*","effect":"deny"}));
        }
        if spec.role == factory_protocol::directs::ROLE {
            rules.push(serde_json::json!({"action":factory_protocol::directs::INTENT_APPROVAL,"resource":"*","effect":"ask"}));
            rules.push(serde_json::json!({"action":factory_protocol::directs::PROPOSE_FINISH,"resource":"*","effect":"ask"}));
        }
    }
    if spec.profile.provider_id.trim().is_empty() || spec.profile.model_id.trim().is_empty() {
        record.agent.as_mut().unwrap().recovery =
            Some(factory_protocol::AgentRecoveryAction::ModelMissing);
        return Ok(progress(&command, AgentPhase::Unknown, "Explicit project provider and model required; default model fallback is forbidden. No session or prompt sent."));
    }
    let configured = (
        spec.profile.provider_id.clone(),
        spec.profile.model_id.clone(),
    );
    if record
        .agent
        .as_ref()
        .and_then(|a| a.model.as_ref())
        .is_some_and(|model| model != &configured)
    {
        if record
            .agent
            .as_ref()
            .is_some_and(|a| !a.prompt_attempted && !a.session_attempted)
        {
            // Before creating a native session the immutable command is the
            // sole authority. No old turn or user work can be overwritten.
            record.agent.as_mut().unwrap().model = Some(configured.clone());
            tokio::task::block_in_place(|| journal.save(record))?;
        } else {
            record.agent.as_mut().unwrap().recovery =
                Some(factory_protocol::AgentRecoveryAction::ModelMismatch);
            return Ok(progress(&command,AgentPhase::Unknown,
                "Das gespeicherte Ausführungsmodell widerspricht dem unveränderlichen Auftrag; die bestehende Session bleibt erhalten."));
        }
    }
    if record
        .agent
        .as_ref()
        .context("Agent journal missing")?
        .model
        .is_none()
    {
        record.agent.as_mut().unwrap().model = Some(configured);
        tokio::task::block_in_place(|| journal.save(record))?;
    }
    let execution = record
        .agent
        .as_ref()
        .context("Agent journal missing")?
        .clone();
    ensure!(
        execution.endpoint == client.endpoint(),
        "OpenCode endpoint changed"
    );
    let session_id = command.session_id();
    if !initial_cancelled && !execution.prompt_attempted && !mcp_names.is_empty() {
        prompt_permissions::start_remote_mcps(client, record, factory);
    }
    let (provider, model) = execution.model.as_ref().context("Selected model missing")?;
    let message_id = agent_message_id(command.id);
    record.agent.as_mut().unwrap().recovery =
        Some(factory_protocol::AgentRecoveryAction::ReconnectOpenCode);
    let session = client.session(&session_id).await?;
    record.agent.as_mut().unwrap().recovery = None;
    let Some(session) = session else {
        record.agent.as_mut().unwrap().recovery =
            Some(factory_protocol::AgentRecoveryAction::WaitForSession);
        if execution.prompt_attempted && worker_session_recovery_scope(&command) {
            if client.active(&session_id).await?
                || args.managed_opencode.is_some()
                    && client.native_recovery_pending(&session_id).await?
            {
                return Ok(progress(&command, AgentPhase::Finalizing,
                    "OpenCode stellt die laufende native Ausführung wieder her; kein Ersatzkontext und kein Prompt gesendet."));
            }
            // A confirmed absence is terminal, not a reconnect retry. Keep both
            // admission flags: Factory must reconcile retained work in a NEW
            // command/context, never resubmit this command's input.
            return Ok(progress(&command, AgentPhase::Failed, WORKER_SESSION_LOST));
        }
        if spec.role == factory_protocol::releases::AGENT_ROLE
            && spec.continuation.is_some()
            && !execution.prompt_attempted
        {
            return Ok(progress(
                &command,
                AgentPhase::Failed,
                factory_protocol::releases::AGENT_SESSION_MISSING,
            ));
        }
        ensure!(
            spec.continuation.is_none(),
            "Continuation session missing; never recreate it"
        );
        if execution.session_attempted {
            record.question_snapshot = Some(Vec::new());
        }
        ensure!(
            !execution.session_attempted
                || !execution.prompt_attempted
                || restartable_controller(spec),
            "OpenCode-Session fehlt; erneutes Senden eines Worker-Prompts ist gesperrt"
        );
        // A successful GET returned 404 (not a failed observation). An unsent
        // prompt has executed no work; a tool-denied review cannot change the
        // checkout. Rebuild only those deterministic sessions. Attempt flags remain monotonic, including
        // during recovery; never erase a delivery boundary from the journal.
        if execution.session_attempted {
            ensure!(
                !client.active(&session_id).await?,
                "Automatic controller session is still active"
            );
        }
        record.agent.as_mut().unwrap().session_attempted = true;
        record.agent.as_mut().unwrap().recovery =
            Some(factory_protocol::AgentRecoveryAction::RestoreSession);
        tokio::task::block_in_place(|| journal.save(record))?;
        startup.show("session", "");
        if args.managed_opencode.is_some() && !spec.read_only && !spec.discussion {
            prepend_mcp_denials(&mut permissions, &managed_mcp_denials());
        }
        client
            .create_session(
                &session_id,
                &execution.workspace.path,
                &command.id.to_string(),
                provider,
                model,
                permissions.clone(),
                spec.role == factory_protocol::directs::ROLE,
            )
            .await?;
        record.agent.as_mut().unwrap().recovery = None;
        return Ok(progress(
            &command,
            AgentPhase::Starting,
            SESSION_CREATED_WITHOUT_PROMPT,
        ));
    };
    let model_matches =
        session["model"]["providerID"] == *provider && session["model"]["id"] == *model;
    let reasoning_matches = OpenCodeClient::session_reasoning_matches(
        &session,
        spec.profile.reasoning_variant.as_deref(),
    );
    // The pinned model governs initial admission, not session identity after
    // submission. Live selection changes the native model at a turn boundary
    // without changing this immutable command or interrupting in-flight tools.
    ensure!(
        session["id"] == session_id
            && session["metadata"]["factory_command"] == command.session_root().to_string()
            && (model_matches || execution.prompt_attempted || spec.continuation.is_some()),
        "Session identity changed"
    );
    if !execution.matches_session_directory(&command, &session) {
        if spec.continuation.is_some() && !execution.prompt_attempted {
            eprintln!(
                "OpenCode continuation {}: session directory no longer matches the pinned worktree",
                command.id
            );
            if spec.role == factory_protocol::releases::AGENT_ROLE
                && session["location"]["directory"]
                    .as_str()
                    .is_some_and(|path| std::path::Path::new(path).is_absolute())
                && !client.active(&session_id).await?
            {
                return Ok(progress(
                    &command,
                    AgentPhase::Failed,
                    factory_protocol::releases::AGENT_LOCATION_CHANGED,
                ));
            }
            return Ok(progress(
                &command,
                AgentPhase::Failed,
                WORKSPACE_IDENTITY_FAILURE,
            ));
        }
        anyhow::bail!("OpenCode session directory no longer matches the pinned worktree");
    }
    if initial_cancelled && !execution.prompt_attempted {
        record.agent.as_mut().unwrap().prompt_attempted = true;
        tokio::task::block_in_place(|| journal.save(record))?;
        return Ok(progress(
            &command,
            AgentPhase::Running,
            "Cancelled prompt skipped; preparing queued input",
        ));
    }
    let mut scoped_mcp_update = false;
    if args.managed_opencode.is_some() {
        if let Some((factory, registration)) = factory {
            crate::managed_opencode::sync_project_knowledge(args, factory, registration, &command)
                .await?;
            crate::managed_opencode::sync_values_grant(args, factory, registration, &command)
                .await?;
        }
    }
    if execution.prompt_attempted
        && !mcp_names.is_empty()
        && !spec.remote_mcps.is_empty()
        && factory.is_some_and(|(_, registration)| {
            execution.remote_mcp_registration != Some(registration)
        })
    {
        let legacy = crate::local_mcp::runtime_names(spec, args.id, true, false, None);
        if prompt_permissions::mcp_permission_change(
            &legacy,
            &mcp_names,
            session.get("permissions"),
            permissions.as_ref(),
        ) {
            prepend_mcp_denials(&mut permissions, &managed_mcp_denials());
            if let Some(rules) = &permissions {
                if let Err(error) = client.set_session_permissions(&session_id, rules).await {
                    eprintln!("MCP-Freigaben der laufenden Session konnten nicht aktualisiert werden: {error:#}");
                }
            }
        }
        register_prompt_mcps(client, record, factory).await?;
        tokio::task::block_in_place(|| journal.save(record))?;
    }
    if !execution.prompt_attempted {
        let observed = session.get("permissions").filter(|value| !value.is_null());
        let scope = managed_mcp_denials();
        let guarded = observed
            .and_then(|rules| rules.as_array())
            .is_some_and(|rules| rules.starts_with(&scope));
        if guarded && args.managed_opencode.is_some() && !spec.read_only && !spec.discussion {
            prepend_mcp_denials(&mut permissions, &scope);
        }
        if !spec.discussion
            && (args.managed_opencode.is_some()
                || spec.repo_skills.is_some()
                || !skill_names.is_empty()
                || !mcp_names.is_empty())
            && permissions.as_ref() != observed
        {
            if args.managed_opencode.is_some()
                && prompt_permissions::known_mcp_change(
                    journal,
                    &command,
                    args,
                    &mcp_names,
                    observed,
                    permissions.as_ref(),
                )?
            {
                if !guarded {
                    prepend_mcp_denials(&mut permissions, &scope);
                }
                if spec.continuation.is_some() {
                    scoped_mcp_update = true;
                } else {
                    client
                        .set_session_permissions(
                            &session_id,
                            permissions
                                .as_ref()
                                .context("Managed permissions missing")?,
                        )
                        .await?;
                }
            } else if legacy_chat_permissions(spec, observed, permissions.as_ref()) {
                client
                    .set_session_permissions(
                        &session_id,
                        permissions.as_ref().context("Chat permissions missing")?,
                    )
                    .await?;
            } else if args.managed_opencode.is_some()
                && (continuation_permission_upgrade(spec, &skill_names, &mcp_names, observed)
                    || spec.read_only
                        && spec.continuation.is_some()
                        && legacy_read_only.as_ref() == observed)
            {
                client
                    .set_session_permissions(
                        &session_id,
                        permissions
                            .as_ref()
                            .context("Managed permissions missing")?,
                    )
                    .await?;
            } else {
                return Ok(progress(
                    &command,
                    AgentPhase::Failed,
                    "OpenCode meldet abweichende Integrationsfreigaben; kein Prompt gesendet",
                ));
            }
        }
        if !spec.factory_skills.is_empty() {
            let (factory, registration) = factory.context("Factory-Skill-Verbindung fehlt")?;
            ensure!(
                args.managed_opencode.is_some() && !spec.read_only && execution.runtime.is_none(),
                "Factory-Skills benötigen verwaltete OpenCode-Ausführung"
            );
            let registration_path = args
                .opencode_registration
                .as_deref()
                .context("OpenCode-Registrierung fehlt")?;
            let mut expected = Vec::with_capacity(spec.factory_skills.len());
            for (reference, id) in spec.factory_skills.iter().zip(&skill_names) {
                let bundle = factory
                    .factory_skill_bundle(command.runner_id, registration, command.id, reference)
                    .await?;
                let path = match tokio::task::block_in_place(|| {
                    crate::factory_skills::install(registration_path, &bundle)
                }) {
                    Ok(path) => path,
                    Err(_) => {
                        return Ok(progress(
                            &command,
                            AgentPhase::Failed,
                            "Factory-Skill konnte nicht unverändert bereitgestellt werden",
                        ))
                    }
                };
                expected.push((id, path));
            }
            let catalog = client.repo_skill_paths(&execution.workspace.path).await?;
            let entries = catalog.as_array().context("Skill-Katalog fehlt")?;
            if expected.iter().any(|(id, path)| {
                !entries.iter().any(|entry| {
                    entry["id"] == **id
                        && entry["path"]
                            .as_str()
                            .is_some_and(|source| std::path::Path::new(source) == path)
                })
            }) {
                return Ok(progress(
                    &command,
                    AgentPhase::Starting,
                    "Wartet auf Factory-Skill-Katalog in OpenCode",
                ));
            }
        }
        if let Some(ids) = &spec.repo_skills {
            if !ids.is_empty() {
                let catalog = client.repo_skill_paths(&execution.workspace.path).await?;
                let entries = catalog.as_array().context("Skill-Katalog fehlt")?;
                for id in ids {
                    let path = std::path::Path::new(&execution.workspace.path)
                        .join(".opencode/skills")
                        .join(id)
                        .join("SKILL.md");
                    if !entries.iter().any(|entry| {
                        entry["id"] == *id
                            && entry["path"]
                                .as_str()
                                .is_some_and(|source| std::path::Path::new(source) == path)
                    }) {
                        return Ok(progress(&command, AgentPhase::Failed, format!("Repo-Skill {id} fehlt in OpenCode oder stammt aus einer anderen Quelle")));
                    }
                }
            }
        }
        if let Some(continuation) = &spec.continuation {
            let previous = journal
                .record(continuation.previous_command_id)?
                .context("Continuation predecessor journal missing")?;
            let prior = previous
                .agent
                .as_ref()
                .context("Predecessor execution missing")?;
            let reviewer = spec.role == "reviewer";
            let same_review = same_review_intent(spec, &previous.command);
            let recovering_failure = allows_failed_predecessor(
                spec,
                &previous.command,
                &previous.result,
            ) || same_review
                && matches!(&previous.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed);
            ensure!(
                previous.command.stream_id == command.stream_id
                    && previous.command.runner_id == command.runner_id
                    && previous.command.ownership_epoch == command.ownership_epoch
                    && previous.command.session_root() == command.session_root()
                    && (!reviewer || same_review)
                    && (matches!(previous.result,Some(CommandOutput::Agent {ref agent}) if matches!(agent.phase, AgentPhase::Succeeded | AgentPhase::Interrupted))
                        || session_stopped_without_result(&previous.result)
                        || recovering_failure)
                    && prior.endpoint == execution.endpoint
                    && same_continuation_workspace(
                        &spec.role,
                        &prior.workspace,
                        &execution.workspace
                    )
                    && prior.runtime == execution.runtime,
                "Continuation predecessor identity or completion differs"
            );
            let locally_captured =
                factory_protocol::interactive::background_archive(&previous.command)
                    && previous.reported
                    && journal.has_conversation_archive(previous.command.id);
            if !previous.archive.finished && !locally_captured && spec.discussion && spec.manual_turn
                // Older journals did not persist the discussion flag. The
                // server validates it on the pinned predecessor at admission.
                && previous.command.agent_spec.as_ref().is_some_and(|prior| prior.read_only)
                && matches!(&previous.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Succeeded)
            {
                if let Some((factory, registration)) = factory {
                    crate::archive::backfill_record(factory, journal, args, registration, previous)
                        .await?;
                }
                return Ok(progress(
                    &command,
                    AgentPhase::Starting,
                    "Antwort eingereiht; die vorherige Antwort wird noch archiviert.",
                ));
            }
            let unsent = !prior.prompt_attempted
                && previous
                    .command
                    .agent_spec
                    .as_ref()
                    .is_some_and(|spec| spec.continuation.is_some())
                && matches!(&previous.result, Some(CommandOutput::Agent { agent })
                    if agent.summary.starts_with(factory_protocol::releases::CONTINUATION_NOT_SENT));
            let native_chat =
                factory_protocol::directs::is_chat(&previous.command) && previous.reported;
            ensure!(
                previous.archive.finished || locally_captured || native_chat || unsent,
                "Continuation predecessor has neither a local capture nor a delivered archive"
            );
            let waiting = refresh_session_questions(client, record).await?;
            tokio::task::block_in_place(|| journal.save(record))?;
            if let Some(progress) = continuation_busy(client, &command).await? {
                // The predecessor can be active precisely because a native
                // factory_handoff permission is awaiting its automatic reply.
                // Keep delivering questions while the next prompt is unsent;
                // otherwise both sides wait forever.
                return Ok(progress);
            }
            if waiting > 0 {
                return Ok(progress(&command, AgentPhase::Starting,
                    format!("OpenCode hat {waiting} offene Fragen oder Tool-Freigaben in {session_id}. Der Folgeprompt wurde noch nicht gesendet.")));
            }
            for kind in ["inbox", "form", "permission"] {
                ensure!(
                    client
                        .session_items(&session_id, kind)
                        .await?
                        .as_array()
                        .context("Invalid session items")?
                        .iter()
                        .all(|item| !blocks_session_completion(kind, item)),
                    "Session has pending work before continuation"
                );
            }
            let messages = client
                .session_items(&session_id, "message?type=assistant&order=desc&limit=1")
                .await?;
            let previous_assistant = messages
                .as_array()
                .context("Invalid assistant messages")?
                .first()
                .and_then(|m| m["id"].as_str())
                .map(String::from);
            ensure!(
                previous_assistant.is_some()
                    || matches!(&previous.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Interrupted)
                    || session_stopped_without_result(&previous.result)
                    || recovering_failure,
                "Previous assistant missing"
            );
            record.agent.as_mut().unwrap().previous_assistant = previous_assistant;
            if scoped_mcp_update {
                client
                    .set_session_permissions(
                        &session_id,
                        permissions
                            .as_ref()
                            .context("Managed permissions missing")?,
                    )
                    .await?;
            }
            if !model_matches || !reasoning_matches {
                let prior_spec = previous
                    .command
                    .agent_spec
                    .as_ref()
                    .context("Previous model missing")?;
                ensure!(
                    session["model"]["providerID"] == prior_spec.profile.provider_id
                        && session["model"]["id"] == prior_spec.profile.model_id,
                    "OpenCode model is neither the previous nor the selected model"
                );
                client
                    .set_session_model_variant(
                        &session_id,
                        provider,
                        model,
                        spec.profile.reasoning_variant.as_deref(),
                    )
                    .await?;
            }
        }
        if spec.continuation.is_none() && model_matches && !reasoning_matches {
            client
                .set_session_model_variant(
                    &session_id,
                    provider,
                    model,
                    spec.profile.reasoning_variant.as_deref(),
                )
                .await?;
        }
        if spec.discussion && session.get("permissions") != permissions.as_ref() {
            ensure!(
                spec.continuation.is_some(),
                "OpenCode did not apply discussion permissions"
            );
            client
                .set_session_permissions(
                    &session_id,
                    permissions.as_ref().context("Missing discussion rules")?,
                )
                .await?;
        }
        if spec.read_only && !spec.discussion {
            // The preflight above has either verified these exact rules or
            // replaced the verified legacy read-only rules for this continuation.
            ensure!(
                permissions.as_ref() == session.get("permissions")
                    || args.managed_opencode.is_some()
                        && spec.continuation.is_some()
                        && legacy_read_only.as_ref() == session.get("permissions"),
                "Read-only tool permissions changed"
            );
        }
        // Older Runners archived each review as a one-shot decision. Reopen
        // only after checking the exact predecessor and read-only permissions.
        if spec.role == "reviewer"
            && spec.continuation.is_some()
            && session["time"]["archived"]
                .as_u64()
                .is_some_and(|time| time > 0)
        {
            client.set_session_archived(&session_id, false).await?;
        }
        let current = tokio::task::block_in_place(|| {
            crate::publication::execution_workspace(journal, record, args, false)
        });
        let current = match current {
            Ok(current) => current,
            Err(error) if spec.role == factory_protocol::releases::AGENT_ROLE => {
                eprintln!(
                    "Release Agent checkout verification for {} failed: {error:#}",
                    command.id
                );
                return Ok(progress(
                    &command,
                    AgentPhase::Failed,
                    factory_protocol::releases::AGENT_CHECKOUT_UNAVAILABLE,
                ));
            }
            Err(error) => return Err(error),
        };
        if !same_continuation_workspace(&spec.role, &execution.workspace, &current) {
            if spec.role == factory_protocol::releases::AGENT_ROLE {
                return Ok(progress(
                    &command,
                    AgentPhase::Failed,
                    factory_protocol::releases::AGENT_CHECKOUT_UNAVAILABLE,
                ));
            }
            anyhow::bail!("Workspace identity changed before prompt");
        }
        // Mark cache ownership before filesystem writes, including partial preparation failures.
        let input_prompt = if agent_can_handoff(&command) {
            format!(
                "{}\n{}",
                spec.prompt,
                factory_core::prompts::implementer_handoff(spec.manual_turn)
            )
        } else if spec.role == factory_protocol::releases::AGENT_ROLE {
            let project = command
                .workspace_spec
                .as_ref()
                .context("Project Engineer workspace missing")?
                .project_id;
            let cache = crate::project_checks::cache(
                args.workspace_root
                    .as_deref()
                    .context("Runner workspace missing")?,
                project,
            )?;
            format!("Runner-owned project tool/build cache: {}. Validation and Release receive this path as \
                FACTORY_PROJECT_CACHE. Install tools only in this cache or other project-local caches; \
                do not hardcode this machine-specific path into committed scripts.\n\n{}",
                crate::workspace::git_path(&cache)?,spec.prompt)
        } else {
            spec.prompt.clone()
        };
        record.agent.as_mut().unwrap().input_prompt = Some(input_prompt.clone());
        tokio::task::block_in_place(|| journal.save(record))?;
        let prompt = match tokio::task::block_in_place(|| {
            crate::input_files::restore_for_command(
                journal,
                std::path::Path::new(&current.path),
                &command,
            )?;
            crate::input_files::prepare_for_command(
                std::path::Path::new(&current.path),
                &command,
                &input_prompt,
                &spec.files,
            )
        }) {
            Ok(prompt) => prompt,
            Err(error) => {
                eprintln!("Input preparation for {} failed: {error:#}", command.id);
                return Err(error).context(
                    "Die Anhänge konnten im verwalteten Arbeitsbereich nicht bereitgestellt werden",
                );
            }
        };
        if !tokio::task::block_in_place(|| journal.begin_chat_checkout(record))? {
            return Ok(progress(&command, AgentPhase::Starting,
                "Wartet auf den laufenden Checkout-Sync; Prompt wird anschließend automatisch zugestellt"));
        }
        if !mcp_names.is_empty() {
            // Optional authorization and transport run independently of delivery.
            startup.show("harness", "");
            // Preserve the exact prepared message before any registration write.
            record.agent.as_mut().unwrap().input_prompt = Some(prompt.clone());
            tokio::task::block_in_place(|| journal.save(record))?;
            register_prompt_mcps(client, record, factory).await?;
        }
        startup.show("send", "");
        admit_prepared_prompt_cancellable(client, journal, record, &prompt, factory, admission)
            .await?;
        let review = spec.role == "reviewer" && restartable_controller(spec);
        if review || reconciles_prompt_admission(&command) {
            // The POST receipt is for the inbox, not delivery. Check the exact
            // message now, so a running turn needn't wait for another Runner poll.
            if let Some(message) = client.message(&session_id, &message_id).await? {
                validate_projected_prompt(&message, &prompt, spec)?;
                // An inbox receipt alone is not reviewer activity. Check the
                // native session now rather than waiting for the next pass.
                if review && !client.active(&session_id).await? {
                    return Ok(progress(
                        &command,
                        AgentPhase::Starting,
                        "Review prompt delivered",
                    ));
                }
                crate::startup::report_delivery(&mut record.command, &message, factory).await?;
                return Ok(progress(
                    &command,
                    AgentPhase::Running,
                    "OpenCode received the prompt",
                ));
            }
            return Ok(progress(
                &command,
                AgentPhase::Starting,
                factory_protocol::directs::PROMPT_DELIVERY_WAIT,
            ));
        }
        return Ok(progress(
            &command,
            if restartable_controller(spec) {
                AgentPhase::Starting
            } else {
                AgentPhase::Running
            },
            "Prompt durably admitted",
        ));
    }
    super::observed_turn::ObservedTurn {
        command,
        execution,
        session,
        session_id,
        message_id,
        permissions,
        initial_cancelled,
    }
    .reconcile(client, journal, record, args, factory, admission)
    .await
}
