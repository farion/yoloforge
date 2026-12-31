use super::*;

pub(super) fn evaluate(
    tx: &Transaction<'_>,
    p: &SchedulerPolicy,
    t: &mut Ticket,
    _seed: Option<&CheckpointImport>,
    available: Vec<RunnerCommand>,
    title_only: bool,
) -> Result<Route> {
    let note = |tx: &Transaction<'_>, t: &mut Ticket, text: &str| {
        if title_only {
            Ok(())
        } else {
            note(tx, t, text)
        }
    };
    let project = super::super::relational::load_project(tx, t.project_id)?;
    let pins = super::super::models::ticket(tx, t.id)?;
    let mut implementer_profile = project.profile.clone();
    if let Some(model) = pins
        .as_ref()
        .and_then(|m| m.implementer.as_ref())
        .filter(|_| !title_only)
    {
        match super::super::models::require_available(tx, model) {
            Err(StoreError::Invalid(reason)) => {
                if !title_only {
                    t.status = TicketState::ModelProblem;
                }
                note(tx, t, reason)?;
                return Ok(Route::Pending);
            }
            result => result?,
        }
        super::super::models::apply(&mut implementer_profile, model);
    }
    let title_model = if title_only && pins.as_ref().is_none_or(|m| m.orchestrator.is_none()) {
        super::super::models::role_selection(tx, t.project_id, "orchestrator")?
    } else {
        None
    };
    let orchestrator = pins
        .as_ref()
        .and_then(|m| m.orchestrator.as_ref())
        .or(title_model.as_ref());
    if let Some(model) = orchestrator {
        match super::super::models::require_available(tx, model) {
            Err(StoreError::Invalid(reason)) => {
                if !title_only {
                    t.status = TicketState::ModelProblem;
                }
                note(tx, t, reason)?;
                return Ok(Route::Pending);
            }
            result => result?,
        }
    }
    let mut catalog = Vec::new();
    let mut offered = Vec::new();
    let local_only = !title_only && super::super::models::ticket_requires_local(tx, t)?;
    for c in available.iter().filter(|c| !cannot_continue(c)).take(16) {
        if c.agent_spec
            .as_ref()
            .is_none_or(|a| a.profile != implementer_profile)
        {
            continue;
        }
        let owner = super::super::work::stream(tx, c.stream_id)?;
        if local_only && !super::super::models::claude_ticket_ready(tx, t, owner.runner_id)? {
            continue;
        }
        if super::super::manual_sessions::held(tx, owner.id)?
            || super::super::validation::awaiting(tx, owner.id)?
        {
            continue;
        }
        if super::super::sessions::closed(tx, c.session_root())?
            || super::super::termination::load(tx, c.id)?.is_some()
        {
            continue;
        }
        let summary = c
            .agent_progress
            .as_ref()
            .map(|a| a.summary.as_str())
            .or(match &c.result {
                Some(CommandOutput::Agent { agent }) => Some(agent.summary.as_str()),
                _ => None,
            })
            .unwrap_or("");
        catalog.push(serde_json::json!({"session_id":c.session_root(),"state":c.state,"goal":clip(&owner.goal,180),"summary":clip(summary,300)}));
        if serde_json::to_vec(&catalog)?.len() > 6000 {
            catalog.pop();
            break;
        }
        offered.push(c.session_root());
    }
    let title_input = if title_only {
        title_input_event(tx, t.id)?
    } else {
        None
    };
    let mcp_choices = if title_only {
        super::super::mcp::title_choices(tx, t.project_id)?
    } else {
        BTreeMap::new()
    };
    let input = if let Some(sequence) = title_input {
        format!("title-only:saved:{sequence}")
    } else {
        let evidence = (
            &t.prompt,
            &t.description,
            &t.images,
            &t.files,
            &implementer_profile,
        );
        let input = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(evidence, orchestrator))?)
        );
        if title_only {
            format!(
                "title-only:{}:{input}",
                t.intent_title_requested_unix_ms.unwrap_or_default()
            )
        } else {
            format!("routing-v2:{input}")
        }
    };
    let input = if mcp_choices.is_empty() {
        input
    } else {
        format!(
            "{MCP_TITLE_PREFIX}{input}:{:x}",
            Sha256::digest(serde_json::to_vec(&mcp_choices)?)
        )
    };
    let now = crate::unix_ms();
    let mut previous =
        super::super::workflow_storage::load_routing_evaluation(tx, t.id, title_only)?;
    // Historical Runner evaluations cannot reserve Factory control-plane work.
    // Their original commands and archives remain intact; a fresh Factory
    // evaluation replaces only the workflow's current attempt.
    if let Some(e) = &previous {
        let command = super::super::command_storage::load(tx, e.command)?;
        if !super::super::factory_orchestrator::is_command(&command) {
            if matches!(
                command.state,
                CommandState::Pending | CommandState::Accepted
            ) {
                super::super::tasks::stop_closed_command(tx, command)?;
            }
            previous = None;
        }
    }
    if previous.as_ref().is_some_and(|e| e.input != input) {
        if !title_only {
            close_clarification(tx, t.id)?;
        }
        previous = None;
    }
    if let Some(e) = &mut previous {
        let c = super::super::command_storage::load(tx, e.command)?;
        if matches!(c.state, CommandState::Pending | CommandState::Accepted) {
            return Ok(Route::Pending);
        }
        if !e.resolved {
            if let Some(CommandOutput::Agent { agent }) = &c.result {
                if agent.phase == AgentPhase::Succeeded {
                    if let Some(mut result) = response_object(&agent.summary) {
                        if let Some(title) = result
                            .remove("intent_title")
                            .as_ref()
                            .and_then(serde_json::Value::as_str)
                            .and_then(intent_title)
                        {
                            if mcp_choices.is_empty() {
                                save_title(tx, t, title)?;
                            } else if let Some(ids) =
                                inferred_mcps(&result["required_mcps"], &mcp_choices)
                            {
                                super::super::mcp::save_inferred(tx, t.id, ids)?;
                                save_title(tx, t, title)?;
                            }
                        }
                        if !title_only {
                            e.decision =
                                serde_json::from_value(serde_json::Value::Object(result)).ok();
                        }
                    }
                }
            }
            e.resolved = true;
            e.after_ms = now + 15_000;
            save_evaluation(tx, t.id, e, title_only)?;
            event(
                tx,
                if title_only {
                    "orchestrator.title_result"
                } else {
                    "orchestrator.decision"
                },
                t.id.to_string(),
                &serde_json::json!({"command_id":e.command,"decision":e.decision}),
            )?;
        }
        if title_only && t.intent_title.is_some() {
            return Ok(Route::Pending);
        }
        match &e.decision {
            _ if title_only => {}
            Some(Decision::Session { session_id, .. })
                if e.candidates.contains(session_id)
                    && available
                        .iter()
                        .find(|c| c.session_root() == *session_id)
                        .is_none_or(cannot_continue) =>
            {
                e.decision = Some(Decision::New {
                    reason: "Die bisherige Session kann nicht fortgesetzt werden.".into(),
                });
                save(tx, t.id, e)?;
                note(tx, t, "Orchestrator wechselt auf eine neue Session.")?;
                return Ok(Route::New);
            }
            Some(Decision::Discussion { .. }) => {
                t.status = TicketState::DiscussionQueued;
                note(tx, t, DISCUSSION_OPEN_NOTE)?;
                return Ok(Route::Discussion);
            }
            Some(Decision::New { reason }) => {
                t.status = TicketState::Ready;
                note(tx, t, &format!("Orchestrator: neue Session. {reason}"))?;
                return Ok(Route::New);
            }
            Some(Decision::Session { session_id, reason })
                if e.candidates.contains(session_id) && offered.contains(session_id) =>
            {
                note(
                    tx,
                    t,
                    &format!("Orchestrator: vorhandene Session. {reason}"),
                )?;
                return Ok(Route::Session(*session_id));
            }
            Some(Decision::Wait { .. }) => {
                // Older prompts/results created a controller-owned clarification.
                // Retire that form and give the original intent to an Implementer,
                // who can ask the user in the ordinary work session.
                close_clarification(tx, t.id)?;
                e.question_id = None;
                e.decision = Some(Decision::New {
                    reason: "Rückfragen zum Auftrag klärt der Implementer in seiner Session."
                        .into(),
                });
                save(tx, t.id, e)?;
                note(
                    tx,
                    t,
                    "Orchestrator: Übergabe an Implementer; Rückfragen erfolgen in dessen Session.",
                )?;
                return Ok(Route::New);
            }
            Some(Decision::Defer { reason }) => {
                t.status = TicketState::DispatchWaiting;
                note(tx, t, &format!("Orchestrator wartet: {reason}"))?;
                return Ok(Route::Pending);
            }
            Some(Decision::Discard { reason })
                if !reason.trim().is_empty()
                    && reason.len() <= 768
                    && !reason.chars().any(char::is_control) =>
            {
                // Called only for unassigned queued intents. Cancellation retains
                // the original contents and history without starting a worker.
                t.status = TicketState::Cancelled;
                t.routing_note.clear(); // Persist the status even if the same reason was recorded before.
                note(tx, t, &format!("Orchestrator: Intent verworfen. {reason}"))?;
                return Ok(Route::Pending);
            }
            Some(Decision::TargetGit {
                worktree_prompt,
                git,
                ..
            }) if git.valid()
                && !git.resume
                && worktree_prompt.as_ref().is_none_or(|prompt| {
                    !prompt.trim().is_empty()
                        && !prompt
                            .chars()
                            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                }) =>
            {
                return Ok(Route::TargetGit {
                    worktree_prompt: worktree_prompt.clone(),
                    git: git.clone(),
                });
            }
            Some(Decision::TargetGit {
                worktree_prompt,
                git,
                ..
            }) if git.valid()
                && worktree_prompt.as_ref().is_none_or(|prompt| {
                    !prompt.trim().is_empty()
                        && prompt.len() <= 15900
                        && !prompt
                            .chars()
                            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                }) =>
            {
                return Ok(Route::TargetGit {
                    worktree_prompt: worktree_prompt.clone(),
                    git: git.clone(),
                });
            }
            _ => {
                let reason = if c.state == CommandState::Failed {
                    "Factory-Orchestrator: Lauf fehlgeschlagen. Details im Orchestrator-Verlauf."
                } else {
                    "Orchestrator: Ungültige Entscheidung; wird erneut angefragt."
                };
                t.status = TicketState::DispatchRetry;
                note(tx, t, reason)?;
            }
        }
        // Naming never gates implementation. Preserve the actual failed
        // evaluation rather than claiming that a fallback title was generated.
        if e.resolved {
            if title_only {
                return Ok(Route::Pending);
            }
            e.decision = Some(Decision::New {
                reason:
                    "Routing fehlgeschlagen; ursprünglicher Intent startet in einer neuen Session."
                        .into(),
            });
            save(tx, t.id, e)?;
            t.status = TicketState::Ready;
            note(
                tx,
                t,
                "Routing fehlgeschlagen; ursprünglicher Intent startet in einer neuen Session.",
            )?;
            return Ok(Route::New);
        }
        if now < e.after_ms {
            return Ok(Route::Pending);
        }
    }
    let owner = super::super::factory_orchestrator::controller(tx, t.project_id)?;
    if orchestrator.is_none()
        && (project.profile.provider_id.is_empty() || project.profile.model_id.is_empty())
    {
        let reason = "Orchestrator benötigt ein Modell. Unter Default-Modelle das Orchestrator-Modell beziehungsweise den Zugang konfigurieren; danach wird automatisch erneut geprüft.";
        if !title_only {
            t.status = TicketState::ModelProblem;
            note(tx, t, reason)?;
            event(
                tx,
                "scheduler.blocked",
                t.id.to_string(),
                &serde_json::json!({"reason": reason, "missing_model": true}),
            )?;
        }
        return Ok(Route::Pending);
    }
    // A draft may have been edited before a Runner became available, or while
    // an earlier attempt was running. Retries must still name the same input.
    let saved = title_input
        .map(|seq| saved_title_input(tx, seq))
        .transpose()?;
    let prompt_source = saved.as_ref().unwrap_or(t);
    let task = prompt_source
        .prompt
        .as_deref()
        .unwrap_or(&prompt_source.description);
    let prompt = if title_only && !mcp_choices.is_empty() {
        embedded_prompt!(
            "orchestrator/title-and-mcps.md",
            task = serde_json::to_string(&clip(task, 16_000))?,
            mcps = serde_json::to_string(&mcp_choices)?
        )
    } else if title_only {
        embedded_prompt!(
            "orchestrator/title-intent.md",
            task = serde_json::to_string(&clip(task, 16_000))?
        )
    } else {
        embedded_prompt!(
            "orchestrator/route-task.md",
            max_parallel = p.max_parallel,
            candidates = serde_json::to_string(&catalog)?,
            task = serde_json::to_string(&task)?
        )
    };
    let mut c = Store::enqueue_with_model(
        tx,
        owner.id,
        &EnqueueCommand {
            request_id: RequestId::new(),
            expected_revision: owner.revision,
            kind: CommandKind::RunAgent,
            prompt: Some(prompt),
        },
        None,
        "orchestrator",
        orchestrator,
    )?;
    let spec = c.agent_spec.as_mut().ok_or(StoreError::Internal)?;
    spec.role = "orchestrator".into();
    if !title_only {
        spec.prompt
            .push_str(embedded_prompt!("orchestrator/routing-decision-rules.md"));
    }
    // Routing needs attachment names, not arbitrary binary data for a read-only model.
    if !prompt_source.files.is_empty() {
        spec.prompt.push_str(&embedded_prompt!(
            "orchestrator/attachment-names.md",
            files = prompt_source
                .files
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    super::super::work::save_command(tx, &c, "pending")?;
    save_evaluation(
        tx,
        t.id,
        &Evaluation {
            candidates: offered,
            input,
            max_parallel: p.max_parallel,
            command: c.id,
            decision: None,
            resolved: false,
            after_ms: 0,
            attempts: previous.map_or(1, |e| e.attempts.saturating_add(1)),
            question_id: None,
        },
        title_only,
    )?;
    event(
        tx,
        if title_only {
            "task.title_run"
        } else {
            "task.routing_run"
        },
        t.id.to_string(),
        &serde_json::json!({"command_id": c.id}),
    )?;
    if !title_only {
        t.status = TicketState::Dispatching;
    }
    note(tx, t, "Orchestrator entscheidet ueber die Session")?;
    Ok(Route::Pending)
}
