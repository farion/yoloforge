use super::*;

#[cfg(test)]
#[path = "../../tests/unit/agent/selection_tests.rs"]
mod selection_tests;

pub(super) async fn deliver_selection(
    factory: &FactoryClient,
    registration: RegistrationId,
    command: &RunnerCommand,
    client: &OpenCodeClient,
    session: &str,
) {
    let delivery: Result<()> = async {
        let mut poll = factory_protocol::directs::SessionSelectionPoll {
            ownership_epoch: command.ownership_epoch,
            settled: None,
        };
        let update = match factory
            .poll_session_selection(command.runner_id, registration, command.id, &poll)
            .await
        {
            // Older Factories do not advertise or accept live selection.
            Err(factory_protocol::client::ClientError::Http { status, .. })
                if status.as_u16() == 404 =>
            {
                return Ok(())
            }
            result => result?,
        };
        let Some(update) = update else { return Ok(()) };
        client
            .set_session_model_variant(
                session,
                &update.model.access_id,
                &update.model.model_id,
                update.reasoning_variant.as_deref(),
            )
            .await?;
        poll.settled = Some(update.request_id);
        factory
            .poll_session_selection(command.runner_id, registration, command.id, &poll)
            .await?;
        Ok(())
    }
    .await;
    if let Err(error) = delivery {
        eprintln!(
            "Session selection delivery for {} will retry: {error:#}",
            command.id
        );
    }
}

pub(super) fn queues_followups(command: &RunnerCommand) -> bool {
    implementer_needs_review_snapshot(command)
        || command.agent_spec.as_ref().is_some_and(|spec| {
            spec.manual_turn
                || spec.discussion
                || factory_protocol::directs::is_manual_role(&spec.role)
        })
}

pub(super) async fn poll_followup(
    factory: &FactoryClient,
    registration: RegistrationId,
    record: &Record,
    seal: bool,
) -> Result<Option<QueuedSessionPrompt>> {
    let command = &record.command;
    if !queues_followups(command) {
        return Ok(None);
    }
    Ok(factory
        .poll_session_prompt_queue(
            command.runner_id,
            registration,
            command.id,
            &SessionPromptQueuePoll {
                ownership_epoch: command.ownership_epoch,
                after: record
                    .agent
                    .as_ref()
                    .and_then(|e| e.queued_prompt)
                    .map_or(0, |(sequence, _)| sequence),
                seal,
            },
        )
        .await?)
}

pub(crate) async fn seal_followups(
    factory: &FactoryClient,
    registration: RegistrationId,
    record: &Record,
) -> Result<bool> {
    Ok(poll_followup(factory, registration, record, true)
        .await?
        .is_none())
}

pub(super) async fn deliver_followup(
    client: &OpenCodeClient,
    session: &str,
    next: &QueuedSessionPrompt,
    prompt: &str,
) -> Result<()> {
    let input = &next.input;
    let id = queued_prompt_message_id(input.request_id);
    // A receipt may have been lost after OpenCode took custody of the prompt.
    // Reconcile both native projections before retrying the same message ID.
    let inbox = client.session_items(session, "inbox").await?;
    let pending = inbox
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id);
    let message = if pending.is_none() {
        client.message(session, &id).await?
    } else {
        None
    };
    let payload = if let Some(item) = pending {
        ensure!(
            item["type"] == "user" && matches!(item["delivery"].as_str(), Some("queue" | "steer")),
            "OpenCode inbox delivery differs"
        );
        Some(&item["payload"])
    } else if let Some(message) = &message {
        ensure!(message["type"] == "user", "OpenCode message type differs");
        Some(message)
    } else {
        None
    };
    if let Some(payload) = payload {
        ensure!(
            (payload["text"] == prompt || payload["text"] == input.prompt)
                && (input.images.is_empty()
                    || payload["metadata"]["factory_images"] == image_digest(&input.images))
                && (input.files.is_empty()
                    || payload["metadata"]["factory_files"] == files_digest(&input.files)),
            "Queued OpenCode prompt differs"
        );
    } else {
        // A normal follow-up starts after the current turn, not between its model calls.
        client
            .prompt_with_materialized_files(session, &id, prompt, &input.images, &input.files, true)
            .await?;
    }
    Ok(())
}

pub(super) async fn steer_followup(
    client: &OpenCodeClient,
    session: &str,
    request: RequestId,
) -> Result<()> {
    let id = queued_prompt_message_id(request);
    let inbox = client.session_items(session, "inbox").await?;
    if let Some(item) = inbox
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
    {
        ensure!(
            item["type"] == "user",
            "OpenCode inbox item is not a user prompt"
        );
        if item["delivery"] == "steer" {
            return Ok(()); // A previous PATCH succeeded but its receipt was lost.
        }
        ensure!(
            item["delivery"] == "queue",
            "OpenCode inbox delivery differs"
        );
        // Native steering wakes execution and is consumed at the next model
        // boundary. Never hard-interrupt the model or an in-flight tool here.
        if client.steer_inbox_prompt(session, &id).await? {
            return Ok(());
        }
    }
    // The queued item can be delivered normally just before the PATCH.
    ensure!(
        client
            .message(session, &id)
            .await?
            .is_some_and(|item| item["type"] == "user"),
        "OpenCode steering not confirmed; the original prompt remains queued"
    );
    Ok(())
}

pub(super) async fn resume_followups(
    client: &OpenCodeClient,
    session: &str,
    waiting: usize,
) -> Result<bool> {
    client
        .resume_interactive_inbox(session, waiting, |id| id.starts_with("msg_factory_queue_"))
        .await
}

pub(super) async fn process_steering(
    factory: &FactoryClient,
    registration: RegistrationId,
    record: &Record,
    client: &OpenCodeClient,
    session: &str,
) -> bool {
    let Some((after, _)) = record.agent.as_ref().and_then(|e| e.queued_prompt) else {
        return true;
    };
    let command = &record.command;
    let delivery: Result<bool> = async {
        let poll = PromptDeliveryPoll { ownership_epoch: command.ownership_epoch, after, observations: Vec::new() };
        let states = factory.poll_prompt_delivery(command.runner_id,registration,command.id,&poll).await?;
        let mut observations=Vec::new();
        for mut state in states.iter().filter(|s|s.sequence<=after && !matches!(s.actual.as_str(),"delivered"|"cancelled")).cloned() {
            let result: Result<()> = async {
                if state.interrupt_dispatched && state.pending || state.actual=="interrupting" {
                    // This durable dispatch marker precedes the native POST.
                    // Never repeat a hard interruption after a process/receipt
                    // loss: the resumed work might already be a different step.
                    state.pending=false;
                    state.error=Some("Interruption dispatch stopped before its final state read; steering input is retained. Choose interrupt again if needed.".into());
                    reconcile_prompt_delivery(client,session,&mut state).await?;
                } else if should_dispatch_prompt_interrupt(&state) {
                    state.error=None;
                    state.requested=PromptDelivery::Steer;
                    let result=reconcile_prompt_delivery(client,session,&mut state).await;
                    state.requested=PromptDelivery::Interrupt;
                    result?;
                    if state.actual=="steer" && client.active(session).await? {
                        state.actual="interrupting".into();
                        state.pending=true;
                        state.interrupt_dispatched=true;
                        let confirmed=factory.poll_prompt_delivery(command.runner_id,registration,command.id,
                            &PromptDeliveryPoll { observations:vec![state.clone()],..poll.clone() }).await?;
                        ensure!(confirmed.iter().any(|s|s.operation_id==state.operation_id && s.actual=="interrupting"),
                            "Interruption dispatch ownership changed");
                        let inbox=client.session_items(session,"inbox").await?;
                        let id=queued_prompt_message_id(state.prompt_request_id);
                        let interruption=if inbox.as_array().unwrap().iter().any(|m|m["id"]==id) {
                            client.interrupt_and_resume(session).await
                        }else {Ok(false)};
                        state.pending=false;
                        state.actual="steer".into();
                        state.error=interruption.err().map(|error|format!("Native interruption failed: {error:#}. Steering input is retained."));
                        reconcile_prompt_delivery(client,session,&mut state).await?;
                    }
                } else {
                    if state.pending { state.error=None; }
                    reconcile_prompt_delivery(client,session,&mut state).await?;
                }
                Ok(())
            }.await;
            match result {
                Ok(())=>{},
                Err(error)=>{
                    state.error=Some(format!("{error:#}"));
                    state.pending=state.actual!="interrupting";
                },
            }
            observations.push(state);
        }
        let latest=if !observations.is_empty() {
            factory.poll_prompt_delivery(command.runner_id,registration,command.id,
                &PromptDeliveryPoll { observations,..poll }).await?
        }else{states};
        Ok(prompt_delivery_allows_wake(&latest,after))
    }.await;
    let can_wake = match delivery {
        Ok(can_wake) => can_wake,
        Err(error) => {
            eprintln!(
                "Prompt delivery reconciliation for {}: {error:#}",
                command.id
            );
            false
        }
    };
    let poll = |settled| async move {
        factory
            .poll_session_prompt_steering(
                command.runner_id,
                registration,
                command.id,
                &SessionPromptSteeringPoll {
                    ownership_epoch: command.ownership_epoch,
                    after,
                    settled,
                },
            )
            .await
    };
    let result: Result<()> = async {
        let Some(request) = poll(None).await? else {
            return Ok(());
        };
        steer_followup(client, session, request).await?;
        poll(Some(request)).await?;
        Ok(())
    }
    .await;
    if let Err(error) = result {
        // A failed promotion must not stop normal queue delivery or the current turn.
        eprintln!(
            "Prompt steering for {} will be retried while running: {error:#}",
            command.id
        );
    }
    can_wake
}

pub(super) fn should_dispatch_prompt_interrupt(state: &PromptDeliveryState) -> bool {
    state.pending
        && state.requested == PromptDelivery::Interrupt
        && !state.interrupt_dispatched
        && state.actual != "interrupting"
}

pub(super) fn prompt_delivery_allows_wake(states: &[PromptDeliveryState], after: u64) -> bool {
    !states.iter().any(|s| {
        s.sequence <= after
            && s.requested == PromptDelivery::Cancel
            && !matches!(s.actual.as_str(), "delivered" | "cancelled")
    })
}

pub(super) async fn reconcile_prompt_delivery(
    client: &OpenCodeClient,
    session: &str,
    state: &mut PromptDeliveryState,
) -> Result<()> {
    let id = queued_prompt_message_id(state.prompt_request_id);
    let inbox = client.session_items(session, "inbox").await?;
    let item = inbox
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id);
    let mut applied = !state.pending;
    if let Some(item) = item {
        ensure!(
            item["type"] == "user",
            "Native inbox item is not a user prompt"
        );
        let actual = item["delivery"]
            .as_str()
            .context("Native inbox delivery missing")?;
        ensure!(
            matches!(actual, "queue" | "steer"),
            "Unexpected native inbox delivery"
        );
        state.actual = actual.into();
        if state.pending {
            if state.requested == PromptDelivery::Cancel {
                client.cancel_inbox_prompt(session, &id).await?;
            } else {
                if actual != state.requested.native() {
                    applied = client
                        .set_inbox_prompt_delivery(session, &id, state.requested.native())
                        .await?;
                } else {
                    applied = true;
                }
            }
        }
    }
    // Both PATCH and DELETE can race native consumption. History wins and is
    // never deleted. No absence path is allowed to re-submit this prompt.
    let inbox = client.session_items(session, "inbox").await?;
    if let Some(item) = inbox
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
    {
        state.actual = item["delivery"]
            .as_str()
            .context("Native delivery missing")?
            .into();
        state.pending &=
            state.requested == PromptDelivery::Cancel || state.actual != state.requested.native();
    } else if client
        .message(session, &id)
        .await?
        .is_some_and(|m| m["type"] == "user")
    {
        state.actual = "delivered".into();
        state.pending = false;
        if state.requested == PromptDelivery::Cancel {
            state.error = Some("Prompt already delivered; withdrawal was not applied".into());
        } else if !applied && state.operation_id != state.prompt_request_id {
            state.error = Some(
                "Prompt is already delivered; its delivery mode can no longer be changed".into(),
            );
        }
    } else if state.requested == PromptDelivery::Cancel {
        state.actual = "cancelled".into();
        state.pending = false;
        state.error = None;
    } else {
        anyhow::bail!("Native inbox item and message are missing; retrying the state read without resubmission");
    }
    Ok(())
}
