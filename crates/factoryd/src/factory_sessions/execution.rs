//! Native command execution and interruption.
use super::*;

#[derive(Default)]
struct PromptAdmission {
    staging: std::sync::atomic::AtomicBool,
    cancelled: std::sync::atomic::AtomicBool,
}

pub(super) async fn run_command(
    store: &Store,
    client: &OpenCodeClient,
    execution: &Execution,
    api: &str,
    claude: Option<&Path>,
    gateway: &factoryd::model_gateway::Gateway,
    mcp_gateway: &factoryd::remote_mcp::Gateway,
    config_directory: &Path,
) -> Result<()> {
    let command = &execution.command;
    if factoryd::store::factory_orchestrator::is_command(command) {
        return run_orchestrator(
            store,
            client,
            execution,
            api,
            claude,
            gateway,
            config_directory,
        )
        .await;
    }
    if command.state == CommandState::Accepted && factory_protocol::session_interruptible(command) {
        let poll = factory_protocol::SessionInterruptPoll {
            ownership_epoch: command.ownership_epoch,
            settled: None,
            native_session_present: None,
        };
        let pending = tokio::task::block_in_place(|| {
            store.poll_session_interrupt(command.runner_id, command.id, poll.clone())
        })
        .map_err(store_error)?;
        if pending.is_none() {
            let cancelled_before = store
                .factory_initial_prompt_cancelled(command.id)
                .map_err(store_error)?;
            let generation = store
                .factory_session_interrupt_generation(command.id)
                .map_err(store_error)?;
            let stop = async {
                loop {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    if !cancelled_before
                        && store
                            .factory_initial_prompt_cancelled(command.id)
                            .map_err(store_error)?
                        || generation
                            != store
                                .factory_session_interrupt_generation(command.id)
                                .map_err(store_error)?
                    {
                        return Ok(());
                    }
                    if tokio::task::block_in_place(|| {
                        store.poll_session_interrupt(command.runner_id, command.id, poll.clone())
                    })
                    .map_err(store_error)?
                    .is_some()
                    {
                        return Ok::<_, anyhow::Error>(());
                    }
                }
            };
            let admission = PromptAdmission::default();
            let running = run_command_inner(
                store,
                client,
                execution,
                api,
                claude,
                gateway,
                mcp_gateway,
                Some(&admission),
                config_directory,
            );
            tokio::pin!(running);
            tokio::select! {
                biased;
                result = stop => {
                    result?;
                    admission.cancelled.store(true,Ordering::SeqCst);
                    if admission.staging.load(Ordering::SeqCst) {
                        store.cancel_factory_initial_prompt(command.id).map_err(store_error)?;
                        let _ = running.await;
                    }
                },
                result = &mut running => return result,
            }
        }
        // The independent priority lane owns delivery, including while another
        // execution or archival request is blocked.
        return Ok(());
    }
    run_command_inner(
        store,
        client,
        execution,
        api,
        claude,
        gateway,
        mcp_gateway,
        None,
        config_directory,
    )
    .await
}

pub(super) async fn interrupt_factory_session(
    store: &Store,
    client: &OpenCodeClient,
    command: &RunnerCommand,
) -> Result<()> {
    let followup = store
        .factory_merger_latest_prompt(command.id)
        .map_err(store_error)?;
    if followup.is_none() {
        store
            .cancel_factory_initial_prompt(command.id)
            .map_err(store_error)?;
    }
    let session = command.session_id();
    let native = client.session(&session).await?;
    if let Some(native) = &native {
        ensure!(
            native["id"] == session
                && native["metadata"]["factory_command"] == command.session_root().to_string(),
            "Session interrupt identity differs"
        );
        let message =
            followup.map_or_else(|| agent_message_id(command.id), queued_prompt_message_id);
        if followup.is_none()
            || client
                .session_items(&session, "inbox")
                .await?
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["id"] == message && item["delivery"] == "steer")
        {
            client.cancel_inbox_prompt(&session, &message).await?;
        }
    }
    let busy = native
        .as_ref()
        .and_then(|n| n.pointer("/time/busy"))
        .and_then(serde_json::Value::as_f64);
    if let Some((request, pinned)) = store
        .pin_factory_session_interrupt(command, busy)
        .map_err(store_error)?
    {
        if native.is_some() {
            if let Some(pinned) = pinned {
                client.interrupt_turn_if_current(&session, pinned).await?;
            } else {
                client.interrupt_turn(&session).await?;
            }
        }
        store
            .poll_session_interrupt(
                command.runner_id,
                command.id,
                factory_protocol::SessionInterruptPoll {
                    ownership_epoch: command.ownership_epoch,
                    settled: Some(request),
                    native_session_present: Some(native.is_some()),
                },
            )
            .map_err(store_error)?;
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum InitialAction {
    Archive,
    Stop(String),
    Cancelled,
    Resume { initial_cancelled: bool },
}

fn initial_action(
    state: CommandState,
    stop: impl FnOnce() -> Result<Option<String>>,
    cancelled: impl FnOnce() -> Result<bool>,
    has_followup: impl FnOnce() -> Result<bool>,
) -> Result<InitialAction> {
    if matches!(state, CommandState::Succeeded | CommandState::Failed) {
        return Ok(InitialAction::Archive);
    }
    if let Some(reason) = stop()? {
        return Ok(InitialAction::Stop(reason));
    }
    let initial_cancelled = cancelled()?;
    if initial_cancelled && !has_followup()? {
        return Ok(InitialAction::Cancelled);
    }
    Ok(InitialAction::Resume { initial_cancelled })
}

async fn run_command_inner(
    store: &Store,
    client: &OpenCodeClient,
    execution: &Execution,
    api: &str,
    claude: Option<&Path>,
    gateway: &factoryd::model_gateway::Gateway,
    _mcp_gateway: &factoryd::remote_mcp::Gateway,
    admission: Option<&PromptAdmission>,
    config_directory: &Path,
) -> Result<()> {
    let command = &execution.command;
    // Historical pages are recovered after publication too. Backfill never
    // delivers a prompt or changes a terminal native result.
    let initial_cancelled = match initial_action(
        command.state,
        || {
            store
                .factory_agent_policy_stop(command.id)
                .map_err(store_error)
        },
        || {
            store
                .factory_initial_prompt_cancelled(command.id)
                .map_err(store_error)
        },
        || {
            store
                .factory_merger_latest_prompt(command.id)
                .map(|p| p.is_some())
                .map_err(store_error)
        },
    )? {
        InitialAction::Archive => {
            return archive_execution(store, client, execution, true, None).await
        }
        InitialAction::Stop(reason) => {
            if command.state == CommandState::Accepted {
                let session = command.session_id();
                if let Some(native) = client.session(&session).await? {
                    ensure!(
                        native["metadata"]["factory_command"] == command.session_root().to_string(),
                        "Policy stop native session identity differs"
                    );
                    client.interrupt(&session).await?;
                    if client.active(&session).await? {
                        return Ok(());
                    }
                }
                let output = if command.kind == CommandKind::PrepareWorkspace {
                    CommandOutput::WorkspaceError {
                        workspace_error: reason,
                    }
                } else {
                    CommandOutput::Agent {
                        agent: AgentProgress {
                            session_id: session,
                            message_id: agent_message_id(command.id),
                            phase: AgentPhase::Interrupted,
                            summary: reason,
                        },
                    }
                };
                store
                    .factory_merger_finished(command.id, output, None)
                    .map_err(store_error)?;
            }
            return Ok(());
        }
        InitialAction::Cancelled => {
            return store
                .factory_merger_finished(
                    command.id,
                    CommandOutput::Agent {
                        agent: AgentProgress {
                            session_id: command.session_id(),
                            message_id: agent_message_id(command.id),
                            phase: AgentPhase::Failed,
                            summary: "Prompt cancelled by user".into(),
                        },
                    },
                    None,
                )
                .map_err(store_error);
        }
        InitialAction::Resume { initial_cancelled } => initial_cancelled,
    };
    let spec = command
        .workspace_spec
        .as_ref()
        .context("Merger workspace missing")?;
    let project = spec.project_id;
    let path = execution
        .directory
        .to_str()
        .context("Workspace path encoding")?;
    if command.kind == CommandKind::RunAgent
        && !store
            .factory_agent_start_permitted(command.id)
            .map_err(store_error)?
    {
        return Ok(());
    }
    if command.state == CommandState::Pending {
        store
            .factory_merger_started(command.id, path)
            .map_err(store_error)?;
    }
    if command.kind == CommandKind::PrepareWorkspace {
        let workspace = tokio::task::block_in_place(|| prepare(store, execution))?;
        store
            .factory_merger_finished(command.id, CommandOutput::Workspace { workspace }, None)
            .map_err(store_error)?;
        return Ok(());
    }
    configure(store, execution, api, claude, config_directory)?;
    let agent = command
        .agent_spec
        .as_ref()
        .context("Merger agent missing")?;
    if factory_opencode::native_access::integration(&agent.profile.provider_id).is_some() {
        gateway
            .prepare_native_merger(store.clone(), &agent.profile.provider_id, path)
            .await?;
    }
    if agent.profile.provider_id == factory_protocol::models::CLAUDE_AGENT_ACCESS {
        connect_claude_agent(
            client,
            &execution.directory.to_string_lossy(),
            &agent.profile.model_id,
            command.id,
        )
        .await?;
    }
    let session = command.session_id();
    let message = agent_message_id(command.id);
    let observed = client.session(&session).await?;
    if observed.is_some() && execution.prompt_admitted {
        let mut poll = factory_protocol::directs::SessionSelectionPoll {
            ownership_epoch: command.ownership_epoch,
            settled: None,
        };
        if let Some(update) = store
            .poll_session_selection(command.runner_id, command.id, poll.clone())
            .map_err(store_error)?
        {
            client
                .set_session_model_variant(
                    &session,
                    &update.model.access_id,
                    &update.model.model_id,
                    update.reasoning_variant.as_deref(),
                )
                .await?;
            poll.settled = Some(update.request_id);
            store
                .poll_session_selection(command.runner_id, command.id, poll)
                .map_err(store_error)?;
        }
    }
    let mut commits = Vec::new();
    let repairs;
    if let Some((sequence, base, source)) = personal_merger(command) {
        commits.extend([base, source]);
        // A live turn with exactly its two pinned inputs needs no repair lookup.
        // Reconcile the complete policy, not just its default effect.
        if !execution.prompt_admitted
            || observed.as_ref().map(|s| &s["permissions"]) != Some(&merger_permissions(&commits)?)
        {
            repairs =
                tokio::task::block_in_place(|| store.engineer_repair_commits(project, sequence))
                    .map_err(store_error)?;
            commits.extend(repairs.iter().map(String::as_str));
            commits[2..].sort_unstable();
        }
    } else if let Some(base) = project_merger_base(command) {
        commits.push(base);
    }
    let permissions = merger_permissions(&commits)?;
    if let Some(native) = observed.as_ref() {
        ensure!(
            native["metadata"]["factory_command"] == command.session_root().to_string(),
            "Merger session identity differs"
        );
        if native["permissions"] != permissions {
            client
                .set_session_permissions(&session, &permissions)
                .await?;
        }
    } else {
        ensure!(!execution.prompt_admitted && !execution.prompt_attempted && agent.continuation.is_none(),
            "Bestehende OpenCode-Session ist nicht erreichbar; automatische Wiederholung ohne neue Session oder Prompt-Ausführung");
        client
            .create_session(
                &session,
                path,
                &command.session_root().to_string(),
                &agent.profile.provider_id,
                &agent.profile.model_id,
                Some(permissions),
                false,
            )
            .await?;
        if agent.profile.reasoning_variant.is_some() {
            client
                .set_session_model_variant(
                    &session,
                    &agent.profile.provider_id,
                    &agent.profile.model_id,
                    agent.profile.reasoning_variant.as_deref(),
                )
                .await?;
        }
    }
    let projected = client.message(&session, &message).await?;
    let inbox = client.session_items(&session, "inbox").await?;
    let queued = inbox
        .as_array()
        .context("Invalid Merger inbox")?
        .iter()
        .find(|m| m["id"] == message);
    if let Some(value) = projected.as_ref().or_else(|| queued.map(|m| &m["payload"])) {
        validate_input(value, &agent.prompt, &agent.images, &agent.files)?;
        if !execution.prompt_admitted {
            store
                .factory_merger_receipt(command.id, true, execution.archive_cursor.as_deref(), None)
                .map_err(store_error)?;
        }
    } else if !initial_cancelled {
        // A lost receipt is reconciled against history, inbox AND active state.
        // Never replay an admitted message or interrupt an active turn.
        let active = client.active(&session).await?;
        if execution.prompt_admitted && !active {
            // A confirmed admission cannot be replayed just because a native
            // projection is missing. Keep reconciling this same command.
            store.factory_merger_progress(command.id,AgentPhase::Unknown,
                "Die angenommene OpenCode-Nachricht fehlt in Verlauf und Inbox. Der Zugriff auf dieselbe Nachrichten-ID wird automatisch erneut versucht; keine erneute Ausführung.").map_err(store_error)?;
            return Ok(());
        }
        if !may_send_initial(execution.prompt_admitted, active) {
            store
                .factory_merger_receipt(
                    command.id,
                    execution.prompt_admitted,
                    execution.archive_cursor.as_deref(),
                    Some("prompt_unconfirmed"),
                )
                .map_err(store_error)?;
            store
                .factory_merger_progress(
                    command.id,
                    if execution.prompt_admitted {
                        AgentPhase::Running
                    } else {
                        AgentPhase::Starting
                    },
                    if execution.prompt_admitted {
                        "Arbeitet"
                    } else {
                        factory_protocol::directs::PROMPT_DELIVERY_WAIT
                    },
                )
                .map_err(store_error)?;
            return Ok(());
        }
        if let Some(observed) = observed.as_ref() {
            if observed["model"]["providerID"] != agent.profile.provider_id
                || observed["model"]["id"] != agent.profile.model_id
                || !OpenCodeClient::session_reasoning_matches(
                    observed,
                    agent.profile.reasoning_variant.as_deref(),
                )
            {
                ensure!(
                    agent.continuation.is_some() || !execution.prompt_attempted,
                    "Merger model differs from its pinned profile"
                );
                client
                    .set_session_model_variant(
                        &session,
                        &agent.profile.provider_id,
                        &agent.profile.model_id,
                        agent.profile.reasoning_variant.as_deref(),
                    )
                    .await?;
            }
        }
        tokio::task::block_in_place(|| -> Result<()> {
            if let Some((_, base, source)) = personal_merger(command) {
                for revision in [base, source] {
                    super::project_lfs::prefetch(store, project, &execution.repository, revision)?;
                }
            }
            project_git::ensure_shared(
                &execution.repository,
                &execution.directory,
                &spec.branch,
                &mut git,
            )?;
            if let Some(base) = project_merger_base(command) {
                store
                    .capture_factory_merger_git(project, command, || {
                        advance_maintenance_base(&execution.directory, &spec.branch, base, git)
                    })
                    .map_err(store_error)??;
            }
            Ok(())
        })?;
        store
            .factory_merger_prompt_attempt(command.id)
            .map_err(store_error)?;
        let admitted = if let Some(admission) = admission {
            admission.staging.store(true, Ordering::SeqCst);
            let admitted = client
                .reconcile_staged_prompt(
                    &session,
                    &message,
                    &agent.prompt,
                    &agent.images,
                    &agent.files,
                    false,
                )
                .await?;
            if admission.cancelled.load(Ordering::SeqCst)
                || store
                    .factory_initial_prompt_cancelled(command.id)
                    .map_err(store_error)?
            {
                client.cancel_inbox_prompt(&session, &message).await?;
                return Ok(());
            }
            if store
                .poll_session_interrupt(
                    command.runner_id,
                    command.id,
                    factory_protocol::SessionInterruptPoll {
                        ownership_epoch: command.ownership_epoch,
                        settled: None,
                        native_session_present: None,
                    },
                )
                .map_err(store_error)?
                .is_some()
            {
                return Ok(());
            }
            if admitted {
                client.steer_inbox_prompt(&session, &message).await?;
            }
            admission.staging.store(false, Ordering::SeqCst);
            admitted
        } else {
            deliver_missing_input(
                client,
                &session,
                &message,
                &agent.prompt,
                false,
                &agent.images,
                &agent.files,
            )
            .await?
        };
        if !admitted {
            store
                .factory_merger_receipt(
                    command.id,
                    false,
                    execution.archive_cursor.as_deref(),
                    Some("prompt_unconfirmed"),
                )
                .map_err(store_error)?;
            store
                .factory_merger_progress(
                    command.id,
                    AgentPhase::Starting,
                    factory_protocol::directs::PROMPT_DELIVERY_WAIT,
                )
                .map_err(store_error)?;
            return Ok(());
        }
        store
            .factory_merger_receipt(command.id, true, execution.archive_cursor.as_deref(), None)
            .map_err(store_error)?;
        return Ok(());
    }
    let mut external = Vec::new();
    for (kind, name) in [
        (QuestionKind::Form, "form"),
        (QuestionKind::Permission, "permission"),
    ] {
        let values = client.session_items(&session, name).await?;
        for value in values.as_array().context("Invalid Merger questions")? {
            external.push(ExternalQuestion {
                kind,
                external_id: value["id"].as_str().context("Question ID missing")?.into(),
                payload: value.clone(),
            });
        }
    }
    let questions = store
        .sync_questions(
            command.runner_id,
            command.id,
            QuestionSnapshot {
                family: false,
                ownership_epoch: command.ownership_epoch,
                questions: external,
            },
        )
        .map_err(store_error)?;
    for question in questions
        .iter()
        .filter(|q| q.state == QuestionState::AnswerQueued)
    {
        if let (Some(answer), Some(request)) = (&question.answer, question.answer_request) {
            let state = client
                .reply_question(
                    &session,
                    question.external.kind,
                    &question.external.external_id,
                    answer,
                )
                .await?;
            store
                .answer_delivery(
                    command.runner_id,
                    question.id,
                    AnswerDelivery {
                        request_id: RequestId::new(),
                        ownership_epoch: command.ownership_epoch,
                        answer_request: request,
                        state,
                    },
                )
                .map_err(store_error)?;
        }
    }
    let waiting = questions.iter().any(|q| q.state != QuestionState::Answered);
    if client
        .resume_interactive_inbox(&session, usize::from(waiting), |id| {
            id == message || id.starts_with("msg_factory_queue_")
        })
        .await?
    {
        if execution.settlement_ready {
            store
                .factory_merger_receipt(command.id, true, execution.archive_cursor.as_deref(), None)
                .map_err(store_error)?;
        }
    }
    let target = store
        .factory_merger_latest_prompt(command.id)
        .map_err(store_error)?
        .map_or_else(|| message.clone(), queued_prompt_message_id);
    use factory_opencode::InteractiveTurn;
    let turn = client.observe_interactive_turn(&session, &target).await?;
    if turn == InteractiveTurn::Stopped && !execution.settlement_ready {
        // Reuse the durable retry fence. Its deadline starts at the first idle
        // observation, not at prompt creation: long turns must get the same
        // projection-settlement grace as short turns. Restarts keep this fence.
        archive_execution(store, client, execution, false, Some("execution_idle")).await?;
        if execution.archive_complete {
            store
                .factory_merger_receipt(
                    command.id,
                    true,
                    execution.archive_cursor.as_deref(),
                    Some("execution_idle"),
                )
                .map_err(store_error)?;
        }
        store.factory_merger_progress(command.id,AgentPhase::Finalizing,
            "Die Factory wartet auf die native Ergebnisprojektion und gleicht dieselbe Ausführung nach 30 Sekunden automatisch erneut ab.").map_err(store_error)?;
        return Ok(());
    }
    let finished = turn.terminal(execution.settlement_ready);
    // A native completed turn and the exact Git ancestry/cleanliness checks
    // authorize publication. Copying old session pages is not a Git gate.
    if !finished || waiting {
        let (phase, summary) = interactive_progress(turn, waiting);
        archive_execution(store, client, execution, false, None).await?;
        store
            .factory_merger_progress(command.id, phase, summary)
            .map_err(store_error)?;
        return Ok(());
    }
    let success = turn == InteractiveTurn::Succeeded;
    let result = if success {
        let result = tokio::task::block_in_place(|| {
            store.capture_factory_merger_git(project,command,|| -> Result<String> {
            project_git::ensure_shared(&execution.repository,&execution.directory,&spec.branch,&mut git)?;
            ensure!(git(&execution.directory,&["symbolic-ref","--short","HEAD"])?==spec.branch,
                "Merger changed its workspace branch; no publication performed");
            ensure!(git(&execution.directory,&["status","--porcelain=v1","--untracked-files=all"])?.is_empty(),
                "Merger left uncommitted changes; preserve work and continue in the Merger tab");
            let oid=git(&execution.directory,&["rev-parse","HEAD"])?;
            ensure!(valid_git_oid(&oid),"Invalid Merger commit");
            if let Some((sequence,base,source))=personal_merger(command) {
                git(&execution.directory,&["merge-base","--is-ancestor",base,&oid])?;
                git(&execution.directory,&["merge-base","--is-ancestor",source,&oid])?;
                for repair in store.engineer_repair_commits(project,sequence).map_err(store_error)? {
                    git(&execution.directory,&["merge-base","--is-ancestor",&repair,&oid])?;
                }
            } else if let Some(base)=project_merger_base(command) {
                git(&execution.directory,&["merge-base","--is-ancestor",base,&oid])?;
            }
            git(&execution.repository,&["update-ref",&format!("refs/factory/commits/{oid}"),&oid])?;
            Ok(oid)
        }).map_err(store_error).and_then(|result|result)
        });
        match result {
            Ok(oid) => Some(oid),
            Err(error) => {
                store.factory_merger_git_failure(command.id,AgentProgress {
                    session_id:session,message_id:message,phase:AgentPhase::Failed,
                    summary:format!("Git-Prüfung fehlgeschlagen: {error:#}. Arbeitsstand bleibt erhalten."),
                }).map_err(store_error)?;
                return Ok(());
            }
        }
    } else {
        None
    };
    store
        .factory_merger_finished(
            command.id,
            CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: session,
                    message_id: message,
                    phase: if success {
                        AgentPhase::Succeeded
                    } else {
                        AgentPhase::Failed
                    },
                    summary: if success {
                        MERGER_HANDOFF_SUMMARY.into()
                    } else {
                        "Integrator fehlgeschlagen; Arbeitsstand und Verlauf bleiben erhalten."
                            .into()
                    },
                },
            },
            result.as_deref(),
        )
        .map_err(store_error)?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/factory_sessions/execution.rs"]
mod tests;
