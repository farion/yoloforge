//! Runner execution lifecycle.
use super::*;

pub(super) async fn report(
    client: &FactoryClient,
    journal: &Journal,
    registration: RegistrationId,
    record: Record,
    args: &Args,
) -> Result<()> {
    let id = record.command.id;
    report_inner(client, journal, registration, record, args).await
        .with_context(|| health::ResultDelivery(id))
}

pub(super) async fn finish_chat(client: &FactoryClient, journal: &Journal, registration: RegistrationId,
    mut record: Record, args: &Args, progress: AgentProgress,
) -> Result<()> {
    anyhow::ensure!(factory_protocol::directs::is_chat(&record.command)
        && matches!(progress.phase, AgentPhase::Succeeded | AgentPhase::Failed), "Chat turn is not complete");
    // The native answer is the Chat result. History mirroring must run after
    // delivery, never as a prerequisite for the answer or its action links.
    archive::publish_live_tail(client, journal, &mut record, args, registration).await
        .context("Delivering completed Chat answer before stream closure")?;
    record.result = Some(CommandOutput::Agent { agent: progress });
    tokio::task::block_in_place(|| journal.save(&record))?;
    report(client, journal, registration, record, args).await
}

pub(super) async fn report_inner(
    client: &FactoryClient,
    journal: &Journal,
    registration: RegistrationId,
    mut record: Record,
    args: &Args,
) -> Result<()> {
    let effective = setup::effective(args, &record.command)?;
    let args = &effective;
    let conversational = factory_protocol::interactive::background_archive(&record.command);
    let chat = factory_protocol::directs::is_chat(&record.command);
    let lost_session = worker_session_lost(&record.result);
    if termination::process(client, journal, &mut record, args, registration).await
        .with_context(|| format!("Checking termination before reporting command {}", record.command.id))? {
        return Ok(());
    }
    if command_control::reconcile(client,journal,&mut record,args,registration,&Default::default()).await
        .context("Reconciling command control before result delivery")? {
        return Ok(());
    }
    if lost_session {
        // The failure receipt must reach recovery even when the native archive
        // source has disappeared. Do not mark the missing history complete.
    } else if conversational && !chat {
        if let Err(error) = conversation_archive::capture(journal, &mut record, args).await {
            let summary = format!("Lokaler Chat-Verlauf konnte nicht gespeichert werden; automatischer Wiederholungsversuch folgt: {error:#}")
                .chars().take(2048).collect();
            client.observe_agent(record.command.runner_id, registration, record.command.id, &ObserveAgent {
                ownership_epoch: record.command.ownership_epoch,
                progress: AgentProgress { session_id: record.command.session_id(),
                    message_id: agent_message_id(record.command.id), phase: AgentPhase::Unknown, summary },
            }).await?;
            return Err(error).context("Capturing local conversational archive");
        }
    } else if !chat {
        upload_result_bundle(client, registration, &record).await?;
    }
    if containment::ready(&record, args).await.is_err() {
        client.observe_agent(record.command.runner_id,registration,record.command.id,&ObserveAgent {ownership_epoch:record.command.ownership_epoch,progress:AgentProgress {session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),phase:AgentPhase::Unknown,summary:"Contained runtime identity/state unavailable; local result retained and stream reserved".into()}}).await?;
        return Ok(());
    }
    if !lost_session && !compaction::process(client, journal, &mut record, args, registration, false).await
        .with_context(|| format!("Checking compaction before reporting command {}", record.command.id))? {
        return Ok(());
    }
    let archived = if lost_session || conversational || publication::is_approved_publication(&record.command) {
        Ok(true)
    } else {
        archive::step(client, journal, &mut record, args, registration).await
    };
    if !matches!(archived, Ok(true)) {
        let summary = match &archived {
            Ok(_) => "Execution result recorded locally; final session archive pending.".to_owned(),
            Err(error) => format!("Session-Archiv konnte nicht gespeichert werden; Ergebnis bleibt lokal erhalten und der Import wird erneut versucht: {error:#}")
                .chars().take(2048).collect(),
        };
        client.observe_agent(record.command.runner_id,registration,record.command.id,&ObserveAgent {
            ownership_epoch:record.command.ownership_epoch,
             progress:AgentProgress {session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),phase:AgentPhase::Finalizing,summary},
        }).await?;
        archived?;
        return Ok(());
    }
    // Excerpts are a live preview, not a prerequisite for native continuation.
    // A frozen conversational archive delivers the complete text in background.
    if !conversational && !lost_session {
        sync_excerpt(client, journal, registration, &record).await
            .with_context(|| format!("Reporting session excerpt for command {}", record.command.id))?;
    }
    let result = record
        .result
        .clone()
        .ok_or_else(|| anyhow::anyhow!("missing journal result"))?;
    let delivered = client
        .command_result(
            record.command.runner_id,
            registration,
            record.command.id,
            &CommandResult {
                request_id: record.result_request,
                ownership_epoch: record.command.ownership_epoch,
                result,
            },
        )
        .await;
    if matches!(
        &delivered,
        Err(ClientError::Http {
            code: Some(ErrorCode::WorkConflict),
            ..
        })
    ) && termination::process(client, journal, &mut record, args, registration).await?
    {
        return Ok(());
    }
    if matches!(
        &delivered,
        Err(ClientError::Http {
            code: Some(ErrorCode::WorkConflict),
            ..
        })
    ) && client
        .runner_compaction(
            record.command.runner_id,
            registration,
            record.command.id,
            record.command.ownership_epoch,
        )
        .await?
        .is_some_and(|r| !r.state.terminal())
    {
        return Ok(());
    }
    let ack=delivered.with_context(|| format!("Reporting result for command {}", record.command.id))?;
    if chat {command_control::terminal_ack(&mut record,&ack);}
    record.reported = true;
    tokio::task::block_in_place(|| journal.save(&record))?;
    // Cleanup failure must not replay the result; idle backfill retries it.
    if let Err(error) = archive::archive_decision(journal, &mut record, args).await {
        eprintln!("Decision session archival deferred for {}: {error}", record.command.id);
    }
    println!("Command {} result confirmed", record.command.id);
    Ok(())
}

pub(super) async fn upload_result_bundle(client: &FactoryClient, registration: RegistrationId, record: &Record) -> Result<()> {
    let bundle = match &record.result {
        Some(CommandOutput::Checkpoint { checkpoint }) => Some((checkpoint, None)),
        _ => None,
    };
    if let Some((checkpoint, snapshot)) = bundle {
        client.snapshot_delivery_ready(record.command.runner_id, record.command.id)?;
        let bytes = tokio::task::block_in_place(|| checkpoint::bundle_bytes(checkpoint))?;
        let receipt = client
            .upload_snapshot_bundle(
                record.command.runner_id,
                registration,
                record.command.id,
                record.command.ownership_epoch,
                snapshot,
                bytes,
            )
            .await.with_context(|| format!("Uploading snapshot bundle for command {}", record.command.id))?;
        anyhow::ensure!(
            receipt.sha256 == checkpoint.bundle_sha256 && receipt.bytes == checkpoint.bundle_bytes,
            "Factory bundle receipt differs"
        );
    }
    Ok(())
}

pub(super) async fn sync_excerpt(
    client: &FactoryClient,
    journal: &Journal,
    registration: RegistrationId,
    record: &Record,
) -> Result<()> {
    if let Some(excerpt) = &record.excerpt {
        let id=record.command.id;
        let epoch=record.command.ownership_epoch;
        let Some(digest)=journal.excerpt_receipts.pending(id,epoch,excerpt.revision.0,excerpt)? else {return Ok(());};
        let ack=client
            .report_excerpt(
                record.command.runner_id,
                registration,
                record.command.id,
                &ReportExcerpt {
                    ownership_epoch: record.command.ownership_epoch,
                    excerpt: excerpt.clone(),
                },
            )
            .await?;
        anyhow::ensure!(&ack==excerpt,"Factory returned a different session excerpt");
        journal.excerpt_receipts.confirm(id,epoch,excerpt.revision.0,digest);
    }
    Ok(())
}

pub(super) async fn commands(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    known: &mut Vec<CommandId>,
    health: &health::Health,
    startup_readiness: &std::sync::Arc<startup::Readiness>,
    lanes: &mut dispatch::Lanes,
) -> Result<()> {
    lanes.collect(health).await?;
    let wakeup=lanes.wakeup();
    let changed=wakeup.notified();
    let retry=lanes.retry_deadline();
    let update=tokio::select! {
        response=lanes.receive(client,args.id,registration,known)=>Some(response),
        _=changed=>None,
        _=async {
            if let Some(deadline)=retry {tokio::time::sleep_until(deadline.into()).await;}
            else {std::future::pending::<()>().await;}
        }=>None,
    };
    if let Some(update)=update {
        match update {
            Ok((commands,revision,changed))=>lanes.received(commands,revision,changed),
            Err(error)=>{lanes.receive_failed();return Err(error.into());},
        }
    }
    // Keep an in-flight long poll while native events or lane completions wake
    // individual command passes. A transport deadline is not a work trigger.
    lanes.collect(health).await?;
    let pending=lanes.pending();
    startup_readiness.retain(&pending);
    for command in lanes.order(&pending, known) {
        lanes.admit(client, journal, args, registration, health, startup_readiness, command)?;
    }
    *known = pending.iter().map(|command| command.id).collect();
    lanes.retain(&pending,health);
    Ok(())
}

pub(super) async fn command_maintenance(client: &FactoryClient, journal: &Journal, args: &Args,
    registration: RegistrationId, next_delivery: &mut usize,
    delivery_retry:&mut std::collections::HashMap<CommandId,std::time::Instant>,
    health: &health::Health,
) -> Result<Option<std::time::Instant>> {
    let outbox = tokio::task::block_in_place(|| journal.unreported())?;
    // A full page cannot prove that a later failed delivery disappeared.
    if outbox.len() < 32 { health.retain_deliveries(&outbox); }
    // One old delivery per poll: slow or failed uploads must not monopolize
    // the work loop. Rotate so one bad result cannot starve the next one.
    delivery_retry.retain(|id,_|outbox.contains(id));
    if let Some(id)=outbox.iter().cycle().skip(*next_delivery%outbox.len().max(1)).take(outbox.len())
        .find(|id|delivery_retry.get(id).is_none_or(|due|*due<=std::time::Instant::now())).copied() {
        *next_delivery = next_delivery.wrapping_add(1);
        // A journal write wakes local consumers too. It must not bypass the
        // retry deadline of the same failed/claimed delivery.
        delivery_retry.insert(id,std::time::Instant::now()+Duration::from_secs(3));
        if let Some(_claim) = journal.claim_record(id)? {
          if let Some(record) = tokio::task::block_in_place(|| journal.record(id))?.filter(|record| !record.reported) {
            health.deferred(&format!("Result delivery {id}"),
                 command_control::deliver_retained(client,journal,record,args,registration).await)?;
          }
        }
        if journal.record(id)?.is_some_and(|record|record.reported) {delivery_retry.remove(&id);}
    }
    health.deferred("Input file cleanup", input_files::collect(client, journal, args, registration).await)?;
    let remaining=journal.unreported()?;
    Ok(remaining.iter().map(|id|delivery_retry.get(id).copied().unwrap_or_else(std::time::Instant::now)).min())
}

pub(super) fn independent_sessions(left: &RunnerCommand, right: &RunnerCommand) -> bool {
    left.session_root() != right.session_root()
}

pub(super) fn continue_agent_start(command: &RunnerCommand, progress: &AgentProgress, already_continued: bool) -> bool {
    !already_continued && command.kind == CommandKind::RunAgent && progress.phase == AgentPhase::Starting
        && progress.summary == agent::SESSION_CREATED_WITHOUT_PROMPT
        && command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_none())
}

pub(super) async fn process_command(client: &FactoryClient, journal: &Journal, args: &Args,
    registration: RegistrationId, health: &health::Health,
    startup_readiness: &startup::Readiness,
    live_output: &mut std::collections::HashMap<CommandId, factory_opencode::LiveOutput>,
    command: RunnerCommand,
) -> Result<dispatch::PassState> {
    let Some(_claim) = journal.claim_command(&command) else { return Ok(dispatch::PassState::Retry); };
    let mut disposition=dispatch::PassState::Waiting;
    let pickup_ms = startup::unix_ms();
    let pass_started = std::time::Instant::now();
        let operation = format!("Command {}", command.id);
        let outcome:Result<bool> = async {
        anyhow::ensure!(
            command.runner_id == args.id,
            "server returned a different runner's command"
        );
        anyhow::ensure!(command.agent_spec.as_ref().is_none_or(|spec| spec.role != APPROVED_PUBLICATION_ROLE),
            "Separate publication commands were removed; use the Merger");
        let fresh_progress = (command.state == CommandState::Accepted).then(|| command.agent_progress.clone());
        let mut record = tokio::task::block_in_place(|| journal.receive(command))?;
        let effective = setup::effective(args, &record.command)?;
        let args = &effective;
        if record.recovery_required {
            if recovery::restore_controller(journal,&mut record,args).await? {
                disposition=dispatch::PassState::Again;
                // This lane was admitted as observation-only. Execute only
                // after the next admission protects its actual workspace.
                return Ok(true);
            }
            if record.command.kind == CommandKind::RunAgent {
                client
                    .observe_agent_report(
                        args.id,
                        registration,
                        record.command.id,
                        &ObserveAgentReport {
                            ownership_epoch: record.command.ownership_epoch,
                            progress: recovery::observe(&record, args).await,
                            recovery: Some(AgentRecoveryAction::InternalError),
                        },
                    )
                    .await?;
            }
            return Ok(true);
        }
        // A running native turn already has both the durable local ACK and
        // the accepted inbox assignment. Restart/recovery still reconciles
        // the current server state before touching the session.
        let continuing=fresh_progress.is_some() && record.command.state==CommandState::Accepted
            && record.result.is_none() && !record.reported
            && record.agent.as_ref().is_some_and(|agent|agent.prompt_attempted)
            && live_output.contains_key(&record.command.id);
        if !continuing {
            let ack = client.acknowledge(args.id, registration, record.command.id, &AckCommand {
                request_id: record.ack_request,
                ownership_epoch: record.command.ownership_epoch,
            }).await?;
            if command_control::terminal_ack(&mut record,&ack) {
                tokio::task::block_in_place(|| journal.save(&record))?;
                return Ok(true);
            }
            record.command = ack;
        }
        // An idempotent ACK replay can contain older progress than the inbox.
        if let Some(progress) = fresh_progress { record.command.agent_progress = progress; }
        let startup = startup::Updates::new(client, registration, &record.command);
        if startup.enabled() && record.agent.as_ref().is_none_or(|a| !a.prompt_attempted) && record.result.is_none() {
            eprintln!("direct_start event=pickup stream={} command={} kind={:?} queued_ms={} pickup_ms={} ack_ms={}",
                record.command.stream_id, record.command.id, record.command.kind,
                record.command.created_unix_ms, pickup_ms, startup::unix_ms());
        }
        tokio::task::block_in_place(|| journal.save(&record))?;
        if termination::process(client, journal, &mut record, args, registration).await? {
            return Ok(true);
        }
        // A restarted Runner has no live subscription yet. Install it before
        // control reconciliation can return Waiting, or the native idle event
        // after an asynchronous interrupt may never wake this command.
        if record.command.kind==CommandKind::RunAgent && record.result.is_none()
            && !live_output.contains_key(&record.command.id) {
            if let Some(native)=args.opencode_registration.as_ref()
                .and_then(|path|OpenCodeClient::from_registration(path).ok()) {
                live_output.insert(record.command.id,native.observe_live_output_in_background(&record.command.session_id()));
            }
        }
        if command_control::reconcile(client, journal, &mut record, args, registration, live_output).await? {
            if let Some(live)=live_output.get(&record.command.id) {live.watch_catalog(false);}
            return Ok(true);
        }
        if publication::is_approved_publication(&record.command) && record.result.is_none() {
            client.observe_agent(args.id, registration, record.command.id, &ObserveAgent {
                ownership_epoch: record.command.ownership_epoch,
                progress: AgentProgress {
                    session_id: record.command.session_id(),
                    message_id: agent_message_id(record.command.id),
                    phase: AgentPhase::Starting,
                    summary: AGENT_START_GRANT.into(),
                },
            }).await?;
            let result = match project_sync::submit_reviewed(client, args, registration, journal, &record).await {
                Ok(None) => match tokio::task::block_in_place(|| publication::publish_approved(journal, &record, args)) {
                    Ok(()) => project_sync::confirm_publication(client, args, registration, journal, &record).await.map(|()| None),
                    Err(error) => Err(error),
                },
                other => other,
            };
            publication::complete_approved_submission(&mut record, result)?;
            tokio::task::block_in_place(|| journal.save(&record))?;
            report(client, journal, registration, record, args).await?;
            return Ok(true);
        }
        if record.command.kind == CommandKind::RunAgent && record.result.is_none() {
            if let Some(live)=live_output.get(&record.command.id) {
                live.watch_catalog(record.agent.as_ref().is_none_or(|agent|!agent.prompt_attempted));
            }
            if containment::ready(&record, args).await.is_err() {
                disposition=dispatch::PassState::Retry;
                client.observe_agent(args.id,registration,record.command.id,&ObserveAgent {ownership_epoch:record.command.ownership_epoch,progress:AgentProgress {session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),phase:AgentPhase::Unknown,summary:"Contained runtime unavailable, changed or frozen; no external write attempted".into()}}).await?;
                return Ok(true);
            }
            let mut continued_start = false;
            let mut checked_open_code = startup_readiness.take(&record.command, registration);
            let mut progress = loop {
                let progress = match agent::step_with_startup(journal, &mut record, args, Some((client, registration)), &startup, &mut checked_open_code).await {
                    Ok(progress) => progress,
                    Err(error) if error.downcast_ref::<factory_opencode::ObservationReadFailed>().is_some() => {
                        disposition=dispatch::PassState::Retry;
                        // Retry this same journal/session on the next round-robin poll.
                        // No synthetic progress, command result, prompt replay or
                        // process restart: the managed native turn keeps running.
                        eprintln!("OpenCode observation deferred for {}: {error:#}", record.command.id);
                        if startup.enabled() && record.agent.as_ref().is_none_or(|a| !a.prompt_attempted) {
                            startup.show("opencode_retry", "");
                        } else if let Some(progress) = record.command.agent_progress.clone() {
                            client.observe_agent_report(args.id, registration, record.command.id, &ObserveAgentReport {
                                ownership_epoch: record.command.ownership_epoch, progress,
                                recovery: Some(AgentRecoveryAction::ReconnectOpenCode),
                            }).await?;
                        }
                        return Ok(true);
                    }
                    Err(error) => {
                        let action=record.agent.as_ref().and_then(|a|a.recovery)
                            .filter(|action|action.failure_state(false).is_some())
                            .unwrap_or_else(||agent::failure_action(&error));
                        client.observe_agent_report(args.id,registration,record.command.id,&ObserveAgentReport {
                            ownership_epoch:record.command.ownership_epoch,
                            progress:AgentProgress {
                                session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),
                                phase:AgentPhase::Unknown,summary:format!("{error:#}"),
                            },
                            recovery:Some(action),
                        }).await?;
                        return Err(error);
                    }
                };
                // Recheck controls before sending after session creation, or
                // before processing answers and publication after observation.
                if termination::process(client, journal, &mut record, args, registration).await?
                    || client.runner_control(args.id, registration, record.command.id, record.command.ownership_epoch)
                        .await?.is_some_and(|control| control.state != PauseState::Released)
                {
                    return Ok(true);
                }
                if continue_agent_start(&record.command, &progress, continued_start) {
                    // The next step still runs all identity, MCP and durable prompt checks.
                    // This applies to implementers and controllers too: no question,
                    // compaction or archive pass may delay their initial submission.
                    continued_start = true;
                    continue;
                }
                break progress;
            };
            // An empty session emits no event when the durable grace period
            // expires. Schedule that observation without delaying real inputs.
            disposition=dispatch::PassState::idle_recheck(progress.phase,
                record.agent.as_ref().and_then(|a|a.recovery),
                record.agent.as_ref().and_then(|a|a.idle_without_result_since_ms),
                startup::unix_ms(),std::time::Instant::now());
            if let Some(live)=live_output.get(&record.command.id) {
                live.watch_catalog(matches!(progress.phase,AgentPhase::Starting|AgentPhase::Unknown)
                    && record.agent.as_ref().is_none_or(|agent|!agent.prompt_attempted));
            }
            if startup.enabled() && progress.phase == AgentPhase::Starting
                && !progress.summary.starts_with("MCP-Verbindung wird erneut versucht:")
                && record.agent.as_ref().is_some_and(|a| !a.prompt_attempted) {
                if let Some(native) = checked_open_code {
                    startup_readiness.keep(&record.command, registration, native);
                }
            }
            // Show delivery of a manual turn before compaction, questions,
            // transcript sampling or archive transfers can delay the update.
            let reported_running = progress.phase == AgentPhase::Running
                && record.command.agent_spec.as_ref().is_some_and(|spec| factory_protocol::directs::is_manual_role(&spec.role))
                && !record.command.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::Running);
            if reported_running {
                eprintln!("direct_start event=running stream={} command={} pass_ms={} at_ms={}",
                    record.command.stream_id, record.command.id, pass_started.elapsed().as_millis(), startup::unix_ms());
                client.observe_agent_report(args.id, registration, record.command.id, &ObserveAgentReport {
                    ownership_epoch: record.command.ownership_epoch,
                    recovery: record.agent.as_ref().and_then(|a| a.recovery),
                    progress: progress.clone(),
                }).await?;
            }
            if progress.phase == AgentPhase::Failed && progress.summary == WORKER_SESSION_LOST {
                // Nothing below may read or send to a context whose absence was
                // just confirmed. Persist the terminal receipt before reporting;
                // a lost Factory response retries this exact result after restart.
                record.result = Some(CommandOutput::Agent { agent: progress });
                live_output.remove(&record.command.id);
                tokio::task::block_in_place(|| journal.save(&record))?;
                report(client, journal, registration, record, args).await?;
                return Ok(true);
            }
            if matches!(progress.phase, AgentPhase::Succeeded | AgentPhase::Failed)
                && !agent::seal_followups(client, registration, &record).await?
            {
                progress.phase = AgentPhase::Running;
                progress.summary = "Waiting to deliver a queued OpenCode prompt".into();
            }
            if factory_protocol::directs::is_chat(&record.command)
                && matches!(progress.phase, AgentPhase::Succeeded | AgentPhase::Failed) {
                live_output.remove(&record.command.id);
                finish_chat(client, journal, registration, record, args, progress).await?;
                return Ok(true);
            }
            if record.agent.is_some() && archive::terminal_live_output(&record.command,progress.phase)
            {
                // Deliver the completed reply (including editable-form links)
                // independently of background transcript history reads.
                archive::publish_live_tail(client, journal, &mut record, args, registration).await
                    .context("Delivering completed native turn update before stream closure")?;
                // Chats end with the native turn. They have no artifact,
                // snapshot or full-history capture to finalize.
                if progress.phase == AgentPhase::Succeeded && !factory_protocol::directs::is_chat(&record.command) {
                    let mut finalizing = progress.clone();
                    finalizing.phase = AgentPhase::Finalizing;
                    finalizing.summary = if factory_protocol::interactive::background_archive(&record.command) {
                        "OpenCode-Turn beendet; Verlauf und Arbeitsstand werden lokal gesichert"
                    } else { "OpenCode-Turn beendet; Snapshot und Session-Archiv werden gespeichert" }.into();
                    client.observe_agent(args.id, registration, record.command.id, &ObserveAgent {
                        ownership_epoch: record.command.ownership_epoch, progress: finalizing,
                    }).await?;
                }
            }
            let allow_compaction = matches!(
                progress.phase,
                AgentPhase::Running | AgentPhase::WaitingInput
            );
            compaction::process(
                client,
                journal,
                &mut record,
                args,
                registration,
                allow_compaction,
            )
            .await?;
            if client
                .runner_control(
                    args.id,
                    registration,
                    record.command.id,
                    record.command.ownership_epoch,
                )
                .await?
                .is_none_or(|c| c.state == PauseState::Released)
            {
                questions::process(client, journal, &mut record, args, registration).await?;
            }
            if agent::capture(&mut record, args).await.is_ok() {
                tokio::task::block_in_place(|| journal.save(&record))?;
            }
            if matches!(progress.phase, AgentPhase::Succeeded | AgentPhase::Failed) {
                if progress.phase == AgentPhase::Succeeded && is_implementer(&record.command)
                    && record.command.requires_target_git()
                {
                    progress.phase = AgentPhase::Failed;
                    progress.summary = "Implementer darf den Zielbranch nicht ändern. Arbeitsstand bleibt erhalten.".into();
                }
                if agent_execution_succeeded(&progress)
                    && factory_protocol::project_sync::is_checkout_repair(&record.command) {
                    let verified=tokio::task::block_in_place(|| -> anyhow::Result<()> {
                        let execution=record.agent.as_ref().context("Integrator execution missing")?;
                        crate::checkout_repair::verify_result(&execution.workspace.path)
                    });
                    if let Err(error)=verified {
                        progress.phase=AgentPhase::Failed;
                        progress.summary=format!("Integrator-Git-Reparatur fehlgeschlagen: {error:#}");
                    }
                }
                if agent_execution_succeeded(&progress)
                    && record
                        .command
                        .agent_spec
                        .as_ref()
                        .is_some_and(|s| !s.read_only && !factory_protocol::directs::is_manual_role(&s.role))
                    && !factory_protocol::project_sync::is_checkout_repair(&record.command)
                {
                    if reviewed_merger(&record.command) {
                        let mut checking = progress.clone();
                        checking.phase = AgentPhase::Finalizing;
                        checking.summary = MERGER_GIT_RECHECK.into();
                        if let Err(error) = client.observe_agent(args.id, registration, record.command.id, &ObserveAgent {
                            ownership_epoch: record.command.ownership_epoch,
                            progress: checking,
                        }).await {
                            eprintln!("Merger {} progress update unavailable: {error:#}", record.command.id);
                        }
                    }
                    let planned_git = record.command.requires_target_git();
                    let review_first = implementer_needs_review_snapshot(&record.command)
                        || !planned_git && record.command.agent_spec.as_ref().is_some_and(|s| s.defer_publication);
                    let central = if reviewed_merger(&record.command) || personal_merger(&record.command).is_some()
                        || project_merger_base(&record.command).is_some() {
                        project_sync::submit_reviewed(client, args, registration, journal, &record).await
                    } else { Ok(None) };
                    let waiting_for_approval = matches!(&central, Ok(Some(_)));
                    let publication = match central {
                        Ok(Some(_)) => Ok(None),
                        Err(error) => Err(error),
                        Ok(None) => tokio::task::block_in_place(|| if review_first {
                        publication::prepare_for_review(journal, &record, args, &progress.summary)
                            .and_then(|path| path.map(Some).ok_or_else(|| anyhow::anyhow!("Missing review snapshot destination")))
                    } else if is_implementer(&record.command) {
                        Ok(None)
                    } else {
                        publication::publish_with_summary(journal, &record, args, &progress.summary)
                        }),
                    };
                    let managed = record.command.workspace_spec.as_ref().and_then(|spec| spec.setup.as_ref())
                        .is_some_and(|setup| managed_repository(&setup.repository_source));
                    let publication = match publication {
                        Ok(Some(path)) if !review_first => {
                            project_sync::confirm_publication(client, args, registration, journal, &record).await
                                .map(|()| Some(path))
                        }
                        other => other,
                    };
                    let outcome = match &publication {
                        Ok(Some(_)) if review_first => PublicationOutcome::NotPublished,
                        Ok(Some(_)) if managed => PublicationOutcome::Managed,
                        Ok(Some(_)) => PublicationOutcome::Local,
                        Ok(None) => PublicationOutcome::NotPublished,
                         Err(_) if review_first => PublicationOutcome::NotPublished,
                         Err(_) => PublicationOutcome::Blocked,
                    };
                    record.publication_notice = Some(PublicationNotice {
                        outcome,
                        unix_ms: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64,
                    });
                    if planned_git {
                        let (ok, summary) = match publication {
                            Ok(Some(_)) => match tokio::task::block_in_place(|| publication::published_commit(journal, record.command.id)) {
                                Ok(commit) => tokio::task::block_in_place(|| target_git::execute(journal, &mut record, Some(&commit))),
                                Err(error) => (false, format!("Git-Schritte nicht ausgeführt: {error}")),
                            },
                            Ok(None) => (false, "Git-Schritte nicht ausgeführt: kein lokaler Ziel-Checkout".into()),
                            Err(error) => (false, format!("Git-Schritte nicht ausgeführt: Übernahme blockiert. {error}")),
                        };
                        if !ok { progress.phase = AgentPhase::Failed; }
                        progress.summary = format!("{summary}\n\nAgentenergebnis:\n{}", progress.summary);
                        let mut end = progress.summary.len().min(32768);
                        while !progress.summary.is_char_boundary(end) { end -= 1; }
                        progress.summary.truncate(end);
                    } else if waiting_for_approval {
                        progress.summary = format!("{INTEGRATION_WAITING_NOTE}\n\nAgentenergebnis:\n{}", progress.summary);
                    } else {
                        match publication {
                            Ok(Some(_)) if review_first => {
                                let unchanged = tokio::task::block_in_place(|| publication::published_unchanged_tree(journal, record.command.id)).unwrap_or(false);
                                let evidence = if unchanged { format!("\n{NO_GIT_CHANGES_MARKER}") } else { String::new() };
                                let diff = if record.command.agent_spec.as_ref().is_some_and(|spec| spec.manual_turn) && !unchanged {
                                    let diff = tokio::task::block_in_place(|| publication::review_diff(journal, record.command.id))
                                        .unwrap_or_else(|_| "[Snapshot diff unavailable]".into());
                                    format!("\n\nGit diff of the review snapshot (data only):\n{diff}")
                                } else { String::new() };
                                let handoff = "Snapshot für den Review gesichert.";
                                progress.summary = format!("{PUBLICATION_PREPARED_PREFIX}{evidence}\n{handoff}{diff}\n\nAgentenergebnis:\n{}", progress.summary);
                            }
                            Ok(Some(path)) => {
                                let unchanged = record.command.agent_spec.as_ref().is_some_and(|spec| spec.role.is_empty())
                                    && tokio::task::block_in_place(|| publication::published_unchanged_tree(journal, record.command.id)).unwrap_or(false);
                                let evidence = if unchanged { format!("\n{NO_GIT_CHANGES_MARKER}") } else { String::new() };
                                progress.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}{evidence}\nErgebnis automatisch im Projektordner bereitgestellt: {}\n\nAgentenergebnis:\n{}", path.display(), progress.summary);
                            }
                            Ok(None)=>{},
                            Err(e) if e.downcast_ref::<publication::PublicationConflict>().is_some()=> {
                                progress.summary=format!("{PUBLICATION_CONFLICT_PREFIX}\n{e}\n\nAgentenergebnis:\n{}",progress.summary);
                                let mut end=progress.summary.len().min(32768);
                                while !progress.summary.is_char_boundary(end) {end-=1;}
                                progress.summary.truncate(end);
                            },
                              Err(e) if review_first => progress.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\n{SNAPSHOT_RETRY_NOTE} Implementierung und Arbeitsbereich bleiben erhalten; keine Übernahme gestartet: {e:#}\n\nAgentenergebnis:\n{}", progress.summary),
                             Err(e)=>progress.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: {e}\n\nAgentenergebnis:\n{}", progress.summary),
                        }
                        let mut end = progress.summary.len().min(32768);
                        while !progress.summary.is_char_boundary(end) { end -= 1; }
                        progress.summary.truncate(end);
                    }
                }
                record.result = Some(CommandOutput::Agent { agent: progress });
                live_output.remove(&record.command.id);
                tokio::task::block_in_place(|| journal.save(&record))?;
                report(client, journal, registration, record, args).await?;
            } else {
                if !reported_running {
                    client.observe_agent_report(
                            args.id,
                            registration,
                            record.command.id,
                            &ObserveAgentReport {
                                ownership_epoch: record.command.ownership_epoch,
                                recovery:record.agent.as_ref().and_then(|a|a.recovery)
                                    .or_else(||(record.agent.is_none() && progress.phase==AgentPhase::Unknown)
                                        .then_some(AgentRecoveryAction::WaitForRuntime)),
                                progress,
                            },
                        )
                        .await?;
                }
                sync_excerpt(client, journal, registration, &record).await?;
                let live = live_output.get(&record.command.id);
                archive::step_with_live_output(client, journal, &mut record, args, registration, live).await?;
            }
            return Ok(true);
        }
        if record.result.is_none() {
            if matches!(
                record.command.kind,
                CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview
            ) {
                anyhow::bail!("Separate checkpoint review and integration were removed");
            }
            if record.command.kind == CommandKind::PrepareWorkspace
                && !factory_protocol::directs::uses_checkout(&record.command) {
                if let Some(import) = record
                    .command
                    .workspace_spec
                    .as_ref()
                    .and_then(|s| s.checkpoint.as_ref())
                {
                    let bytes = client
                        .download_checkpoint_bundle(
                            args.id,
                            registration,
                            record.command.id,
                            record.command.ownership_epoch,
                        )
                        .await?;
                    tokio::task::block_in_place(|| {
                        checkpoint::install_bundle(
                            args.workspace_root
                                .as_deref()
                                .expect("workspace root initialized"),
                            import,
                            &bytes,
                        )
                    })?;
                }
            }
            if record.command.kind == CommandKind::Checkpoint {
                let spec = client
                    .runner_checkpoint(
                        args.id,
                        registration,
                        record.command.id,
                        record.command.ownership_epoch,
                    )
                    .await?;
                record.result = Some(checkpoint::execute(journal, &mut record, args, &spec).await);
                tokio::task::block_in_place(|| journal.save(&record))?;
                report(client, journal, registration, record, args).await?;
                return Ok(true);
            }
            record.result = Some(match record.command.kind {
                // Explicitly read-only: safe to repeat after crash before local result commit.
                // Workspace preparation uses its own persisted plan and reconciliation.
                CommandKind::CheckOpenCode => {
                    opencode_status(&args.opencode_registration).await.into()
                }
                CommandKind::PrepareWorkspace => {
                    let provisioned = if factory_protocol::directs::uses_checkout(&record.command) {
                        project_sync::ensure_chat_repository(client, registration, journal, &record.command,
                            args.workspace_root.as_deref().expect("workspace root initialized")).await
                    } else { Ok(()) };
                    match provisioned {
                        Ok(()) => setup::prepare(journal, &mut record, args, &startup, Some((client, registration))).await
                            .unwrap_or_else(|error| setup::workspace_error(format!("{error:#}"))),
                        Err(error) => setup::workspace_error(format!("{error:#}")),
                    }
                }
                CommandKind::TargetGit => {
                    let (git_succeeded, git_summary) = tokio::task::block_in_place(|| target_git::execute(journal, &mut record, None));
                    CommandOutput::TargetGit { git_succeeded, git_summary }
                }
                CommandKind::RunAgent => unreachable!("agent execution handled above"),
                CommandKind::Checkpoint => unreachable!("checkpoint execution handled above"),
                CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview => {
                    unreachable!("review handled above")
                }
            });
            tokio::task::block_in_place(|| journal.save(&record))?;
            if startup.enabled() && record.command.kind == CommandKind::PrepareWorkspace {
                eprintln!("direct_start event=workspace_result stream={} command={} pass_ms={} at_ms={}",
                    record.command.stream_id, record.command.id, pass_started.elapsed().as_millis(), startup::unix_ms());
            }
        }
        report(client, journal, registration, record, args).await?;
        Ok(true)
        }.await;
        health.command(&operation, &outcome);
        outcome.map(|_|disposition)
}
