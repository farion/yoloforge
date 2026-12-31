use super::*;

pub(super) fn orchestrator_result(messages: &[serde_json::Value], success: bool) -> String {
    if success {
        messages
            .iter()
            .rev()
            .find_map(assistant_text)
            .unwrap_or_else(|| "Orchestrator returned no answer".into())
    } else {
        messages
            .iter()
            .rev()
            .find_map(|message| {
                message
                    .pointer("/error/message")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "Factory-Orchestrator: OpenCode-Ausführung fehlgeschlagen.".into())
    }
}

pub(super) async fn orchestrator_turn(
    client: &OpenCodeClient,
    session: &str,
    message: &str,
) -> Result<factory_opencode::InteractiveTurn> {
    // Admission transfers custody to the durable inbox; it does not guarantee
    // execution. Recover idle accepted input just like the other Factory roles.
    // The shared helper preserves its ID and checks activity and native questions
    // before waking it; delivered prompts are never submitted again.
    client
        .resume_interactive_inbox(session, 0, |id| id == message)
        .await?;
    client.observe_interactive_turn(session, message).await
}

pub(super) async fn run_orchestrator(
    store: &Store,
    client: &OpenCodeClient,
    execution: &Execution,
    api: &str,
    claude: Option<&Path>,
    gateway: &factoryd::model_gateway::Gateway,
    config_directory: &Path,
) -> Result<()> {
    let command = &execution.command;
    if matches!(
        command.state,
        CommandState::Succeeded | CommandState::Failed
    ) {
        return archive_execution(store, client, execution, true, None).await;
    }
    if !store
        .factory_agent_start_permitted(command.id)
        .map_err(store_error)?
    {
        return Ok(());
    }
    let path = execution
        .directory
        .to_str()
        .context("Factory control path encoding")?;
    if command.state == CommandState::Pending {
        store
            .factory_merger_started(command.id, path)
            .map_err(store_error)?;
    }
    configure_orchestrator(store, execution, api, claude, config_directory)?;
    let agent = command
        .agent_spec
        .as_ref()
        .context("Orchestrator agent missing")?;
    if factory_opencode::native_access::integration(&agent.profile.provider_id).is_some() {
        gateway
            .prepare_native_merger(store.clone(), &agent.profile.provider_id, path)
            .await?;
    }
    if agent.profile.provider_id == factory_protocol::models::CLAUDE_AGENT_ACCESS {
        connect_claude_agent(client, path, &agent.profile.model_id, command.id).await?;
    }
    let session = command.session_id();
    let message = agent_message_id(command.id);
    if let Some(native) = client.session(&session).await? {
        ensure!(
            native["metadata"]["factory_command"] == command.id.to_string(),
            "Orchestrator native session identity differs"
        );
    } else {
        ensure!(
            !execution.prompt_admitted && !execution.prompt_attempted,
            "Factory-Orchestrator: bestehende OpenCode-Session nicht erreichbar"
        );
        client
            .create_session(
                &session,
                path,
                &command.id.to_string(),
                &agent.profile.provider_id,
                &agent.profile.model_id,
                Some(serde_json::json!([
                    {"action":"*","resource":"*","effect":"deny"},
                    {"action":"factory_list_runners","resource":"*","effect":"allow"}
                ])),
                false,
            )
            .await?;
    }
    let projected = client.message(&session, &message).await?;
    let inbox = client.session_items(&session, "inbox").await?;
    let queued = inbox
        .as_array()
        .context("Invalid Orchestrator inbox")?
        .iter()
        .find(|item| item["id"] == message);
    if let Some(value) = projected
        .as_ref()
        .or_else(|| queued.map(|item| &item["payload"]))
    {
        validate_input(value, &agent.prompt, &[], &[])?;
        if !execution.prompt_admitted {
            store
                .factory_merger_receipt(command.id, true, execution.archive_cursor.as_deref(), None)
                .map_err(store_error)?;
        }
    } else {
        ensure!(
            !execution.prompt_admitted,
            "Factory-Orchestrator: bestätigte Nachricht fehlt in OpenCode"
        );
        store
            .factory_merger_prompt_attempt(command.id)
            .map_err(store_error)?;
        let admitted =
            deliver_missing_input(client, &session, &message, &agent.prompt, false, &[], &[])
                .await?;
        store
            .factory_merger_receipt(
                command.id,
                admitted,
                execution.archive_cursor.as_deref(),
                (!admitted).then_some("prompt_unconfirmed"),
            )
            .map_err(store_error)?;
        return Ok(());
    }
    use factory_opencode::InteractiveTurn;
    let turn = orchestrator_turn(client, &session, &message).await?;
    if turn == InteractiveTurn::Stopped && !execution.settlement_ready {
        archive_execution(store, client, execution, false, Some("execution_idle")).await?;
        store
            .factory_merger_progress(
                command.id,
                AgentPhase::Finalizing,
                "Factory-Orchestrator gleicht das OpenCode-Ergebnis ab.",
            )
            .map_err(store_error)?;
        return Ok(());
    }
    if !turn.terminal(execution.settlement_ready) {
        archive_execution(store, client, execution, false, None).await?;
        store
            .factory_merger_progress(
                command.id,
                AgentPhase::Running,
                "Factory-Orchestrator wertet den Auftrag aus.",
            )
            .map_err(store_error)?;
        return Ok(());
    }
    let success = turn == InteractiveTurn::Succeeded;
    let messages = client.live_archive_page(&session).await?;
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
                    summary: orchestrator_result(&messages, success),
                },
            },
            None,
        )
        .map_err(store_error)?;
    Ok(())
}
