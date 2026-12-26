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
    let initial_cancelled = tokio::task::block_in_place(|| journal.initial_prompt_cancelled(command.id))?;
    crate::containment::ready(record, args).await?;
    let spec = command
        .agent_spec
        .as_ref()
        .context("Agent specification missing")?;
    let manual_session = factory_protocol::directs::is_manual_role(&spec.role);
    let interactive_admission = reconciles_prompt_admission(&command);
    let mcp_names = crate::local_mcp::runtime_names(spec, args.id,
        args.managed_opencode.is_some(), args.containment.is_some());
    let skill_names = spec.factory_skills.iter().map(FactorySkillRef::runtime_id).collect::<Vec<_>>();
    let mut permissions = factory_opencode::session_permissions(spec.read_only, spec.repo_skills.as_deref(), &skill_names, &mcp_names, args.managed_opencode.is_some());
    if spec.discussion {
        permissions = Some(factory_opencode::discussion_permissions());
    }
    let legacy_read_only = permissions.clone();
    if args.managed_opencode.is_some() && (spec.read_only || spec.discussion)
        && spec.role != factory_protocol::directs::ROLE {
        let rules = permissions.as_mut().and_then(|rules| rules.as_array_mut()).context("Missing read-only permissions")?;
        rules.push(project_knowledge_permission());
        for action in &factory_protocol::settings_values::TOOLS[..2] {
            rules.push(serde_json::json!({"action":action,"resource":"*","effect":"allow"}));
        }
        for action in ["factory_list_runners", "factory_runner_logs"] {
            rules.push(serde_json::json!({"action":action,"resource":"*","effect":"allow"}));
        }
    }
    if args.managed_opencode.is_some() && spec.role == factory_protocol::directs::ROLE {
        let rules = permissions.get_or_insert_with(|| serde_json::json!([]));
        rules.as_array_mut().context("Session permissions must be an array")?
            .extend(chat_analysis_permissions());
    }
    if args.managed_opencode.is_some() && agent_can_handoff(&command) {
        let rules = permissions.get_or_insert_with(|| serde_json::json!([]));
        rules.as_array_mut().context("Session permissions must be an array")?
            .push(serde_json::json!({"action":FACTORY_HANDOFF_ACTION,"resource":"*","effect":"ask"}));
    }
    if spec.role == factory_protocol::directs::ROLE || reviewed_merger(&command) {
        if permissions.is_none() {
            permissions = Some(serde_json::json!([]));
        }
        let rules = permissions.as_mut().and_then(|rules| rules.as_array_mut())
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
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::ModelMissing);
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
        if record.agent.as_ref().is_some_and(|a|!a.prompt_attempted&&!a.session_attempted) {
            // Before creating a native session the immutable command is the
            // sole authority. No old turn or user work can be overwritten.
            record.agent.as_mut().unwrap().model=Some(configured.clone());
            tokio::task::block_in_place(||journal.save(record))?;
        } else {
            record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::ModelMismatch);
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
    let (provider, model) = execution.model.as_ref().context("Selected model missing")?;
    let message_id = agent_message_id(command.id);
    record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::ReconnectOpenCode);
    let session = client.session(&session_id).await?;
    record.agent.as_mut().unwrap().recovery=None;
    let Some(session) = session else {
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::WaitForSession);
        if execution.prompt_attempted && worker_session_recovery_scope(&command) {
            if client.active(&session_id).await?
                || args.managed_opencode.is_some() && client.native_recovery_pending(&session_id).await? {
                return Ok(progress(&command, AgentPhase::Finalizing,
                    "OpenCode stellt die laufende native Ausführung wieder her; kein Ersatzkontext und kein Prompt gesendet."));
            }
            // A confirmed absence is terminal, not a reconnect retry. Keep both
            // admission flags: Factory must reconcile retained work in a NEW
            // command/context, never resubmit this command's input.
            return Ok(progress(&command, AgentPhase::Failed, WORKER_SESSION_LOST));
        }
        if spec.role == factory_protocol::releases::AGENT_ROLE && spec.continuation.is_some()
            && !execution.prompt_attempted {
            return Ok(progress(&command, AgentPhase::Failed, factory_protocol::releases::AGENT_SESSION_MISSING));
        }
        ensure!(
            spec.continuation.is_none(),
            "Continuation session missing; never recreate it"
        );
        if execution.session_attempted {
            record.question_snapshot = Some(Vec::new());
        }
        ensure!(
            !execution.session_attempted || !execution.prompt_attempted || restartable_controller(spec),
            "OpenCode-Session fehlt; erneutes Senden eines Worker-Prompts ist gesperrt"
        );
        // A successful GET returned 404 (not a failed observation). An unsent
        // prompt has executed no work; a tool-denied review cannot change the
        // checkout. Rebuild only those deterministic sessions. Attempt flags remain monotonic, including
        // during recovery; never erase a delivery boundary from the journal.
        if execution.session_attempted {
            ensure!(!client.active(&session_id).await?, "Automatic controller session is still active");
        }
        record.agent.as_mut().unwrap().session_attempted = true;
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::RestoreSession);
        tokio::task::block_in_place(|| journal.save(record))?;
        startup.show("session", "");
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
        record.agent.as_mut().unwrap().recovery=None;
        return Ok(progress(
            &command,
            AgentPhase::Starting,
            SESSION_CREATED_WITHOUT_PROMPT,
        ));
    };
    let model_matches = session["model"]["providerID"] == *provider && session["model"]["id"] == *model;
    ensure!(
        session["id"] == session_id
            && session["metadata"]["factory_command"] == command.session_root().to_string()
            && (model_matches || spec.continuation.is_some() && !execution.prompt_attempted),
        "Session identity changed"
    );
    if !execution.matches_session_directory(&command, &session) {
        if spec.continuation.is_some() && !execution.prompt_attempted {
            eprintln!("OpenCode continuation {}: session directory no longer matches the pinned worktree", command.id);
            if spec.role == factory_protocol::releases::AGENT_ROLE
                && session["location"]["directory"].as_str().is_some_and(|path| std::path::Path::new(path).is_absolute())
                && !client.active(&session_id).await?
            {
                return Ok(progress(&command, AgentPhase::Failed, factory_protocol::releases::AGENT_LOCATION_CHANGED));
            }
            return Ok(progress(&command, AgentPhase::Failed, WORKSPACE_IDENTITY_FAILURE));
        }
        anyhow::bail!("OpenCode session directory no longer matches the pinned worktree");
    }
    if initial_cancelled && !execution.prompt_attempted {
        record.agent.as_mut().unwrap().prompt_attempted = true;
        tokio::task::block_in_place(|| journal.save(record))?;
        return Ok(progress(&command, AgentPhase::Running, "Cancelled prompt skipped; preparing queued input"));
    }
    let mut scoped_mcp_update = false;
    if args.managed_opencode.is_some() {
        if let Some((factory, registration)) = factory {
            crate::managed_opencode::sync_project_knowledge(args, factory, registration, &command).await?;
            crate::managed_opencode::sync_values_grant(args, factory, registration, &command).await?;
        }
    }
    if !execution.prompt_attempted {
        let observed = session.get("permissions").filter(|value| !value.is_null());
        let scope = managed_mcp_denials();
        let guarded = observed.and_then(|rules| rules.as_array()).is_some_and(|rules| rules.starts_with(&scope));
        if guarded && args.managed_opencode.is_some() && !spec.read_only && !spec.discussion {
            prepend_mcp_denials(&mut permissions, &scope);
        }
        if !spec.discussion && (args.managed_opencode.is_some() || spec.repo_skills.is_some() || !skill_names.is_empty() || !mcp_names.is_empty())
            && permissions.as_ref() != observed
        {
            let mcp_change = if let Some(continuation) = &spec.continuation {
                let previous = journal.record(continuation.previous_command_id)?;
                let prior = previous.as_ref().filter(|prior| prior.command.session_root() == command.session_root()
                    && prior.command.stream_id == command.stream_id && prior.command.runner_id == command.runner_id
                    && prior.command.ownership_epoch == command.ownership_epoch
                    && (prior.archive.finished || prior.reported && (factory_protocol::directs::is_chat(&prior.command)
                        || journal.has_conversation_archive(prior.command.id))))
                    .and_then(|prior| prior.command.agent_spec.as_ref());
                if let Some(prior) = prior.filter(|prior| !prior.read_only && !spec.read_only) {
                    let old = crate::local_mcp::runtime_names(prior, args.id,
                        args.managed_opencode.is_some(), args.containment.is_some());
                    mcp_permission_change(&old, &mcp_names, observed, permissions.as_ref())
                } else { false }
            } else { false };
            if args.managed_opencode.is_some() && mcp_change {
                if !guarded { prepend_mcp_denials(&mut permissions, &scope); }
                scoped_mcp_update = true;
            } else if legacy_chat_permissions(spec, observed, permissions.as_ref()) {
                client.set_session_permissions(&session_id, permissions.as_ref().context("Chat permissions missing")?).await?;
            } else if args.managed_opencode.is_some() && (continuation_permission_upgrade(spec, &skill_names, &mcp_names, observed)
                || spec.read_only && spec.continuation.is_some() && legacy_read_only.as_ref() == observed) {
                client.set_session_permissions(&session_id, permissions.as_ref().context("Managed permissions missing")?).await?;
            } else {
                return Ok(progress(&command, AgentPhase::Failed, "OpenCode meldet abweichende Integrationsfreigaben; kein Prompt gesendet"));
            }
        }
        if !spec.factory_skills.is_empty() {
            let (factory, registration) = factory.context("Factory-Skill-Verbindung fehlt")?;
            ensure!(args.managed_opencode.is_some() && !spec.read_only && execution.runtime.is_none(), "Factory-Skills benötigen verwaltete OpenCode-Ausführung");
            let registration_path = args.opencode_registration.as_deref().context("OpenCode-Registrierung fehlt")?;
            let mut expected = Vec::with_capacity(spec.factory_skills.len());
            for (reference, id) in spec.factory_skills.iter().zip(&skill_names) {
                let bundle = factory.factory_skill_bundle(command.runner_id,registration,command.id,reference).await?;
                let path = match tokio::task::block_in_place(|| crate::factory_skills::install(registration_path,&bundle)) {
                    Ok(path) => path,
                    Err(_) => return Ok(progress(&command,AgentPhase::Failed,"Factory-Skill konnte nicht unverändert bereitgestellt werden")),
                };
                expected.push((id,path));
            }
            let catalog = client.repo_skill_paths(&execution.workspace.path).await?;
            let entries = catalog.as_array().context("Skill-Katalog fehlt")?;
            if expected.iter().any(|(id,path)| !entries.iter().any(|entry|
                entry["id"] == **id && entry["path"].as_str().is_some_and(|source| std::path::Path::new(source) == path)
            )) {
                return Ok(progress(&command,AgentPhase::Starting,"Wartet auf Factory-Skill-Katalog in OpenCode"));
            }
        }
        if let Some(ids) = &spec.repo_skills {
            if !ids.is_empty() {
                let catalog = client.repo_skill_paths(&execution.workspace.path).await?;
                let entries = catalog.as_array().context("Skill-Katalog fehlt")?;
                for id in ids {
                    let path = std::path::Path::new(&execution.workspace.path)
                        .join(".opencode/skills").join(id).join("SKILL.md");
                    if !entries.iter().any(|entry| entry["id"] == *id
                        && entry["path"].as_str().is_some_and(|source| std::path::Path::new(source) == path)) {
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
            let recovering_failure = allows_failed_predecessor(spec, &previous.command, &previous.result)
                || same_review && matches!(&previous.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed);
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
                    && same_continuation_workspace(&spec.role, &prior.workspace, &execution.workspace)
                    && prior.runtime == execution.runtime,
                "Continuation predecessor identity or completion differs"
            );
            let locally_captured = factory_protocol::interactive::background_archive(&previous.command)
                && previous.reported && journal.has_conversation_archive(previous.command.id);
            if !previous.archive.finished && !locally_captured && spec.discussion && spec.manual_turn
                // Older journals did not persist the discussion flag. The
                // server validates it on the pinned predecessor at admission.
                && previous.command.agent_spec.as_ref().is_some_and(|prior| prior.read_only)
                && matches!(&previous.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Succeeded)
            {
                if let Some((factory, registration)) = factory {
                    crate::archive::backfill_record(factory, journal, args, registration, previous).await?;
                }
                return Ok(progress(&command, AgentPhase::Starting,
                    "Antwort eingereiht; die vorherige Antwort wird noch archiviert."));
            }
            let unsent = !prior.prompt_attempted
                && previous.command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_some())
                && matches!(&previous.result, Some(CommandOutput::Agent { agent })
                    if agent.summary.starts_with(factory_protocol::releases::CONTINUATION_NOT_SENT));
            let native_chat = factory_protocol::directs::is_chat(&previous.command) && previous.reported;
            ensure!(previous.archive.finished || locally_captured || native_chat || unsent,
                "Continuation predecessor has neither a local capture nor a delivered archive");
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
                        .iter().all(|item| !blocks_session_completion(kind, item)),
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
                client.set_session_permissions(&session_id, permissions.as_ref().context("Managed permissions missing")?).await?;
            }
            if !model_matches {
                let prior_spec = previous.command.agent_spec.as_ref().context("Previous model missing")?;
                ensure!(session["model"]["providerID"] == prior_spec.profile.provider_id
                    && session["model"]["id"] == prior_spec.profile.model_id,
                    "OpenCode model is neither the previous nor the selected model");
                client.set_session_model(&session_id, provider, model).await?;
            }
        }
        if spec.discussion && session.get("permissions") != permissions.as_ref() {
            ensure!(spec.continuation.is_some(), "OpenCode did not apply discussion permissions");
            client.set_session_permissions(&session_id, permissions.as_ref().context("Missing discussion rules")?).await?;
        }
        if spec.read_only && !spec.discussion {
            // The preflight above has either verified these exact rules or
            // replaced the verified legacy read-only rules for this continuation.
            ensure!(permissions.as_ref() == session.get("permissions")
                || args.managed_opencode.is_some() && spec.continuation.is_some()
                    && legacy_read_only.as_ref() == session.get("permissions"), "Read-only tool permissions changed");
        }
        // Older Runners archived each review as a one-shot decision. Reopen
        // only after checking the exact predecessor and read-only permissions.
        if spec.role == "reviewer" && spec.continuation.is_some()
            && session["time"]["archived"].as_u64().is_some_and(|time| time > 0)
        {
            client.set_session_archived(&session_id, false).await?;
        }
        let current = tokio::task::block_in_place(|| crate::publication::execution_workspace(journal, record, args, false));
        let current = match current {
            Ok(current) => current,
            Err(error) if spec.role == factory_protocol::releases::AGENT_ROLE => {
                eprintln!("Release Agent checkout verification for {} failed: {error:#}", command.id);
                return Ok(progress(&command, AgentPhase::Failed, factory_protocol::releases::AGENT_CHECKOUT_UNAVAILABLE));
            }
            Err(error) => return Err(error),
        };
        if !same_continuation_workspace(&spec.role, &execution.workspace, &current) {
            if spec.role == factory_protocol::releases::AGENT_ROLE {
                return Ok(progress(&command, AgentPhase::Failed, factory_protocol::releases::AGENT_CHECKOUT_UNAVAILABLE));
            }
            anyhow::bail!("Workspace identity changed before prompt");
        }
        // Mark cache ownership before filesystem writes, including partial preparation failures.
        let input_prompt = if agent_can_handoff(&command) {
            format!("{}\n{}", spec.prompt, factory_core::prompts::implementer_handoff(spec.manual_turn))
        } else if spec.role==factory_protocol::releases::AGENT_ROLE {
            let project=command.workspace_spec.as_ref().context("Project Engineer workspace missing")?.project_id;
            let cache=crate::project_checks::cache(args.workspace_root.as_deref().context("Runner workspace missing")?,project)?;
            format!("Runner-owned project tool/build cache: {}. Validation and Release receive this path as \
                FACTORY_PROJECT_CACHE. Install tools only in this cache or other project-local caches; \
                do not hardcode this machine-specific path into committed scripts.\n\n{}",
                crate::workspace::git_path(&cache)?,spec.prompt)
        } else { spec.prompt.clone() };
        record.agent.as_mut().unwrap().input_prompt = Some(input_prompt.clone());
        tokio::task::block_in_place(|| journal.save(record))?;
        let prompt = match tokio::task::block_in_place(|| {
            crate::input_files::restore_for_command(journal, std::path::Path::new(&current.path), &command)?;
            crate::input_files::prepare_for_command(std::path::Path::new(&current.path), &command, &input_prompt, &spec.files)
        }) {
            Ok(prompt) => prompt,
            Err(error) => {
                eprintln!("Input preparation for {} failed: {error:#}", command.id);
                return Err(error).context("Die Anhänge konnten im verwalteten Arbeitsbereich nicht bereitgestellt werden");
            }
        };
        if !mcp_names.is_empty() {
            // Optional authorization and transport run independently of delivery.
            startup.show("harness", "");
            // Preserve the exact prepared message before any registration write.
            record.agent.as_mut().unwrap().input_prompt = Some(prompt.clone());
            tokio::task::block_in_place(|| journal.save(record))?;
            register_prompt_mcps(client, record, factory).await?;
        }
        startup.show("send", "");
        admit_prepared_prompt_cancellable(client, journal, record, &prompt, factory, admission).await?;
        if interactive_admission {
            // The POST receipt is for the inbox, not delivery. Check the exact
            // message now, so a running turn needn't wait for another Runner poll.
            if let Some(message) = client.message(&session_id, &message_id).await? {
                validate_projected_prompt(&message, &prompt, spec)?;
                crate::startup::report_delivery(&mut record.command, &message, factory).await?;
                return Ok(progress(&command, AgentPhase::Running, "OpenCode received the prompt"));
            }
            return Ok(progress(&command, AgentPhase::Starting, factory_protocol::directs::PROMPT_DELIVERY_WAIT));
        }
        return Ok(progress(
            &command,
            if restartable_controller(spec) {
                AgentPhase::Starting
            } else { AgentPhase::Running },
            "Prompt durably admitted",
        ));
    }
    let message = client.message(&session_id, &message_id).await?;
    let prompt_created = message
        .as_ref()
        .and_then(|m| m.pointer("/time/created"))
        .and_then(|v| v.as_f64());
    let mut prompt_queued = false;
    let mut queued_created = None;
    let admitted = if initial_cancelled {
        true // Only other, unchanged prompts may now use this session.
    } else if let Some(message) = &message {
        validate_projected_prompt(message, execution.input_prompt.as_deref().unwrap_or(&spec.prompt), spec)?;
        crate::startup::report_delivery(&mut record.command, message, factory).await?;
        true
    } else {
        let inbox = client.session_items(&session_id, "inbox").await?;
        let pending = inbox
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == message_id);
        if let Some(pending) = pending {
            prompt_queued = true;
            queued_created = pending.pointer("/time/created").and_then(serde_json::Value::as_f64);
            ensure!(
                pending["payload"]["text"] == execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                "Inbox prompt differs"
            );
            ensure!(
                spec.images.is_empty()
                    || pending["payload"]["metadata"]["factory_images"]
                        == image_digest(&spec.images),
                "Inbox image prompt differs"
            );
            ensure!(
                spec.files.is_empty()
                    || pending["payload"]["metadata"]["factory_files"] == files_digest(&spec.files),
                "Inbox file prompt differs"
            );
        }
        false
    };
    let cancelling = tokio::task::block_in_place(|| journal.failed_inbox_cancellation_requested(command.id))?;
    if cancelling || execution.queued_prompt.is_none() && prompt_queued
        && failed_prompt_outcome(&session, queued_created, false)
        && !client.active(&session_id).await?
    {
        // Persist the cancellation outbox before touching native state. A crash
        // after DELETE must still finish this same command, never replay it.
        if !cancelling {
            tokio::task::block_in_place(|| journal.request_failed_inbox_cancellation(command.id))?;
        }
        client.cancel_inbox_prompt(&session_id, &message_id).await?;
        let inbox = client.session_items(&session_id, "inbox").await?;
        let delivered = client.message(&session_id, &message_id).await?;
        let queued = inbox.as_array().unwrap().iter().any(|item| item["id"] == message_id);
        match failed_inbox_resolution(queued, delivered.is_some()) {
            FailedInboxResolution::Delivered => {
                validate_projected_prompt(delivered.as_ref().unwrap(),
                    execution.input_prompt.as_deref().unwrap_or(&spec.prompt), spec)?;
                tokio::task::block_in_place(|| journal.clear_failed_inbox_cancellation(command.id))?;
                return Ok(progress(&command, AgentPhase::Running, "OpenCode delivered the prompt before inbox cancellation"));
            }
            FailedInboxResolution::Pending => return Ok(progress(&command, AgentPhase::Starting,
                "OpenCode failed before prompt delivery; cancelling its pending inbox item")),
            FailedInboxResolution::Cancelled => return Ok(progress(&command, AgentPhase::Failed,
                "OpenCode failed before prompt delivery; pending inbox item cancelled; prompt and worktree retained")),
        }
    }
    let waiting = refresh_session_questions(client, record).await?;
    if admitted {
        if let Some((factory, registration)) = factory {
            if !process_steering(factory,registration,record,client,&session_id).await {
                return Ok(progress(&command,AgentPhase::Running,
                    "Queue-Aktionen werden mit Factory und OpenCode abgeglichen; automatisches Starten wartet auf die Serverantwort"));
            }
            if let Some(next) = poll_followup(factory, registration, record, false).await? {
                let after=record.agent.as_ref().and_then(|e|e.queued_prompt).map_or(0,|(sequence,_)|sequence);
                let deliveries=factory.poll_prompt_delivery(command.runner_id,registration,command.id,
                    &PromptDeliveryPoll {ownership_epoch:command.ownership_epoch,after,observations:vec![]}).await?;
                if deliveries.iter().any(|s|s.sequence==next.sequence && s.requested==PromptDelivery::Cancel) {
                    // A withdrawal accepted before native admission must not
                    // submit the input merely to delete it afterwards. Persist
                    // the cursor first; reconciliation still checks for a native
                    // item left behind by a previously lost admission receipt.
                    record.agent.as_mut().unwrap().queued_prompt=Some((next.sequence,next.input.request_id));
                    record_idle_observation(journal,record,false)?;
                    tokio::task::block_in_place(||journal.save(record))?;
                    process_steering(factory,registration,record,client,&session_id).await;
                    return Ok(progress(&command,AgentPhase::Running,"Withdrawing the waiting prompt without resubmission"));
                }
                let current = tokio::task::block_in_place(|| crate::publication::execution_workspace(journal, record, args, false))?;
                ensure!(current == execution.workspace, "Workspace identity changed before queued prompt");
                if !next.input.files.is_empty() {
                    record.agent.as_mut().unwrap().input_batches.entry(files_digest(&next.input.files))
                        .or_insert_with(|| next.input.files.clone());
                    record.agent.as_mut().unwrap().inputs_cleaned = false;
                    tokio::task::block_in_place(|| journal.save(record))?;
                }
                let prepared = match tokio::task::block_in_place(|| {
                    crate::input_files::restore_for_command(journal, std::path::Path::new(&current.path), &command)?;
                    crate::input_files::prepare_for_command(std::path::Path::new(&current.path), &command, &next.input.prompt, &next.input.files)
                }) {
                    Ok(prompt) => prompt,
                    Err(error) => {
                        eprintln!("Queued input preparation for {} failed: {error:#}", command.id);
                        return Ok(progress(&command, AgentPhase::Unknown,
                            "Runner-Anhänge nicht verfügbar. Freien Speicher und Zugriffsrechte prüfen; Factory versucht die Bereitstellung erneut. Veränderte Kopien müssen vor einem Neustart gesichert werden."));
                    }
                };
                let prompt = record.agent.as_ref().unwrap().queued_input_prompt.as_ref()
                    .filter(|(request, _)| *request == next.input.request_id)
                    .map(|(_, text)| text.clone()).unwrap_or(prepared);
                record.agent.as_mut().unwrap().queued_input_prompt = Some((next.input.request_id, prompt.clone()));
                tokio::task::block_in_place(|| journal.save(record))?;
                record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::DeliverFollowup);
                if let Err(error) = deliver_followup(client, &session_id, &next, &prompt).await {
                    record_idle_observation(journal, record, false)?;
                    return Ok(progress(&command, AgentPhase::Running,
                        format!("OpenCode-Zwischenprompt wird erneut zugestellt: {error:#}")));
                }
                record.agent.as_mut().unwrap().recovery=None;
                record.agent.as_mut().unwrap().queued_prompt = Some((next.sequence, next.input.request_id));
                record_idle_observation(journal, record, false)?;
                tokio::task::block_in_place(|| journal.save(record))?;
                process_steering(factory, registration, record, client, &session_id).await;
                return Ok(progress(&command, AgentPhase::Running, "Follow-up admitted to the OpenCode queue"));
            }
        }
    }
    if execution.queued_prompt.is_some() {
        record.agent.as_mut().unwrap().recovery = Some(factory_protocol::AgentRecoveryAction::DeliverFollowup);
        match resume_followups(client, &session_id, waiting).await {
            Ok(true) => {
                record.agent.as_mut().unwrap().recovery = None;
                record_idle_observation(journal, record, false)?;
                let summary = if waiting > 0 {
                    format!("Zwischenprompt wartet auf {waiting} offene OpenCode-Fragen/Berechtigungen")
                } else { "Zwischenprompt wird automatisch in derselben OpenCode-Session fortgesetzt".into() };
                return Ok(progress(&command, AgentPhase::Running, summary));
            }
            Ok(false) => record.agent.as_mut().unwrap().recovery = None,
            Err(error) => {
                record_idle_observation(journal, record, false)?;
                return Ok(progress(&command, AgentPhase::Running,
                    format!("OpenCode-Zwischenprompt wird erneut zugestellt: {error:#}")));
            }
        }
    }
    if queues_followups(&command) && prompt_queued {
        if tokio::task::block_in_place(||journal.initial_prompt_cancelled(command.id))? {
            client.cancel_inbox_prompt(&session_id,&message_id).await?;
            return Ok(progress(&command,AgentPhase::Running,"Cancelled prompt removed; queued prompts retained"));
        }
        client.resume_interactive_inbox(&session_id,waiting,|id| id==message_id).await?;
        record_idle_observation(journal, record, false)?;
        return Ok(progress(&command, if waiting>0 {AgentPhase::WaitingInput} else {AgentPhase::Starting},
            factory_protocol::directs::PROMPT_QUEUED_WAIT));
    }
    // Native recovery owns already delivered turns for EVERY role. An idle
    // projection while its durable claim is retained is not a stopped command
    // and must not trigger Factory's legacy implementation-continuation path.
    // Contained/external servers do not expose this managed-host contract.
    if args.managed_opencode.is_some() && execution.runtime.is_none() && admitted
        && client.native_recovery_pending(&session_id).await?
    {
        record_idle_observation(journal, record, false)?;
        return Ok(progress(&command, if waiting > 0 { AgentPhase::WaitingInput } else { AgentPhase::Finalizing },
            if waiting > 0 { "OpenCode wartet auf offene Fragen/Berechtigungen" }
            else { "OpenCode bindet den unterbrochenen Auftrag nativ wieder an; kein erneutes Senden" }));
    }
    // A provider/configuration failure can terminate before an assistant
    // message exists. Old native forms must not keep that failed turn in
    // WaitingInput forever. Bind the terminal receipt to this delivered prompt,
    // never to an older run or a follow-up still waiting in the inbox.
    if admitted && execution.queued_prompt.is_none()
        && failed_prompt_outcome(&session, prompt_created, prompt_queued)
        && !client.active(&session_id).await?
    {
        let messages = client.session_items(&session_id, "message?type=assistant&order=desc&limit=1").await?;
        let summary = if messages.as_array().and_then(|items| items.first()).filter(|message|
            message.pointer("/time/created").and_then(serde_json::Value::as_f64).zip(prompt_created)
                .is_some_and(|(reply, prompt)| reply >= prompt)).is_some_and(transient_provider_failure) {
            PROVIDER_INTERRUPTED_SUMMARY
        } else { "OpenCode execution failed; inspect session history" };
        record_idle_observation(journal, record, false)?;
        return Ok(progress(&command, AgentPhase::Failed, summary));
    }
    if waiting > 0 {
        record_idle_observation(journal, record, false)?;
        if interactive_admission && !admitted {
            return Ok(progress(&command, AgentPhase::Starting, factory_protocol::directs::PROMPT_HISTORY_WAIT));
        }
        return Ok(progress(
            &command,
            AgentPhase::WaitingInput,
            format!("{waiting} pending OpenCode questions/permissions; session {session_id}"),
        ));
    }
    if client.active(&session_id).await? {
        record_idle_observation(journal, record, false)?;
        if interactive_admission && !admitted {
            return Ok(progress(&command, AgentPhase::Starting, factory_protocol::directs::PROMPT_HISTORY_WAIT));
        }
        return Ok(progress(
            &command,
            AgentPhase::Running,
            "OpenCode execution active",
        ));
    }
    if prompt_queued {
        record_idle_observation(journal, record, false)?;
        return Ok(progress(&command, AgentPhase::Starting, factory_protocol::directs::PROMPT_QUEUED_WAIT));
    }
    if !admitted && restartable_controller(spec) {
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::WaitForPromptReceipt);
        ensure!(session.get("permissions") == permissions.as_ref(),
            "Automatic controller recovery requires native tool-denied permissions");
        if record_idle_observation(journal, record, true)? {
            record_idle_observation(journal, record, false)?;
            // Repeat only the immutable, tool-denied review with its SAME
            // message ID. A lost reply is reconciled on the next step.
            record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
            send_current_prompt(client,journal,&command,execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                factory,admission).await?;
            record.agent.as_mut().unwrap().recovery=None;
            return Ok(progress(&command, AgentPhase::Starting, "Controller-Prompt erneut bereitgestellt"));
        }
        return Ok(progress(&command, AgentPhase::Unknown,
            "Controller-Prompt fehlt in der inaktiven Session; automatische Wiederherstellung"));
    }
    if !admitted && interactive_admission {
        // A persisted HTTP attempt is not native admission. In particular a
        // continuation has older history, so pristine-worker recovery cannot
        // recover it. Reconcile again immediately before retrying the SAME ID.
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
        let restored = if let Some(admission) = admission {
            admission.staging.store(true, std::sync::atomic::Ordering::SeqCst);
            client.reconcile_staged_prompt(&session_id, &message_id,
                execution.input_prompt.as_deref().unwrap_or(&spec.prompt), &spec.images, &spec.files, true).await
        } else {
            client.reconcile_materialized_prompt(&session_id, &message_id,
                execution.input_prompt.as_deref().unwrap_or(&spec.prompt), &spec.images, &spec.files).await
        };
        if admission.is_some() && tokio::task::block_in_place(||journal.initial_prompt_cancelled(command.id))? {
            client.cancel_inbox_prompt(&session_id,&message_id).await?;
            return Ok(progress(&command,AgentPhase::Running,"Cancelled prompt removed; queued prompts retained"));
        }
        record_idle_observation(journal, record, false)?;
        return match restored {
            Ok(delivered) => {
                record.agent.as_mut().unwrap().recovery=None;
                Ok(progress(&command, AgentPhase::Starting, if delivered {
                    factory_protocol::directs::PROMPT_DELIVERY_WAIT
                } else {
                    "OpenCode bearbeitet noch einen Turn; der gespeicherte Prompt wird danach erneut zugestellt"
                }))
            }
            Err(error) => Ok(progress(&command, AgentPhase::Starting,
                format!("Prompt-Zustellung fehlgeschlagen: {error:#}. Automatische Wiederholung mit derselben Nachrichten-ID; Text und Anhänge bleiben gespeichert."))),
        };
    }
    if !admitted {
        record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::WaitForPromptReceipt);
        if pristine_worker(spec, &execution, &session)
            && client.session_items(&session_id, "message?limit=1").await?.as_array().unwrap().is_empty()
            && client.session_items(&session_id, "inbox").await?.as_array().unwrap().is_empty()
            && client.session_log_is_empty(&session_id).await?
        {
            if record_idle_observation(journal, record, true)? {
                record_idle_observation(journal, record, false)?;
                // Creation at sequence zero is allowed; later durable events
                // exclude this initial-delivery recovery.
                // Keep both the session and immutable message ID; never reset attempt flags.
                record.agent.as_mut().unwrap().recovery=Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
                send_current_prompt(client,journal,&command,execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                    factory,admission).await?;
                record.agent.as_mut().unwrap().recovery=None;
                return Ok(progress(&command, AgentPhase::Starting, "Initialer Prompt in leerer OpenCode-Session erneut bereitgestellt"));
            }
            return Ok(progress(&command, AgentPhase::Starting, "Initialer Prompt fehlt; automatische Zustellung nach kurzer Wartefrist"));
        }
        record_idle_observation(journal, record, false)?;
    }
    ensure!(
        admitted,
        "OpenCode hat den Prompt weder als Nachricht noch in seiner Inbox gespeichert"
    );
    let prompt_created = if let Some((_, request)) = execution.queued_prompt {
        let id = queued_prompt_message_id(request);
        // Inbox first: OpenCode can deliver an item between these reads.
        let inbox = client.session_items(&session_id, "inbox").await?;
        // A steered prompt can overtake older queued prompts. Keep the command
        // alive until those prompts are also delivered, not just the last admission.
        if inbox.as_array().unwrap().iter().any(|item| item["id"].as_str()
            .is_some_and(|id| id.starts_with("msg_factory_queue_"))) {
            return Ok(progress(&command, AgentPhase::Running, "Follow-up queued in OpenCode"));
        }
        let latest = client.message(&session_id, &id).await?.context("Queued prompt no longer in OpenCode inbox or history")?;
        Some(latest.pointer("/time/created").and_then(|v| v.as_f64()).context("Queued prompt time missing")?)
    } else {
        prompt_created
    };
    let messages = client
        .session_items(&session_id, "message?type=assistant&order=desc&limit=1")
        .await?;
    let session = if execution.queued_prompt.is_some() {
        // The first session/active reads may predate delivery of the last inbox
        // item. Re-read both after observing its projected message and reply.
        if client.active(&session_id).await? {
            record_idle_observation(journal, record, false)?;
            return Ok(progress(&command, AgentPhase::Running, "OpenCode execution active"));
        }
        client.session(&session_id).await?.context("OpenCode session missing after queued prompt")?
    } else {
        session
    };
    let last = messages.as_array().unwrap().first();
    let current_reply = (spec.continuation.is_none() && execution.queued_prompt.is_none())
        || last.is_some_and(
                |m| m["id"].as_str() != execution.previous_assistant.as_deref()
                    && m.pointer("/time/created")
                        .and_then(|v| v.as_f64())
                        .zip(prompt_created)
                        .is_some_and(|(reply, prompt)| reply >= prompt)
            );
    if current_reply && session["outcome"] == "failed" {
        if client.active(&session_id).await? {
            return Ok(progress(&command, AgentPhase::Running, "OpenCode execution active"));
        }
        if last.is_some_and(transient_provider_failure) {
            return Ok(progress(&command, AgentPhase::Failed,
                PROVIDER_INTERRUPTED_SUMMARY));
        }
        return Ok(progress(
            &command,
            AgentPhase::Failed,
            "OpenCode execution failed; inspect session history",
        ));
    }
    if let Some(last) = last.filter(|_| current_reply) {
        if session["outcome"] == "succeeded"
            && last["finish"] == "stop"
            && last
                .pointer("/time/completed")
                .is_some_and(|v| v.is_number())
        {
            let summary = last["content"]
                .as_array()
                .context("Assistant content missing")?
                .iter()
                .filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if !final_response_follows_form(last, &summary, crate::questions::last_form_reply_boundary(record)) {
                return settle_inactive(journal, record, client, &command).await;
            }
            // Session and message reads are not atomic. A turn can resume
            // between the first active read and this terminal response.
            if client.active(&session_id).await? {
                return Ok(progress(&command, AgentPhase::Running, "OpenCode execution active"));
            }
            if !factory_protocol::directs::is_chat(&command)
                && (manual_session || spec.manual_turn || spec.discussion) {
                let session = client.session(&session_id).await?.context("OpenCode session missing")?;
                let signal = factory_opencode::turn_signal::TurnSignal::parse(&session["metadata"]["factory_turn_signal"]);
                let mut valid = None;
                if let Some(signal) = signal {
                    if let Some(source) = client.message(&session_id, &signal.message_id).await? {
                        if prompt_created.is_some_and(|prompt| signal.belongs_to_turn(&source, prompt, last)) {
                            valid = Some(signal);
                        }
                    }
                }
                match valid {
                    // Attention metadata describes what the user should do
                    // next, not whether OpenCode is still executing this
                    // turn. Both valid signals end an inactive, completed
                    // response. Native forms/permissions are handled above
                    // and continue to keep their actual waiter alive.
                    Some(_) => {}
                    None => {
                        let reply_id = last["id"].as_str().context("Assistant message ID missing")?;
                        let repair_id = format!("msg_factory_signal_{}", reply_id.trim_start_matches("msg_"));
                        client.prompt(&session_id, &repair_id,
                            "Factory turn metadata is missing or invalid. Correct it now using factory_turn_signal (idle or needs_input with a short reason). needs_input includes necessary answers, decisions, approvals and offered actions such as Intent/Release creation. Do not execute offered actions, repeat, shorten or replace your previous answer; it remains visible. This is a protocol repair in the same conversation, not a new user task.").await?;
                        return Ok(progress(&command, AgentPhase::Running, "Turn-Metadaten werden automatisch nachgeliefert"));
                    }
                }
            }
            // Byte-bound the wire result without splitting UTF-8 characters.
            let mut end = summary.len().min(24000);
            while !summary.is_char_boundary(end) {
                end -= 1;
            }
            return Ok(progress(
                &command,
                AgentPhase::Succeeded,
                summary[..end].to_string(),
            ));
        }
    }
    settle_inactive(journal, record, client, &command).await
}
