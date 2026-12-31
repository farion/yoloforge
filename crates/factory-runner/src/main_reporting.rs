pub(super) async fn report(
    client: &FactoryClient,
    journal: &Journal,
    registration: RegistrationId,
    record: Record,
    args: &Args,
) -> Result<()> {
    let id = record.command.id;
    report_inner(client, journal, registration, record, args)
        .await
        .with_context(|| health::ResultDelivery(id))
}

pub(super) async fn finish_chat(
    client: &FactoryClient,
    journal: &Journal,
    registration: RegistrationId,
    mut record: Record,
    args: &Args,
    progress: AgentProgress,
) -> Result<()> {
    anyhow::ensure!(
        factory_protocol::directs::is_chat(&record.command)
            && matches!(progress.phase, AgentPhase::Succeeded | AgentPhase::Failed),
        "Chat turn is not complete"
    );
    // The native answer is the Chat result. History mirroring must run after
    // delivery, never as a prerequisite for the answer or its action links.
    archive::publish_live_tail(client, journal, &mut record, args, registration)
        .await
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
    if termination::process(client, journal, &mut record, args, registration)
        .await
        .with_context(|| {
            format!(
                "Checking termination before reporting command {}",
                record.command.id
            )
        })?
    {
        return Ok(());
    }
    if command_control::reconcile(
        client,
        journal,
        &mut record,
        args,
        registration,
        &Default::default(),
    )
    .await
    .context("Reconciling command control before result delivery")?
    {
        return Ok(());
    }
    if lost_session {
        // The failure receipt must reach recovery even when the native archive
        // source has disappeared. Do not mark the missing history complete.
    } else if conversational && !chat {
        if let Err(error) = conversation_archive::capture(journal, &mut record, args).await {
            let summary = format!("Lokaler Chat-Verlauf konnte nicht gespeichert werden; automatischer Wiederholungsversuch folgt: {error:#}")
                .chars().take(2048).collect();
            client
                .observe_agent(
                    record.command.runner_id,
                    registration,
                    record.command.id,
                    &ObserveAgent {
                        ownership_epoch: record.command.ownership_epoch,
                        progress: AgentProgress {
                            session_id: record.command.session_id(),
                            message_id: agent_message_id(record.command.id),
                            phase: AgentPhase::Unknown,
                            summary,
                        },
                    },
                )
                .await?;
            return Err(error).context("Capturing local conversational archive");
        }
    } else if !chat {
        upload_result_bundle(client, registration, &record).await?;
    }
    if containment::ready(&record, args).await.is_err() {
        client.observe_agent(record.command.runner_id,registration,record.command.id,&ObserveAgent {ownership_epoch:record.command.ownership_epoch,progress:AgentProgress {session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),phase:AgentPhase::Unknown,summary:"Contained runtime identity/state unavailable; local result retained and stream reserved".into()}}).await?;
        return Ok(());
    }
    if !lost_session
        && !compaction::process(client, journal, &mut record, args, registration, false)
            .await
            .with_context(|| {
                format!(
                    "Checking compaction before reporting command {}",
                    record.command.id
                )
            })?
    {
        return Ok(());
    }
    let archived = if lost_session
        || conversational
        || publication::is_approved_publication(&record.command)
    {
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
        client
            .observe_agent(
                record.command.runner_id,
                registration,
                record.command.id,
                &ObserveAgent {
                    ownership_epoch: record.command.ownership_epoch,
                    progress: AgentProgress {
                        session_id: record.command.session_id(),
                        message_id: agent_message_id(record.command.id),
                        phase: AgentPhase::Finalizing,
                        summary,
                    },
                },
            )
            .await?;
        archived?;
        return Ok(());
    }
    // Excerpts are a live preview, not a prerequisite for native continuation.
    // A frozen conversational archive delivers the complete text in background.
    if !conversational && !lost_session {
        sync_excerpt(client, journal, registration, &record)
            .await
            .with_context(|| {
                format!(
                    "Reporting session excerpt for command {}",
                    record.command.id
                )
            })?;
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
    let ack =
        delivered.with_context(|| format!("Reporting result for command {}", record.command.id))?;
    if chat {
        command_control::terminal_ack(&mut record, &ack);
    }
    record.reported = true;
    crate::local_mcp::release(args, &record);
    tokio::task::block_in_place(|| journal.save(&record))?;
    // Cleanup failure must not replay the result; idle backfill retries it.
    if let Err(error) = archive::archive_decision(journal, &mut record, args).await {
        eprintln!(
            "Decision session archival deferred for {}: {error}",
            record.command.id
        );
    }
    println!("Command {} result confirmed", record.command.id);
    Ok(())
}

pub(super) async fn upload_result_bundle(
    client: &FactoryClient,
    registration: RegistrationId,
    record: &Record,
) -> Result<()> {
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
            .await
            .with_context(|| {
                format!(
                    "Uploading snapshot bundle for command {}",
                    record.command.id
                )
            })?;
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
        let id = record.command.id;
        let epoch = record.command.ownership_epoch;
        let Some(digest) =
            journal
                .excerpt_receipts
                .pending(id, epoch, excerpt.revision.0, excerpt)?
        else {
            return Ok(());
        };
        let ack = client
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
        anyhow::ensure!(
            &ack == excerpt,
            "Factory returned a different session excerpt"
        );
        journal
            .excerpt_receipts
            .confirm(id, epoch, excerpt.revision.0, digest);
    }
    Ok(())
}
