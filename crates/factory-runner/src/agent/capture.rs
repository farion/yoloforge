use super::*;

pub(super) async fn continuation_busy(
    client: &OpenCodeClient,
    command: &RunnerCommand,
) -> Result<Option<AgentProgress>> {
    let session = command.session_id();
    Ok(client.active(&session).await?.then(|| progress(command, AgentPhase::Starting,
        format!("OpenCode bearbeitet den vorherigen Auftrag in {session}. Der Folgeprompt wurde noch nicht gesendet."))))
}

pub(super) async fn refresh_session_questions(
    client: &OpenCodeClient,
    record: &mut Record,
) -> Result<usize> {
    let session = record.command.session_id();
    let mut questions = Vec::new();
    for (kind, resource) in [
        (QuestionKind::Form, "form"),
        (QuestionKind::Permission, "permission"),
    ] {
        let items = client.session_items(&session, resource).await?;
        for payload in items.as_array().context("Invalid native question list")? {
            questions.push(ExternalQuestion {
                kind,
                external_id: payload["id"]
                    .as_str()
                    .context("Question ID missing")?
                    .into(),
                payload: payload.clone(),
            });
        }
    }
    crate::questions::retain_waiting_questions(record, client, &mut questions).await?;
    let waiting = questions.len();
    record.question_snapshot = Some(questions);
    Ok(waiting)
}

/// Read-only sampling. A failed read must leave the previous durable sample untouched.

pub async fn capture(record: &mut Record, args: &Args) -> Result<()> {
    crate::containment::ready(record, args).await?;
    let execution = record.agent.as_ref().context("No agent session yet")?;
    if !execution.prompt_attempted {
        return Ok(());
    }
    let client = OpenCodeClient::from_registration(
        args.opencode_registration
            .as_ref()
            .context("No OpenCode registration")?,
    )?;
    ensure!(
        execution.endpoint == client.endpoint(),
        "OpenCode endpoint changed"
    );
    let id = record.command.session_id();
    let session = client.session(&id).await?.context("Session missing")?;
    ensure!(
        session["id"] == id
            && session["metadata"]["factory_command"] == record.command.session_root().to_string()
            && execution.matches_session_directory(&record.command, &session),
        "Session identity changed"
    );
    let (messages, older_omitted, activity) = client
        .excerpt(&id, &agent_message_id(record.command.id))
        .await?;
    if messages.is_empty() {
        return Ok(());
    }
    update_excerpt(
        &mut record.excerpt,
        SessionExcerpt {
            activity,
            session_title: session["title"]
                .as_str()
                .map(|v| {
                    v.trim()
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(512)
                        .collect()
                })
                .filter(|v: &String| !v.is_empty()),
            session_id: id,
            revision: Revision(0),
            captured_unix_ms: 0,
            older_omitted,
            messages,
        },
    )
}

pub(super) fn update_excerpt(
    previous: &mut Option<SessionExcerpt>,
    mut sample: SessionExcerpt,
) -> Result<()> {
    if let Some(old) = previous.as_ref() {
        sample.revision = old.revision;
        sample.captured_unix_ms = old.captured_unix_ms;
        if old == &sample {
            return Ok(());
        }
    }
    sample.revision = Revision(
        sample
            .revision
            .0
            .checked_add(1)
            .context("Excerpt revision exhausted")?,
    );
    sample.captured_unix_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    *previous = Some(sample);
    Ok(())
}

pub async fn pause(
    journal: &Journal,
    record: &mut Record,
    args: &Args,
) -> Result<(PauseState, String, bool)> {
    ensure!(
        record
            .agent
            .as_ref()
            .is_none_or(|a| a.runtime.is_none() || !a.prompt_attempted),
        "Contained execution requires freezer control, never native interrupt"
    );
    if record.agent.as_ref().is_none_or(|a| !a.prompt_attempted) {
        return Ok((
            PauseState::HeldBeforeExecution,
            "Held before prompt submission; no Factory execution started".into(),
            false,
        ));
    }
    let summary = "Der Session-Stopp wurde angefordert; der Runner liest den Session- und Inbox-Zustand erneut.";
    let Some(path) = args.opencode_registration.as_ref() else {
        anyhow::bail!("Die lokale OpenCode-Registrierung fehlt und der Runner kann den angeforderten Session-Stopp derzeit nicht ausführen.");
    };
    let client = OpenCodeClient::from_registration(path)?;
    ensure!(
        matches!(client.status().await, OpenCodeStatus::Ready { .. }),
        "Supported OpenCode service unavailable"
    );
    let execution = record.agent.as_ref().unwrap();
    ensure!(
        execution.endpoint == client.endpoint(),
        "OpenCode endpoint changed"
    );
    let session = client.session(&record.command.session_id()).await?;
    if session.is_none() {
        let id = record.command.session_id();
        ensure!(
            !client.active(&id).await?,
            "OpenCode-Session fehlt, aber ihre Ausführung ist noch aktiv"
        );
        if args.managed_opencode.is_some() {
            ensure!(
                !client.native_recovery_pending(&id).await?,
                "OpenCode stellt die fehlende Session noch wieder her"
            );
        }
        // The stop condition is satisfied, not a native interrupted outcome.
        // Like an interrupted session this retains the scheduling reservation
        // and never claims freezer/process-tree quiescence or replays a prompt.
        return Ok((PauseState::SessionInterrupted,
            "Die OpenCode-Session ist nicht mehr vorhanden und nicht aktiv; der Auftrag bleibt pausiert. Es wurde kein Prompt erneut gesendet.".into(), false));
    }
    ensure!(
        session
            .as_ref()
            .is_some_and(|s| s["id"] == record.command.session_id()
                && s["metadata"]["factory_command"] == record.command.session_root().to_string()
                && execution.matches_session_directory(&record.command, s)),
        "Session identity changed"
    );
    // This is a durable stream hold, not a one-shot ESC against an old turn.
    // A lost stop request or native process restart must not leave the held
    // session executing forever merely because dispatch was once attempted.
    // The caller rechecks the current control before every pass; idle/settled
    // sessions are never interrupted again, and failures remain retryable.
    if client.active(&record.command.session_id()).await? {
        if !record.agent.as_ref().unwrap().interrupt_attempted {
            record.agent.as_mut().unwrap().interrupt_attempted = true;
            tokio::task::block_in_place(|| journal.save(record))?;
        }
        client.interrupt(&record.command.session_id()).await?;
    }
    // Reconcile even after a lost interrupt response or runner restart. Never
    // infer process-tree quiescence from the native session's terminal outcome.
    let id = record.command.session_id();
    let observed = client.session(&id).await?;
    let execution = record.agent.as_ref().unwrap();
    if factory_protocol::directs::is_chat(&record.command) {
        // A stop can race a normal completion, or the prompt may never have
        // reached the message projection. The live execution and pending
        // delivery, not the last turn's outcome/model, own this decision.
        let current = observed
            .as_ref()
            .context("Chat-Session während des Stopps verschwunden")?;
        ensure!(
            current["id"] == id
                && current["metadata"]["factory_command"]
                    == record.command.session_root().to_string()
                && execution.matches_session_directory(&record.command, current),
            "Session identity changed"
        );
        if client
            .session_items(&id, "inbox")
            .await?
            .as_array()
            .context("Invalid OpenCode inbox")?
            .is_empty()
            && (args.managed_opencode.is_none() || !client.native_recovery_pending(&id).await?)
            && !client.active(&id).await?
        {
            return Ok((
                PauseState::SessionInterrupted,
                "Chat gestoppt; keine aktive Ausführung oder ausstehende Zustellung.".into(),
                true,
            ));
        }
        return Ok((PauseState::InterruptUnverified, summary.into(), true));
    }
    let spec = record
        .command
        .agent_spec
        .as_ref()
        .context("Agent specification missing")?;
    if observed.is_some_and(|s| {
        s["outcome"] == "interrupted"
            && s["id"] == id
            && s["metadata"]["factory_command"] == record.command.session_root().to_string()
            && execution.matches_session_directory(&record.command, &s)
            && s["model"]["providerID"] == spec.profile.provider_id
            && s["model"]["id"] == spec.profile.model_id
    }) && client
        .message(&id, &agent_message_id(record.command.id))
        .await?
        .is_some_and(|m| {
            validate_projected_prompt(
                &m,
                execution.input_prompt.as_deref().unwrap_or(&spec.prompt),
                spec,
            )
            .is_ok()
        })
        && !client.active(&id).await?
        && client
            .session_items(&id, "inbox")
            .await?
            .as_array()
            .is_some_and(|items| items.is_empty())
    {
        return Ok((
            PauseState::SessionInterrupted,
            "Die Session wurde unterbrochen; der Arbeitsbereich bleibt bis zur ausdrücklichen Fortsetzung gesperrt.".into(),
            true,
        ));
    }
    Ok((PauseState::InterruptUnverified, summary.into(), true))
}
