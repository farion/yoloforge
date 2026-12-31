use super::*;

pub(super) struct ObservedTurn {
    pub(super) command: RunnerCommand,
    pub(super) execution: Execution,
    pub(super) session: serde_json::Value,
    pub(super) session_id: String,
    pub(super) message_id: String,
    pub(super) permissions: Option<serde_json::Value>,
    pub(super) initial_cancelled: bool,
}

impl ObservedTurn {
    pub(super) async fn reconcile(
        self,
        client: &OpenCodeClient,
        journal: &Journal,
        record: &mut Record,
        args: &Args,
        factory: Option<(&FactoryClient, RegistrationId)>,
        admission: Option<&PromptAdmission>,
    ) -> Result<AgentProgress> {
        let Self {
            command,
            execution,
            session,
            session_id,
            message_id,
            permissions,
            initial_cancelled,
        } = self;
        let spec = command
            .agent_spec
            .as_ref()
            .context("Agent specification missing")?;
        let interactive_admission = reconciles_prompt_admission(&command);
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
            validate_projected_prompt(
                message,
                execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                spec,
            )?;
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
                queued_created = pending
                    .pointer("/time/created")
                    .and_then(serde_json::Value::as_f64);
                ensure!(
                    pending["payload"]["text"]
                        == execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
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
                        || pending["payload"]["metadata"]["factory_files"]
                            == files_digest(&spec.files),
                    "Inbox file prompt differs"
                );
            }
            false
        };
        let cancelling = tokio::task::block_in_place(|| {
            journal.failed_inbox_cancellation_requested(command.id)
        })?;
        if cancelling
            || execution.queued_prompt.is_none()
                && prompt_queued
                && failed_prompt_outcome(&session, queued_created, false)
                && !client.active(&session_id).await?
        {
            // Persist the cancellation outbox before touching native state. A crash
            // after DELETE must still finish this same command, never replay it.
            if !cancelling {
                tokio::task::block_in_place(|| {
                    journal.request_failed_inbox_cancellation(command.id)
                })?;
            }
            client.cancel_inbox_prompt(&session_id, &message_id).await?;
            let inbox = client.session_items(&session_id, "inbox").await?;
            let delivered = client.message(&session_id, &message_id).await?;
            let queued = inbox
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["id"] == message_id);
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
                deliver_selection(factory, registration, &command, client, &session_id).await;
                if !process_steering(factory, registration, record, client, &session_id).await {
                    return Ok(progress(&command,AgentPhase::Running,
                    "Queue-Aktionen werden mit Factory und OpenCode abgeglichen; automatisches Starten wartet auf die Serverantwort"));
                }
                if let Some(next) = poll_followup(factory, registration, record, false).await? {
                    let after = record
                        .agent
                        .as_ref()
                        .and_then(|e| e.queued_prompt)
                        .map_or(0, |(sequence, _)| sequence);
                    let deliveries = factory
                        .poll_prompt_delivery(
                            command.runner_id,
                            registration,
                            command.id,
                            &PromptDeliveryPoll {
                                ownership_epoch: command.ownership_epoch,
                                after,
                                observations: vec![],
                            },
                        )
                        .await?;
                    if deliveries.iter().any(|s| {
                        s.sequence == next.sequence && s.requested == PromptDelivery::Cancel
                    }) {
                        // A withdrawal accepted before native admission must not
                        // submit the input merely to delete it afterwards. Persist
                        // the cursor first; reconciliation still checks for a native
                        // item left behind by a previously lost admission receipt.
                        record.agent.as_mut().unwrap().queued_prompt =
                            Some((next.sequence, next.input.request_id));
                        record_idle_observation(journal, record, false)?;
                        tokio::task::block_in_place(|| journal.save(record))?;
                        process_steering(factory, registration, record, client, &session_id).await;
                        return Ok(progress(
                            &command,
                            AgentPhase::Running,
                            "Withdrawing the waiting prompt without resubmission",
                        ));
                    }
                    let current = tokio::task::block_in_place(|| {
                        crate::publication::execution_workspace(journal, record, args, false)
                    })?;
                    ensure!(
                        current == execution.workspace,
                        "Workspace identity changed before queued prompt"
                    );
                    if !next.input.files.is_empty() {
                        record
                            .agent
                            .as_mut()
                            .unwrap()
                            .input_batches
                            .entry(files_digest(&next.input.files))
                            .or_insert_with(|| next.input.files.clone());
                        record.agent.as_mut().unwrap().inputs_cleaned = false;
                        tokio::task::block_in_place(|| journal.save(record))?;
                    }
                    let prepared = match tokio::task::block_in_place(|| {
                        crate::input_files::restore_for_command(
                            journal,
                            std::path::Path::new(&current.path),
                            &command,
                        )?;
                        crate::input_files::prepare_for_command(
                            std::path::Path::new(&current.path),
                            &command,
                            &next.input.prompt,
                            &next.input.files,
                        )
                    }) {
                        Ok(prompt) => prompt,
                        Err(error) => {
                            eprintln!(
                                "Queued input preparation for {} failed: {error:#}",
                                command.id
                            );
                            return Ok(progress(&command, AgentPhase::Unknown,
                            "Runner-Anhänge nicht verfügbar. Freien Speicher und Zugriffsrechte prüfen; Factory versucht die Bereitstellung erneut. Veränderte Kopien müssen vor einem Neustart gesichert werden."));
                        }
                    };
                    let prompt = record
                        .agent
                        .as_ref()
                        .unwrap()
                        .queued_input_prompt
                        .as_ref()
                        .filter(|(request, _)| *request == next.input.request_id)
                        .map(|(_, text)| text.clone())
                        .unwrap_or(prepared);
                    record.agent.as_mut().unwrap().queued_input_prompt =
                        Some((next.input.request_id, prompt.clone()));
                    tokio::task::block_in_place(|| journal.save(record))?;
                    record.agent.as_mut().unwrap().recovery =
                        Some(factory_protocol::AgentRecoveryAction::DeliverFollowup);
                    if let Err(error) = deliver_followup(client, &session_id, &next, &prompt).await
                    {
                        record_idle_observation(journal, record, false)?;
                        return Ok(progress(
                            &command,
                            AgentPhase::Running,
                            format!("OpenCode-Zwischenprompt wird erneut zugestellt: {error:#}"),
                        ));
                    }
                    record.agent.as_mut().unwrap().recovery = None;
                    record.agent.as_mut().unwrap().queued_prompt =
                        Some((next.sequence, next.input.request_id));
                    record_idle_observation(journal, record, false)?;
                    tokio::task::block_in_place(|| journal.save(record))?;
                    process_steering(factory, registration, record, client, &session_id).await;
                    return Ok(progress(
                        &command,
                        AgentPhase::Running,
                        "Follow-up admitted to the OpenCode queue",
                    ));
                }
            }
        }
        if execution.queued_prompt.is_some() {
            record.agent.as_mut().unwrap().recovery =
                Some(factory_protocol::AgentRecoveryAction::DeliverFollowup);
            match resume_followups(client, &session_id, waiting).await {
                Ok(true) => {
                    record.agent.as_mut().unwrap().recovery = None;
                    record_idle_observation(journal, record, false)?;
                    let summary = if waiting > 0 {
                        format!(
                        "Zwischenprompt wartet auf {waiting} offene OpenCode-Fragen/Berechtigungen"
                    )
                    } else {
                        "Zwischenprompt wird automatisch in derselben OpenCode-Session fortgesetzt"
                            .into()
                    };
                    return Ok(progress(&command, AgentPhase::Running, summary));
                }
                Ok(false) => record.agent.as_mut().unwrap().recovery = None,
                Err(error) => {
                    record_idle_observation(journal, record, false)?;
                    return Ok(progress(
                        &command,
                        AgentPhase::Running,
                        format!("OpenCode-Zwischenprompt wird erneut zugestellt: {error:#}"),
                    ));
                }
            }
        }
        if queues_followups(&command) && prompt_queued {
            if tokio::task::block_in_place(|| journal.initial_prompt_cancelled(command.id))? {
                client.cancel_inbox_prompt(&session_id, &message_id).await?;
                return Ok(progress(
                    &command,
                    AgentPhase::Running,
                    "Cancelled prompt removed; queued prompts retained",
                ));
            }
            client
                .resume_interactive_inbox(&session_id, waiting, |id| id == message_id)
                .await?;
            record_idle_observation(journal, record, false)?;
            return Ok(progress(
                &command,
                if waiting > 0 {
                    AgentPhase::WaitingInput
                } else {
                    AgentPhase::Starting
                },
                factory_protocol::directs::PROMPT_QUEUED_WAIT,
            ));
        }
        // Native recovery owns already delivered turns for EVERY role. An idle
        // projection while its durable claim is retained is not a stopped command
        // and must not trigger Factory's legacy implementation-continuation path.
        // Contained/external servers do not expose this managed-host contract.
        if args.managed_opencode.is_some()
            && execution.runtime.is_none()
            && admitted
            && client.native_recovery_pending(&session_id).await?
        {
            record_idle_observation(journal, record, false)?;
            return Ok(progress(
                &command,
                if waiting > 0 {
                    AgentPhase::WaitingInput
                } else {
                    AgentPhase::Finalizing
                },
                if waiting > 0 {
                    "OpenCode wartet auf offene Fragen/Berechtigungen"
                } else {
                    "OpenCode bindet den unterbrochenen Auftrag nativ wieder an; kein erneutes Senden"
                },
            ));
        }
        // A provider/configuration failure can terminate before an assistant
        // message exists. Old native forms must not keep that failed turn in
        // WaitingInput forever. Bind the terminal receipt to this delivered prompt,
        // never to an older run or a follow-up still waiting in the inbox.
        if admitted
            && execution.queued_prompt.is_none()
            && failed_prompt_outcome(&session, prompt_created, prompt_queued)
            && !client.active(&session_id).await?
        {
            let messages = client
                .session_items(&session_id, "message?type=assistant&order=desc&limit=1")
                .await?;
            let last = messages
                .as_array()
                .and_then(|items| items.first())
                .filter(|message| {
                    message
                        .pointer("/time/created")
                        .and_then(serde_json::Value::as_f64)
                        .zip(prompt_created)
                        .is_some_and(|(reply, prompt)| reply >= prompt)
                });
            let summary =
                prompt_permissions::failure_summary(client, &command, last, prompt_created).await?;
            record_idle_observation(journal, record, false)?;
            return Ok(progress(&command, AgentPhase::Failed, summary));
        }
        if waiting > 0 {
            record_idle_observation(journal, record, false)?;
            if interactive_admission && !admitted {
                return Ok(progress(
                    &command,
                    AgentPhase::Starting,
                    factory_protocol::directs::PROMPT_HISTORY_WAIT,
                ));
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
                return Ok(progress(
                    &command,
                    AgentPhase::Starting,
                    factory_protocol::directs::PROMPT_HISTORY_WAIT,
                ));
            }
            return Ok(progress(
                &command,
                AgentPhase::Running,
                "OpenCode execution active",
            ));
        }
        if prompt_queued {
            record_idle_observation(journal, record, false)?;
            return Ok(progress(
                &command,
                AgentPhase::Starting,
                factory_protocol::directs::PROMPT_QUEUED_WAIT,
            ));
        }
        if !admitted && restartable_controller(spec) {
            record.agent.as_mut().unwrap().recovery =
                Some(factory_protocol::AgentRecoveryAction::WaitForPromptReceipt);
            ensure!(
                session.get("permissions") == permissions.as_ref(),
                "Automatic controller recovery requires native tool-denied permissions"
            );
            if record_idle_observation(journal, record, true)? {
                record_idle_observation(journal, record, false)?;
                // Repeat only the immutable, tool-denied review with its SAME
                // message ID. A lost reply is reconciled on the next step.
                record.agent.as_mut().unwrap().recovery =
                    Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
                send_current_prompt(
                    client,
                    journal,
                    &command,
                    execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                    factory,
                    admission,
                )
                .await?;
                record.agent.as_mut().unwrap().recovery = None;
                return Ok(progress(
                    &command,
                    AgentPhase::Starting,
                    "Controller-Prompt erneut bereitgestellt",
                ));
            }
            return Ok(progress(
                &command,
                AgentPhase::Unknown,
                "Controller-Prompt fehlt in der inaktiven Session; automatische Wiederherstellung",
            ));
        }
        if !admitted && interactive_admission {
            // A persisted HTTP attempt is not native admission. In particular a
            // continuation has older history, so pristine-worker recovery cannot
            // recover it. Reconcile again immediately before retrying the SAME ID.
            record.agent.as_mut().unwrap().recovery =
                Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
            let restored = if let Some(admission) = admission {
                admission
                    .staging
                    .store(true, std::sync::atomic::Ordering::SeqCst);
                client
                    .reconcile_staged_prompt(
                        &session_id,
                        &message_id,
                        execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                        &spec.images,
                        &spec.files,
                        true,
                    )
                    .await
            } else {
                client
                    .reconcile_materialized_prompt(
                        &session_id,
                        &message_id,
                        execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                        &spec.images,
                        &spec.files,
                    )
                    .await
            };
            if admission.is_some()
                && tokio::task::block_in_place(|| journal.initial_prompt_cancelled(command.id))?
            {
                client.cancel_inbox_prompt(&session_id, &message_id).await?;
                return Ok(progress(
                    &command,
                    AgentPhase::Running,
                    "Cancelled prompt removed; queued prompts retained",
                ));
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
            record.agent.as_mut().unwrap().recovery =
                Some(factory_protocol::AgentRecoveryAction::WaitForPromptReceipt);
            if pristine_worker(spec, &execution, &session)
                && client
                    .session_items(&session_id, "message?limit=1")
                    .await?
                    .as_array()
                    .unwrap()
                    .is_empty()
                && client
                    .session_items(&session_id, "inbox")
                    .await?
                    .as_array()
                    .unwrap()
                    .is_empty()
                && client.session_log_is_empty(&session_id).await?
            {
                if record_idle_observation(journal, record, true)? {
                    record_idle_observation(journal, record, false)?;
                    // Creation at sequence zero is allowed; later durable events
                    // exclude this initial-delivery recovery.
                    // Keep both the session and immutable message ID; never reset attempt flags.
                    record.agent.as_mut().unwrap().recovery =
                        Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
                    send_current_prompt(
                        client,
                        journal,
                        &command,
                        execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                        factory,
                        admission,
                    )
                    .await?;
                    record.agent.as_mut().unwrap().recovery = None;
                    return Ok(progress(
                        &command,
                        AgentPhase::Starting,
                        "Initialer Prompt in leerer OpenCode-Session erneut bereitgestellt",
                    ));
                }
                return Ok(progress(
                    &command,
                    AgentPhase::Starting,
                    "Initialer Prompt fehlt; automatische Zustellung nach kurzer Wartefrist",
                ));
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
            if inbox.as_array().unwrap().iter().any(|item| {
                item["id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("msg_factory_queue_"))
            }) {
                return Ok(progress(
                    &command,
                    AgentPhase::Running,
                    "Follow-up queued in OpenCode",
                ));
            }
            let latest = client
                .message(&session_id, &id)
                .await?
                .context("Queued prompt no longer in OpenCode inbox or history")?;
            Some(
                latest
                    .pointer("/time/created")
                    .and_then(|v| v.as_f64())
                    .context("Queued prompt time missing")?,
            )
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
                return Ok(progress(
                    &command,
                    AgentPhase::Running,
                    "OpenCode execution active",
                ));
            }
            client
                .session(&session_id)
                .await?
                .context("OpenCode session missing after queued prompt")?
        } else {
            session
        };
        let last = messages.as_array().unwrap().first();
        let current_reply = (spec.continuation.is_none() && execution.queued_prompt.is_none())
            || last.is_some_and(|m| {
                m["id"].as_str() != execution.previous_assistant.as_deref()
                    && m.pointer("/time/created")
                        .and_then(|v| v.as_f64())
                        .zip(prompt_created)
                        .is_some_and(|(reply, prompt)| reply >= prompt)
            });
        if current_reply && session["outcome"] == "failed" {
            if client.active(&session_id).await? {
                return Ok(progress(
                    &command,
                    AgentPhase::Running,
                    "OpenCode execution active",
                ));
            }
            let summary =
                prompt_permissions::failure_summary(client, &command, last, prompt_created).await?;
            return Ok(progress(&command, AgentPhase::Failed, summary));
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
                if !final_response_follows_form(
                    last,
                    &summary,
                    crate::questions::last_form_reply_boundary(record),
                ) {
                    return settle_inactive(journal, record, client, &command).await;
                }
                // Session and message reads are not atomic. A turn can resume
                // between the first active read and this terminal response.
                if client.active(&session_id).await? {
                    return Ok(progress(
                        &command,
                        AgentPhase::Running,
                        "OpenCode execution active",
                    ));
                }
                if let Some(progress) = super::completion::continue_without_handoff(
                    client,
                    journal,
                    record,
                    prompt_created,
                    last,
                    &session,
                )
                .await?
                {
                    return Ok(progress);
                }
                if let Some(progress) = super::completion::continue_without_turn_signal(
                    client,
                    &command,
                    prompt_created,
                    last,
                )
                .await?
                {
                    return Ok(progress);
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
}
