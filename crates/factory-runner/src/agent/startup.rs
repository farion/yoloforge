use super::*;

pub async fn step_with_startup(
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    factory: Option<(&FactoryClient, RegistrationId)>,
    startup: &crate::startup::Updates,
    checked: &mut Option<OpenCodeClient>,
) -> Result<AgentProgress> {
    let command = record.command.clone();
    if let Some((factory, registration)) = factory.filter(|_| {
        command
            .agent_spec
            .as_ref()
            .is_some_and(|s| factory_core::factory_agent_name(&s.role).is_none())
    }) {
        let poll = factory_protocol::SessionInterruptPoll {
            ownership_epoch: command.ownership_epoch,
            settled: None,
            native_session_present: None,
        };
        let cancelled_before =
            tokio::task::block_in_place(|| journal.initial_prompt_cancelled(command.id))?;
        let generation =
            tokio::task::block_in_place(|| journal.session_interrupt_generation(command.id))?;
        // Check before doing *any* preparation, including OpenCode discovery.
        let request = factory
            .poll_session_interrupt(command.runner_id, registration, command.id, &poll)
            .await?;
        let request = if let Some(request) = request {
            Some(request)
        } else {
            // A slow readiness/model/MCP/session request must not hold up ESC.
            // Dropping the preparation future also prevents its later prompt write.
            let stop = async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    if tokio::task::block_in_place(|| {
                        journal.session_interrupt_generation(command.id)
                    })? != generation
                        || !cancelled_before
                            && tokio::task::block_in_place(|| {
                                journal.initial_prompt_cancelled(command.id)
                            })?
                    {
                        return Ok::<_, anyhow::Error>(None);
                    }
                    if let Some(request) = factory
                        .poll_session_interrupt(command.runner_id, registration, command.id, &poll)
                        .await?
                    {
                        return Ok(Some(request));
                    }
                }
            };
            let admission = PromptAdmission::default();
            let running = advance_with_startup(
                journal,
                record,
                args,
                Some((factory, registration)),
                startup,
                checked,
                Some(&admission),
            );
            tokio::pin!(running);
            tokio::select! {
                biased;
                request = stop => {
                    let request = request?;
                    admission.cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
                    // A POST already on the wire cannot be undone by dropping
                    // reqwest. It is staged with resume=false: drain its receipt
                    // before deleting that exact item, never wake it afterwards.
                    if admission.staging.load(std::sync::atomic::Ordering::SeqCst) {
                        tokio::task::block_in_place(|| journal.cancel_initial_prompt(command.id))?;
                        let _ = running.await;
                    }
                    request
                },
                progress = &mut running => return progress,
            }
        };
        if let Some(request) = request {
            return apply_session_interrupt(
                journal,
                record,
                args,
                factory,
                registration,
                request,
                checked,
            )
            .await;
        }
        let initial = tokio::task::block_in_place(|| journal.initial_prompt_cancelled(command.id))?
            && record
                .agent
                .as_ref()
                .is_none_or(|a| a.queued_prompt.is_none());
        let done = initial
            && poll_followup(factory, registration, record, false)
                .await?
                .is_none();
        return Ok(progress(
            &command,
            if done {
                AgentPhase::Failed
            } else {
                AgentPhase::Running
            },
            "Current prompt cancelled; queued prompts retained",
        ));
    }
    advance_with_startup(journal, record, args, factory, startup, checked, None).await
}

pub(super) async fn apply_session_interrupt(
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    factory: &FactoryClient,
    registration: RegistrationId,
    request: RequestId,
    checked: &Option<OpenCodeClient>,
) -> Result<AgentProgress> {
    let command = record.command.clone();
    let Some(_claim) = journal.claim_interrupt(command.id) else {
        return Ok(progress(
            &command,
            AgentPhase::Running,
            "Cancelling current prompt",
        ));
    };
    if factory
        .poll_session_interrupt(
            command.runner_id,
            registration,
            command.id,
            &factory_protocol::SessionInterruptPoll {
                ownership_epoch: command.ownership_epoch,
                settled: None,
                native_session_present: None,
            },
        )
        .await?
        != Some(request)
    {
        return Ok(progress(
            &command,
            AgentPhase::Running,
            "Prompt cancellation already processed",
        ));
    }
    let initial = record
        .agent
        .as_ref()
        .is_none_or(|a| a.queued_prompt.is_none());
    if initial {
        // Independent of the execution record: it also fences a stop before a
        // workspace/session exists, and survives Runner and Factory restarts.
        tokio::task::block_in_place(|| journal.cancel_initial_prompt(command.id))?;
    }
    let mut native_session_present = (!record.recovery_required).then_some(false);
    let execution = record.agent.as_ref();
    if execution.is_some_and(|a| a.session_attempted || a.prompt_attempted)
        || record.recovery_required
    {
        let client = match checked {
            Some(client) => client.clone(),
            None => OpenCodeClient::from_registration(
                args.opencode_registration
                    .as_ref()
                    .context("OpenCode registration missing while cancelling the prompt")?,
            )?,
        };
        ensure!(
            execution.is_none_or(|a| a.endpoint == client.endpoint()),
            "OpenCode interrupt endpoint changed"
        );
        let session_id = command.session_id();
        native_session_present = Some(false);
        if let Some(session) = client.session(&session_id).await? {
            native_session_present = Some(true);
            ensure!(
                session["id"] == session_id
                    && session["metadata"]["factory_command"] == command.session_root().to_string()
                    && execution.is_none_or(|a| a.matches_session_directory(&command, &session)),
                "OpenCode interrupt identity changed"
            );
            // Withdraw current steering input as well as an initial request.
            // The follow-up cursor can also point at a future queued request:
            // never delete that merely because the current turn was stopped.
            let message = execution.and_then(|a| a.queued_prompt).map_or_else(
                || agent_message_id(command.id),
                |(_, request)| queued_prompt_message_id(request),
            );
            if initial
                || client
                    .session_items(&session_id, "inbox")
                    .await?
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"] == message && item["delivery"] == "steer")
            {
                client.cancel_inbox_prompt(&session_id, &message).await?;
            }
            let busy = session
                .pointer("/time/busy")
                .and_then(serde_json::Value::as_f64);
            let pinned = tokio::task::block_in_place(|| {
                journal.pin_session_interrupt(command.id, request, busy)
            })?;
            if let Some(pinned) = pinned {
                client
                    .interrupt_turn_if_current(&session_id, pinned)
                    .await?;
            } else {
                // Idle/pre-delivery must not turn a requested stop into a
                // successful no-op; time.busy is absent before the first turn.
                client.interrupt_turn(&session_id).await?;
            }
        }
    }
    factory
        .poll_session_interrupt(
            command.runner_id,
            registration,
            command.id,
            &factory_protocol::SessionInterruptPoll {
                ownership_epoch: command.ownership_epoch,
                settled: Some(request),
                native_session_present,
            },
        )
        .await?;
    if initial
        && poll_followup(factory, registration, record, false)
            .await?
            .is_none()
    {
        return Ok(progress(
            &command,
            AgentPhase::Failed,
            "Prompt cancelled by user",
        ));
    }
    Ok(progress(
        &command,
        AgentPhase::Running,
        "Current turn cancelled; queued prompts retained",
    ))
}

/// Independent of command/workspace claims and the maintenance queue. A form
/// reply, archive transfer, pause or readiness request cannot starve this lane.
pub(crate) async fn interrupts(
    factory: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
) -> Result<()> {
    loop {
        if let Err(error) = interrupt_pass(factory, journal, args, registration).await {
            if !error
                .downcast_ref::<factory_protocol::client::ClientError>()
                .is_some_and(crate::heartbeat::retryable)
            {
                return Err(error);
            }
            eprintln!("Session interrupt connection interrupted; reconnecting with the current registration: {error:#}");
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            continue;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

async fn interrupt_pass(
    factory: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
) -> Result<()> {
    for id in factory
        .pending_session_interrupts(args.id, registration)
        .await?
    {
        let Some(mut record) = tokio::task::block_in_place(|| journal.record(id))? else {
            continue;
        };
        if !factory_protocol::session_interruptible(&record.command) {
            continue;
        }
        let args = crate::setup::effective(args, &record.command)?;
        let poll = factory_protocol::SessionInterruptPoll {
            ownership_epoch: record.command.ownership_epoch,
            settled: None,
            native_session_present: None,
        };
        if let Some(request) = factory
            .poll_session_interrupt(args.id, registration, id, &poll)
            .await?
        {
            if let Err(error) = apply_session_interrupt(
                journal,
                &mut record,
                &args,
                factory,
                registration,
                request,
                &None,
            )
            .await
            {
                eprintln!("Prompt cancellation {id} will be retried: {error:#}");
            }
        }
    }
    Ok(())
}

pub(super) async fn advance_with_startup(
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    factory: Option<(&FactoryClient, RegistrationId)>,
    startup: &crate::startup::Updates,
    checked: &mut Option<OpenCodeClient>,
    admission: Option<&PromptAdmission>,
) -> Result<AgentProgress> {
    ensure!(
        !record.inputs_purged,
        "Ein gelöschter Auftrag darf nicht erneut ausgeführt werden"
    );
    // Keep the last confirmed question snapshot across polls and restarts.
    // An empty native projection is not evidence that the user answered.
    let command = record.command.clone();
    let initial_cancelled =
        tokio::task::block_in_place(|| journal.initial_prompt_cancelled(command.id))?;
    if initial_cancelled
        && record
            .agent
            .as_ref()
            .is_none_or(|a| a.queued_prompt.is_none())
    {
        let next = if let Some((factory, registration)) = factory {
            poll_followup(factory, registration, record, false).await?
        } else {
            None
        };
        if next.is_none() {
            return Ok(progress(
                &command,
                AgentPhase::Failed,
                "Prompt cancelled by user",
            ));
        }
    }
    // Historical MCP retry deadlines never hold a saved user message.
    if let Some(execution) = record.agent.as_mut() {
        execution.mcp_retry_after_ms = 0;
    }
    // Provision Runner main before OpenCode startup. A concrete repository
    // failure is reported once, never a request for a personal checkout path.
    if record.agent.is_none() && factory_protocol::directs::is_chat(&command) {
        let prepared = async {
            let root = args
                .workspace_root
                .as_deref()
                .context("Workspace root missing")?;
            if let Some((client, registration)) = factory {
                crate::project_sync::ensure_chat_repository(
                    client,
                    registration,
                    journal,
                    &command,
                    root,
                )
                .await?;
            }
            tokio::task::block_in_place(|| {
                crate::workspace::chat_workspace(journal, &command, root)
            })
        }
        .await;
        if let Err(error) = prepared {
            return Ok(progress(
                &command,
                AgentPhase::Failed,
                format!(
                    "{}{error:#}",
                    factory_protocol::directs::DIRECTORY_START_FAILED
                ),
            ));
        }
    }
    if !args.allows_local_models()
        && command.agent_spec.as_ref().is_some_and(|spec| {
            spec.profile.provider_id == factory_protocol::models::CLAUDE_AGENT_ACCESS
        })
    {
        return Ok(progress(
            &command,
            AgentPhase::Failed,
            "Claude Agent requires a local Runner without container containment",
        ));
    }
    let Some(path) = args.opencode_registration.as_ref() else {
        if record.agent.is_some() {
            return Err(factory_opencode::ObservationReadFailed("OpenCode-Registrierung fehlt; Beobachtung wird erneut versucht, der letzte bestätigte Ausführungszustand bleibt erhalten".into()).into());
        }
        return Ok(progress(
            &command,
            AgentPhase::Failed,
            "OpenCode registration not configured",
        ));
    };
    if checked
        .as_ref()
        .is_some_and(|client| !client.matches_registration(path))
    {
        *checked = None;
    }
    if checked.is_none() {
        let client = OpenCodeClient::from_registration(path)
            .map_err(|error| factory_opencode::ObservationReadFailed(format!("OpenCode-Registrierung nicht lesbar ({error}); letzter bestätigter Ausführungszustand bleibt erhalten")))?;
        // A failed observation is not a native execution outcome and does not
        // authorize replaying a prompt.
        if record.agent.as_ref().is_none_or(|a| !a.prompt_attempted) {
            startup.show("opencode", "");
        }
        match client.status().await {
            OpenCodeStatus::Ready { .. } => *checked = Some(client),
            OpenCodeStatus::Unavailable => return Err(factory_opencode::ObservationReadFailed(
                "OpenCode-Erreichbarkeitstest fehlgeschlagen; Beobachtung wird erneut versucht, letzter bestätigter Ausführungszustand bleibt erhalten".into()).into()),
            OpenCodeStatus::Unsupported { version } =>
                return Ok(progress(&command, AgentPhase::Failed, factory_opencode::upgrade_required(&version))),
            status => return Err(factory_opencode::ObservationReadFailed(format!("OpenCode-Service derzeit nicht nutzbar ({status:?}); letzter bestätigter Ausführungszustand bleibt erhalten")).into()),
        }
    }
    let client = checked
        .as_ref()
        .expect("OpenCode checked for this start pass");
    if record.agent.is_none() {
        // The Factory's preparation receipt can outlive this runner's local
        // workspace journal. Restore only fresh, tool-denied controller turns;
        // never recreate a worker's checkout or a continuation session.
        if command
            .agent_spec
            .as_ref()
            .is_some_and(restartable_controller)
            && restore_controller_workspace(
                &command,
                false,
                crate::workspace::has_plan(journal, &command)?,
            )
        {
            let failure = match crate::setup::prepare(journal, record, args, startup, factory).await
            {
                Ok(CommandOutput::Workspace { .. }) => None,
                Ok(CommandOutput::WorkspaceError { workspace_error }) => Some(workspace_error),
                Err(error) => Some(format!("{error:#}")),
                Ok(_) => anyhow::bail!("Unexpected controller workspace preparation result"),
            };
            if let Some(reason) = failure {
                return Ok(progress(&command, AgentPhase::Failed,
                    crate::health::bounded(format!("Controller-Arbeitsbereich konnte nicht wiederhergestellt werden: {reason}"), 32768)));
            }
        }
        if let Some(base) = reviewed_integration_base(&command) {
            let (client, registration) =
                factory.context("Factory connection required for integration")?;
            let repo = tokio::task::block_in_place(|| {
                crate::publication::reviewed_repository(journal, record)
            })?;
            crate::project_sync::fetch_integration_commit(
                client,
                command.runner_id,
                registration,
                &command,
                &repo,
                base,
                None,
            )
            .await?;
        }
        let existing = tokio::task::block_in_place(|| {
            crate::publication::execution_workspace(journal, record, args, true)
        });
        let workspace = match existing {
            Ok(workspace) => workspace,
            Err(error) => {
                eprintln!(
                    "Workspace verification for {} failed: {error:#}",
                    command.id
                );
                if factory_protocol::directs::is_chat(&command) {
                    return Ok(progress(
                        &command,
                        AgentPhase::Failed,
                        format!(
                            "{}{error:#}",
                            factory_protocol::directs::DIRECTORY_START_FAILED
                        ),
                    ));
                }
                if command
                    .agent_spec
                    .as_ref()
                    .is_some_and(|spec| spec.role == MERGER_ROLE)
                {
                    return Ok(progress(
                        &command,
                        AgentPhase::Failed,
                        &format!("Merger konnte nicht starten: {error}"),
                    ));
                }
                if command
                    .agent_spec
                    .as_ref()
                    .is_some_and(|spec| spec.role == factory_protocol::releases::AGENT_ROLE)
                {
                    return Ok(progress(
                        &command,
                        AgentPhase::Failed,
                        factory_protocol::releases::AGENT_CHECKOUT_UNAVAILABLE,
                    ));
                }
                return Err(error)
                    .context("Der verwaltete Arbeitsbereich konnte nicht geöffnet werden");
            }
        };
        if personal_merger(&command).is_some() {
            let (client, registration) =
                factory.context("Factory connection required for integration")?;
            crate::project_sync::fetch_personal_candidate(
                client,
                command.runner_id,
                registration,
                &command,
                std::path::Path::new(&workspace.path),
            )
            .await?;
        }
        if command
            .agent_spec
            .as_ref()
            .is_some_and(|spec| spec.role == factory_protocol::releases::AGENT_ROLE)
        {
            if let Some((factory, registration)) = factory {
                if let Some(run) = factory
                    .runner_project_check_runs(command.runner_id, registration, command.id)
                    .await?
                    .into_iter()
                    .find(|run| matches!(run.state.as_str(), "failed" | "script_error"))
                {
                    // Import only Git objects. The user's live checkout and
                    // index stay untouched; the Engineer can inspect git show.
                    crate::project_sync::fetch_integration_commit(
                        factory,
                        command.runner_id,
                        registration,
                        &command,
                        std::path::Path::new(&workspace.path),
                        &run.commit,
                        None,
                    )
                    .await?;
                }
            }
        }
        if let Some(base) = project_merger_base(&command) {
            let (client, registration) =
                factory.context("Factory connection required for project Merger")?;
            let repo = tokio::task::block_in_place(|| {
                crate::workspace::common_dir(std::path::Path::new(&workspace.path))
            })?;
            crate::project_sync::fetch_integration_commit(
                client,
                command.runner_id,
                registration,
                &command,
                &repo,
                base,
                None,
            )
            .await?;
        }
        if let Some(spec) = command.workspace_spec.as_ref().filter(|spec| {
            spec.branch != factory_protocol::releases::AGENT_WORKSPACE
                && !factory_protocol::directs::is_chat(&command)
                && !factory_protocol::project_sync::is_checkout_repair(&command)
        }) {
            tokio::task::block_in_place(|| {
                crate::managed_opencode::register_build_cache(
                    args,
                    spec.project_id,
                    std::path::Path::new(&workspace.path),
                )
            })?;
        }
        let runtime = match crate::containment::bind(
            args,
            &command,
            client.endpoint(),
            &workspace.path,
        )
        .await
        {
            Ok(runtime) => runtime,
            Err(_) => {
                return Ok(progress(
                    &command,
                    AgentPhase::Unknown,
                    "Dedicated runtime not verified; no session or prompt created",
                ))
            }
        };
        record.agent = Some(Execution {
            recovery: None,
            model: None,
            runtime,
            workspace,
            endpoint: client.endpoint().into(),
            session_attempted: false,
            prompt_attempted: false,
            interrupt_attempted: false,
            previous_assistant: None,
            mcp_retry_after_ms: 0,
            remote_mcp_registration: None,
            idle_without_result_since_ms: None,
            legacy_idle_result_fingerprint: LegacyIdleResultFingerprint::Absent,
            queued_prompt: None,
            queued_input_prompt: None,
            input_prompt: None,
            input_batches: Default::default(),
            inputs_cleaned: false,
            input_cleanup_after_ms: 0,
        });
        tokio::task::block_in_place(|| journal.save(record))?;
    }
    // Network/protocol uncertainty never releases this stream for another writer.
    if record.agent.as_ref().is_some_and(|a| a.runtime.is_some()) && !record.runtime_published {
        return Ok(progress(
            &command,
            AgentPhase::Starting,
            "Awaiting durable Factory runtime binding before agent writes",
        ));
    }
    if args.managed_opencode.is_some() {
        let execution = record.agent.as_ref().expect("execution initialized");
        if !execution.prompt_attempted {
            if let Err(e) = tokio::task::block_in_place(|| {
                crate::managed_opencode::validate_workspace_with_profile(
                    std::path::Path::new(&execution.workspace.path),
                    command.agent_spec.as_ref().is_some_and(|spec| {
                        spec.repo_skills.is_some()
                            || !spec.factory_skills.is_empty()
                            || !spec.local_mcps.is_empty()
                            || !spec.remote_mcps.is_empty()
                    }),
                )
            }) {
                return Ok(progress(
                    &command,
                    AgentPhase::Failed,
                    e.to_string().chars().take(240).collect::<String>(),
                ));
            }
        }
    }
    if let Some(ids) = command
        .agent_spec
        .as_ref()
        .and_then(|spec| spec.repo_skills.as_deref())
    {
        let execution = record.agent.as_ref().expect("execution initialized");
        if !execution.prompt_attempted {
            if args.managed_opencode.is_none() || execution.runtime.is_some() {
                return Ok(progress(
                    &command,
                    AgentPhase::Failed,
                    "Repo-Skills benötigen den nativen verwalteten Runner",
                ));
            }
            if let Err(error) = tokio::task::block_in_place(|| {
                crate::repo_skills::verify(&execution.workspace, ids)
            }) {
                return Ok(progress(
                    &command,
                    AgentPhase::Failed,
                    error.to_string().chars().take(240).collect::<String>(),
                ));
            }
        }
    }
    // The Factory can reassign an accepted but not yet launched automatic run.
    // Serialize this start decision with the ownership check before any
    // OpenCode session creation or prompt submission.
    if let Some((factory, registration)) = factory {
        if record
            .agent
            .as_ref()
            .is_some_and(|execution| !execution.session_attempted && !execution.prompt_attempted)
        {
            factory
                .observe_agent(
                    args.id,
                    registration,
                    command.id,
                    &ObserveAgent {
                        ownership_epoch: command.ownership_epoch,
                        progress: progress(&command, AgentPhase::Starting, AGENT_START_GRANT),
                    },
                )
                .await?;
        }
    }
    let result = advance(client, journal, record, args, factory, startup, admission).await;
    if result.is_err() {
        *checked = None;
    }
    match result {
        Ok(value) => Ok(value),
        Err(error) if error.downcast_ref::<factory_opencode::ObservationReadFailed>().is_some() =>
            Err(error.context("OpenCode-Beobachtung wird erneut versucht; letzter bestätigter Ausführungszustand bleibt erhalten")),
        Err(error) if command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_some())
            && record.agent.as_ref().is_some_and(|execution| !execution.prompt_attempted) =>
        {
            eprintln!("OpenCode continuation {} stopped before prompt submission: {error:#}", command.id);
            Ok(progress(&command, AgentPhase::Failed,
                format!("{}\nUrsache: {error:#}", factory_protocol::releases::CONTINUATION_NOT_SENT)))
        }
        Err(error) => {
            eprintln!("OpenCode reconciliation for {}: {error:#}", command.id);
            Ok(progress(
            &command,
            AgentPhase::Unknown,
            format!("OpenCode: {error:#}"),
            ))
        }
    }
}
