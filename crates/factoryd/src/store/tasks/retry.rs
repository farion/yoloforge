use super::*;

pub(super) fn retry_failed_inner(
    tx: &Transaction<'_>,
    id: TicketId,
    body: &RetryTask,
    automatic: bool,
) -> Result<Ticket> {
    super::super::draft_resets::require_not_resetting(tx, id)?;
    let mut ticket = super::super::relational::load_ticket(tx, id)?;
    if ticket.status == TicketState::StateUnresolved {
        return Err(StoreError::Invalid("Altzustand zuerst im Originalverlauf prüfen und über die ausdrückliche Zustand-Klären-Aktion neu einreihen; nicht automatisch wiederholen."));
    }
    if ticket.revision != body.expected_revision {
        return Err(StoreError::RevisionConflict(ticket.revision));
    }
    if ticket.draft
        || !matches!(
            ticket.status.lifecycle(),
            TicketState::InProgress | TicketState::RecoveryQueued
        )
        || ticket.execution_command != Some(body.previous_command)
    {
        return Err(StoreError::Invalid(
            "Intent hat keinen erneut einreihbaren fehlgeschlagenen Auftrag",
        ));
    }
    let failed = super::super::command_storage::load(tx, body.previous_command)?;
    if !automatic && super::super::validation::retry(tx, &mut ticket, &failed)? {
        return Ok(ticket);
    }
    let owner = super::super::work::stream(tx, failed.stream_id)?;
    let latest: String = tx.query_row(
        "SELECT id FROM commands WHERE stream_id=$1 ORDER BY rowid DESC NULLS LAST LIMIT 1",
        [owner.id.to_string()],
        |r| r.get(0),
    )?;
    if failed.state != CommandState::Failed
        || latest != failed.id.to_string()
        || failed
            .agent_spec
            .as_ref()
            .is_some_and(|s| s.role == MERGER_ROLE)
        || failed.runner_id != owner.runner_id
        || failed.ownership_epoch != owner.ownership_epoch
        || owner.project_id != ticket.project_id
        || !matches!(
            failed.kind,
            CommandKind::PrepareWorkspace | CommandKind::TargetGit | CommandKind::RunAgent
        )
    {
        return Err(StoreError::WorkConflict);
    }
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM questions WHERE command_id=$1 AND state<>'answered')",
        [failed.id.to_string()],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(StoreError::Invalid("Offene Fragen zuerst beantworten"));
    }
    if let Some((mcp_id, _, _)) = blocked_mcp(&failed) {
        if can_restart_mcp(tx, &ticket, &failed)? {
            let mut selected = super::super::mcp::task_optional(tx, id)?;
            selected.retain(|id| id != mcp_id);
            let mut profile = super::super::mcp::resolve(tx, ticket.project_id, &selected)?;
            super::super::mcp::omit(&mut profile, mcp_id);
            tx.execute(
                "DELETE FROM intent_inferred_mcps WHERE ticket_id=$1 AND mcp_id=$2",
                params![id.to_string(), mcp_id],
            )?;
            super::super::mcp::pin(tx, id, profile, selected)?;
            let prompt: String = tx.query_row(
                "SELECT prompt FROM scheduler_runs WHERE ticket_id=$1 AND agent_id=$2",
                params![id.to_string(), failed.id.to_string()],
                |r| r.get(0),
            )?;
            tx.execute(
                "DELETE FROM task_routing WHERE ticket_id=$1",
                [id.to_string()],
            )?;
            queue_fresh_worktree_with_reason(
                tx,
                &mut ticket,
                failed.id,
                &prompt,
                MCP_RESTART_NOTE,
            )?;
            return Ok(ticket);
        }
    }
    if !automatic
        && is_implementer(&failed)
        && !failed.requires_target_git()
        && !super::super::manual_sessions::held(tx, owner.id)?
        && matches!(&failed.result, Some(CommandOutput::Agent { agent }) if workspace_identity_failure(&agent.summary))
    {
        let prompt: String = tx.query_row(
            "SELECT prompt FROM scheduler_runs WHERE ticket_id=$1 AND agent_id=$2",
            params![id.to_string(), failed.id.to_string()],
            |row| row.get(0),
        )?;
        queue_fresh_worktree(tx, &mut ticket, failed.id, &prompt)?;
        return Ok(ticket);
    }
    let pins = super::super::models::ticket(tx, id)?;
    let skills = super::super::skills::for_ticket(tx, id, ticket.project_id)?;
    let mcps = super::super::mcp::for_ticket(tx, id, ticket.project_id)?;
    let mut git = failed
        .workspace_spec
        .as_ref()
        .and_then(|s| s.target_git.clone());
    let legacy_outage = automatic
        && matches!(&failed.result, Some(CommandOutput::Agent { agent }) if agent.summary == LEGACY_EXECUTION_FAILED)
        && legacy_rollout_interruption(tx, failed.id)?;
    let continue_session =
        (session_stopped_without_result(&failed.result) || legacy_outage) && git.is_none();
    if !automatic
        && continue_session
        && is_implementer(&failed)
        && failed
            .agent_spec
            .as_ref()
            .is_some_and(|spec| !spec.read_only)
        && !super::super::manual_sessions::held(tx, owner.id)?
    {
        tx.execute(
            "DELETE FROM scheduler_runs WHERE ticket_id=$1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM stream_tickets WHERE ticket_id=$1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM task_routing WHERE ticket_id=$1",
            [id.to_string()],
        )?;
        ticket.execution_command = None;
        ticket.requested_session = None;
        ticket.session_prompt_request = None;
        ticket.status = TicketState::Backlog;
        ticket.routing_note = "Wartet auf Orchestrator".into();
        super::super::scheduler::save_ticket(tx, &mut ticket)?;
        event(
            tx,
            "task.retried",
            id.to_string(),
            &serde_json::json!({"previous_command":failed.id, "fresh_session":true}),
        )?;
        return Ok(ticket);
    }
    if automatic
        && !automatic_retry_allowed(
            &failed,
            legacy_outage,
            stopped_recovery_blocked(tx, &failed)?,
        )
    {
        return Err(StoreError::WorkConflict);
    }
    if automatic && continue_session {
        if super::super::manual_sessions::held(tx, owner.id)? {
            // Preserve manual ownership, session identity and workspace. The
            // durable stop/pause guard above, not ownership, controls admission.
            let (_, updated) = Store::prompt_manual_session_in(
                tx,
                failed.session_root(),
                &PromptSession {
                    request_id: body.request_id,
                    prompt: INTENT_RECOVERY_PROMPT.into(),
                    images: Vec::new(),
                    files: Vec::new(),
                },
                false,
            )?;
            return Ok(updated);
        }
        continue_failed_agent(tx, &mut ticket, &failed)?;
        return Ok(ticket);
    }
    if let Some(plan) = &mut git {
        plan.resume = true;
    }
    let mut next = if failed.kind == CommandKind::PrepareWorkspace {
        Store::enqueue_workspace_retry(tx, &owner, &failed, body.request_id)?
    } else {
        Store::enqueue_with_pins(
            tx,
            owner.id,
            &EnqueueCommand {
                request_id: body.request_id,
                expected_revision: owner.revision,
                kind: failed.kind,
                prompt: (failed.kind == CommandKind::RunAgent).then(|| {
                    if automatic {
                        embedded_prompt!(
                            "implementer/retry-intent.md",
                            intent = ticket.prompt.as_deref().unwrap_or(&ticket.description),
                            previous_outcome =
                                serde_json::to_string(&failed.result).unwrap_or_default()
                        )
                    } else if continue_session {
                        embedded_prompt!("implementer/continue-failed-intent.md").into()
                    } else {
                        embedded_prompt!(
                            "implementer/retry-intent.md",
                            intent = ticket.prompt.as_deref().unwrap_or(&ticket.description),
                            previous_outcome =
                                serde_json::to_string(&failed.result).unwrap_or_default()
                        )
                    }
                }),
            },
            (continue_session && !automatic).then_some(failed.id),
            "",
            pins.as_ref().and_then(|m| m.implementer.as_ref()),
            Some((&skills, &mcps)),
            git,
            false,
            (failed.kind != CommandKind::PrepareWorkspace)
                .then_some(failed.intent_key.as_deref().unwrap_or(&ticket.key)),
        )?
    };
    let normalized = |spec: &Option<WorkspaceSpec>| {
        let mut spec = spec.clone();
        if let Some(plan) = spec.as_mut().and_then(|s| s.target_git.as_mut()) {
            plan.resume = false;
        }
        spec
    };
    if normalized(&next.workspace_spec) != normalized(&failed.workspace_spec) {
        return Err(StoreError::Invalid(
            "Projektkonfiguration geändert; Wiederholung mit alter Zuordnung nicht sicher",
        ));
    }
    if let (Some(old), Some(new)) = (&failed.agent_spec, &next.agent_spec) {
        if old.read_only || old.profile != new.profile || !skills.matches(old) {
            return Err(StoreError::Invalid(
                "Ausführungsprofil geändert; Wiederholung nicht sicher",
            ));
        }
    }
    if let Some(spec) = &mut next.agent_spec {
        spec.user_prompt = Some(if continue_session && !automatic {
            String::new()
        } else {
            ticket
                .prompt
                .clone()
                .unwrap_or_else(|| ticket.description.clone())
        });
        super::super::work::save_command(tx, &next, "pending")?;
    }
    super::super::validation::defer_publication(tx, &mut next)?;
    if failed.kind == CommandKind::PrepareWorkspace {
        tx.execute("UPDATE scheduler_runs SET prepare_id=$1 WHERE ticket_id=$2 AND prepare_id=$3 AND agent_id IS NULL",
            params![next.id.to_string(),id.to_string(),failed.id.to_string()])?;
    } else {
        tx.execute(
            "UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2 AND agent_id=$3",
            params![next.id.to_string(), id.to_string(), failed.id.to_string()],
        )?;
    }
    ticket.execution_command = Some(next.id);
    ticket.status = if next.kind == CommandKind::PrepareWorkspace {
        TicketState::ImplementationPreparing
    } else {
        TicketState::ImplementationStarting
    };
    ticket.revision.0 += 1;
    ticket.updated_unix_ms = super::super::super::unix_ms();
    ticket.routing_note = if automatic {
        "Factory setzt den Intent in einer neuen Session auf demselben Worktree fort."
    } else {
        "Intent erneut eingereiht; vorhandene Ergebnisse werden vor Wiederholung geprüft"
    }
    .into();
    super::super::relational::save_ticket_header(tx, &mut ticket)?;
    event(
        tx,
        if automatic {
            "task.session_recovered"
        } else {
            "task.retried"
        },
        id.to_string(),
        &serde_json::json!({
            "ticket":ticket,"previous_command":failed.id,"command":next.id
        }),
    )?;
    Ok(ticket)
}
