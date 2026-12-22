//! Durable, bounded orchestration of failed intent, workspace and target-Git commands.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) struct Evaluation {
    pub revision: Revision,
    pub controller: CommandId,
    pub repair: Option<TicketId>,
    pub outcome: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Decision {
    Retry { reason: String },
    Continue { reason: String },
    Propose { reason: String },
    Repair { reason: String, prompt: String },
    Escalate { reason: String },
    Clarify { question: String },
}

fn command(tx: &Transaction<'_>, id: CommandId) -> Result<RunnerCommand> {
    super::command_storage::load(tx,id)
}

fn save(tx: &Transaction<'_>, c: CommandId, t: TicketId, e: &Evaluation) -> Result<()> {
    super::workflow_storage::save_workspace_recovery(tx, c, t, e)?;
    event(
        tx,
        "orchestrator.workspace_recovery",
        t.to_string(),
        &serde_json::json!({"failed_command":c,"evaluation":e}),
    )
}

pub(super) fn resume_after_clarification(
    tx: &Transaction<'_>, ticket: &mut Ticket, source: CommandId, controller: CommandId,
) -> Result<()> {
    let mut e = super::workflow_storage::load_workspace_recovery(tx, source, ticket.id)?
        .ok_or(StoreError::WorkConflict)?;
    if e.controller != controller || e.outcome != "awaiting clarification" || e.revision != ticket.revision {
        return Err(StoreError::WorkConflict);
    }
    ticket.status = TicketState::RecoveryQueued;
    ticket.routing_note = "Recovery: Rückfrage beantwortet — erneute Diagnose ausstehend".into();
    super::scheduler::save_ticket(tx, ticket)?;
    e.revision = ticket.revision;
    e.outcome = "clarified".into();
    save(tx, source, ticket.id, &e)
}

fn reason(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 1024 && !text.chars().any(char::is_control)
}

/// Preparation is journalled and idempotent on the owning runner. Never create
/// another intent (and therefore another worktree) to repair this prerequisite.
fn workspace_retry_note(failed: &RunnerCommand) -> String {
    let cause = match &failed.result {
        Some(CommandOutput::WorkspaceError { workspace_error }) => workspace_error.as_str(),
        _ => "Workspace preparation failed",
    };
    format!("Arbeitsbereich auf Runner {} nicht verfügbar: {cause}. Automatische Wiederholung im selben Intent nach Runner-Freigabe.", failed.runner_id)
}

fn workspace_retry_due(now: u64, updated: u64, ready: bool) -> bool {
    ready && now.saturating_sub(updated) >= 60_000
}

fn reevaluate_recovery(_state: TicketState, _outcome: &str, _now: u64, _updated: u64) -> bool {
    // Time alone cannot authorize another model diagnosis.
    false
}

fn escalate_agent(tx: &Transaction<'_>, ticket: &mut Ticket, why: &str) -> Result<()> {
    report_blocker(tx, ticket, why, None)
}

fn report_blocker(tx: &Transaction<'_>, ticket: &mut Ticket, why: &str, solution: Option<IntentSolution>) -> Result<()> {
    ticket.status = TicketState::HandoffBlocked;
    super::routing::note(tx, ticket,
        &format!("Automatische Reparatur beendet: {why}"))?;
    super::desktop::report_intent_problem(tx,ticket,why,solution)?;
    Ok(())
}

impl Store {
    pub fn accept_intent_solution(&self, id: TicketId, body: AcceptIntentSolution) -> Result<Ticket> {
        let result = self.mutate(body.request_id, &format!("task.accept_solution/{id}"), &body, |tx| {
            let mut ticket=super::relational::select_tickets(tx,
                "SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
                 WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
            if ticket.revision != body.expected_revision {
                return Err(StoreError::RevisionConflict(ticket.revision));
            }
            if ticket.status==TicketState::StateUnresolved {
                return Err(StoreError::Invalid("Altzustand im Originalverlauf prüfen und ausdrücklich neu einreihen oder abbrechen; keine automatische Recovery."));
            }
            if ticket.draft {
                return Err(StoreError::WorkConflict);
            }
            let problem = tx.query_row(
                "SELECT COALESCE(ticket_id,aggregate_id) AS ticket_id,command_id,reason,solution,mcp_blocker_id,mcp_blocker_optional
                 FROM events WHERE kind=$1 AND aggregate_id=$2 AND command_id=$3
                 ORDER BY sequence DESC NULLS LAST LIMIT 1",
                params![INTENT_ATTENTION_EVENT, id.to_string(), body.previous_command.to_string()],
                super::structured_storage::problem_from_event_row,
            ).optional()?.ok_or(StoreError::WorkConflict)?;
            if problem.solution == Some(IntentSolution::ReassignSession) {
                if !matches!(ticket.status.lifecycle(), TicketState::Backlog | TicketState::Ready)
                    || ticket.execution_command.is_some() || ticket.requested_session != Some(body.previous_command) {
                    return Err(StoreError::WorkConflict);
                }
                ticket.requested_session = None;
                ticket.session_prompt_request = None;
                ticket.status = TicketState::Backlog;
                ticket.routing_note = "Wartet auf Orchestrator".into();
                tx.execute("DELETE FROM task_routing WHERE ticket_id=$1", [id.to_string()])?;
                super::scheduler::save_ticket(tx, &mut ticket)?;
                event(tx, "intent.solution_accepted", id.to_string(), &problem)?;
                return Ok(ticket);
            }
            if !matches!(ticket.status.lifecycle(), TicketState::RecoveryQueued | TicketState::InProgress)
                || ticket.execution_command != Some(body.previous_command) {
                return Err(StoreError::WorkConflict);
            }
            let failed = command(tx, body.previous_command)?;
            match problem.solution {
                Some(IntentSolution::RetryIntegration) if ticket.status == TicketState::IntegrationCheckoutBlocked
                    && super::merger::reviewed_source(tx, &failed)?.is_some() =>
                {
                    ticket.status = TicketState::IntegrationCheckoutResume;
                    ticket.routing_note = INTEGRATION_CHECKOUT_RESUME_NOTE.into();
                    super::delivery::clear(tx, ticket.id, "integration")?;
                    super::scheduler::save_ticket(tx, &mut ticket)?;
                }
                Some(IntentSolution::ContinueSession) => super::tasks::continue_failed_agent(tx, &mut ticket, &failed)?,
                Some(IntentSolution::RetryWorkspace) if failed.kind == CommandKind::PrepareWorkspace
                    || matches!(&failed.result, Some(CommandOutput::Agent { agent }) if workspace_identity_failure(&agent.summary)) =>
                {
                    ticket = super::tasks::retry_failed(tx, id, &RetryTask {
                        request_id: body.request_id, expected_revision: body.expected_revision,
                        previous_command: body.previous_command,
                    })?;
                }
                _ => return Err(StoreError::WorkConflict),
            }
            event(tx, "intent.solution_accepted", id.to_string(), &problem)?;
            Ok(ticket)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }
}

fn retry(tx: &Transaction<'_>, t: &mut Ticket, failed: &RunnerCommand) -> Result<bool> {
    if failed.kind == CommandKind::TargetGit {
        tx.execute_batch("SAVEPOINT git_recovery_retry")?;
        let result = super::tasks::retry_failed(
            tx,
            t.id,
            &RetryTask {
                request_id: RequestId::new(),
                expected_revision: t.revision,
                previous_command: failed.id,
            },
        );
        match result {
            Ok(ticket) => {
                *t = ticket;
                tx.execute_batch("RELEASE git_recovery_retry")?;
                return Ok(true);
            }
            Err(StoreError::Invalid(_) | StoreError::WorkConflict | StoreError::RevisionConflict(_)) => {
                tx.execute_batch("ROLLBACK TO git_recovery_retry; RELEASE git_recovery_retry")?;
                super::routing::note(tx, t, "Orchestrator: Git-Wiederholung blockiert; Zuordnung und offene Fragen prüfen")?;
                return Ok(false);
            }
            Err(error) => return Err(error),
        }
    }
    let owner = super::work::stream(tx, failed.stream_id)?;
    tx.execute_batch("SAVEPOINT recovery_retry")?;
    let next = Store::enqueue_workspace_retry(tx, &owner, failed, RequestId::new())?;
    // Project edits must not silently change the scope of recovery.
    if next.workspace_spec != failed.workspace_spec {
        tx.execute_batch("ROLLBACK TO recovery_retry; RELEASE recovery_retry")?;
        super::routing::note(
            tx,
            t,
            "Orchestrator: Projektkonfiguration geändert; Recovery benötigt erneute Freigabe",
        )?;
        return Ok(false);
    }
    tx.execute("UPDATE scheduler_runs SET prepare_id=$1 WHERE ticket_id=$2 AND prepare_id=$3 AND agent_id IS NULL",
        params![next.id.to_string(), t.id.to_string(), failed.id.to_string()])?;
    t.execution_command = Some(next.id);
    t.status = TicketState::ImplementationPreparing;
    super::routing::note(
        tx,
        t,
        "Orchestrator: sicherer Wiederholungsversuch der Workspace-Vorbereitung",
    )?;
    tx.execute_batch("RELEASE recovery_retry")?;
    Ok(true)
}

fn diagnosable_agent_failure(command: &RunnerCommand) -> bool {
    command.kind==CommandKind::RunAgent && command.state==CommandState::Failed
        && is_implementer(command) && !command.requires_target_git()
        && command.agent_spec.as_ref().is_some_and(|spec|!spec.read_only)
        && matches!(&command.result,Some(CommandOutput::Agent {agent}) if agent.phase==AgentPhase::Failed)
}

pub(super) fn tick(tx: &Transaction<'_>, p: &SchedulerPolicy) -> Result<()> {
    if p.runner_ids.is_empty() {
        return Ok(());
    }
    let mut stmt = tx.prepare(
        "SELECT t.id,c.id,e.revision::text,e.controller_id,e.repair_ticket_id,e.outcome FROM tickets t
         JOIN commands c ON c.id=t.execution_command
         LEFT JOIN command_agents ca ON ca.command_id=c.id
         LEFT JOIN command_results cr ON cr.command_id=c.id
         LEFT JOIN scheduler_runs r ON r.ticket_id=t.id
         LEFT JOIN workspace_recoveries e ON e.command_id=c.id
         WHERE t.project_id=$1 AND c.state='failed'
         AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
         AND ((c.id=COALESCE(r.agent_id,r.prepare_id) AND (
                c.kind='target_git' OR
                (r.agent_id IS NULL AND c.kind='prepare_workspace')))
           OR (c.kind='run_agent'
               AND COALESCE(ca.role,'') IN ('','implementer')
               AND cr.agent_phase='failed')) ORDER BY c.rowid NULLS FIRST",
    )?;
    let rows = stmt
        .query_map([p.project_id.to_string()], |r| {
            let previous = match r.get::<_, Option<String>>(2)? {
                Some(rev) => Some(Evaluation {
                    revision: Revision(rev.parse().map_err(|_| pg::Error::Conversion)?),
                    controller: r.get::<_, String>(3)?.parse().map_err(|_| pg::Error::Conversion)?,
                    repair: r.get::<_, Option<String>>(4)?.map(|s| s.parse().map_err(|_| pg::Error::Conversion)).transpose()?,
                    outcome: r.get(5)?,
                }),
                None => None,
            };
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                previous,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(stmt);
    let ids=rows.iter().map(|(id,_,_)|id.parse().map_err(|_|StoreError::Internal)).collect::<Result<Vec<TicketId>>>()?;
    let cmd_ids=rows.iter().map(|(_,id,_)|id.parse().map_err(|_|StoreError::Internal)).collect::<Result<Vec<CommandId>>>()?;
    let commands=super::command_storage::for_ids(tx,&cmd_ids)?;
    for (((_,_,previous),failed),mut t) in rows.into_iter().zip(commands).zip(super::relational::tickets_for_ids(tx,&ids)?) {
        let agent = failed.kind == CommandKind::RunAgent;
        // Stopped/unsent turns have one automatic recovery owner. Evaluating
        // them here as well alternated failure and reply states every tick.
        if agent && session_stopped_without_result(&failed.result) {
            continue;
        }
        if t.draft || t.status==TicketState::StateUnresolved
            || !(t.status==TicketState::RecoveryQueued
                || matches!(t.status.lifecycle(),TicketState::InProgress | TicketState::RecoveryQueued))
            || t.execution_command != Some(failed.id)
            || (agent && (!diagnosable_agent_failure(&failed)
                || super::question_orchestrator::requests_interview(t.prompt.as_deref().unwrap_or(&t.description))))
        {
            continue;
        }
        let owner = super::work::stream(tx, failed.stream_id)?;
        if is_implementer(&failed) && matches!(&failed.result,
            Some(CommandOutput::Agent { agent }) if workspace_identity_failure(&agent.summary))
        {
            if !super::manual_sessions::held(tx, owner.id)? && !super::draft_resets::retired(tx, owner.id)? {
                super::tasks::recover_missing_worktree(tx, &owner, &failed)?;
            }
            // The old session is never a valid recovery target for this error.
            continue;
        }
        if super::draft_resets::retired(tx, owner.id)?
            || !p.runner_ids.contains(&owner.runner_id)
            || owner.ownership_epoch != failed.ownership_epoch
            || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
        {
            continue;
        }
        let latest: String = tx.query_row(
            "SELECT id FROM commands WHERE stream_id=$1 ORDER BY rowid DESC NULLS LAST LIMIT 1",
            [owner.id.to_string()],
            |r| r.get(0),
        )?;
        if latest != failed.id.to_string() {
            continue;
        }
        // A confirmed missing admitted worker has one deterministic recovery
        // owner. Do not ask a controller to continue the absent native ID.
        // Enqueue and execution_command replacement commit in this transaction;
        // later scheduler ticks therefore cannot issue a second replacement.
        if agent && super::tasks::recover_lost_worker(tx, &mut t, &failed)? {
            continue;
        }
        if failed.kind == CommandKind::PrepareWorkspace {
            let note = workspace_retry_note(&failed);
            if t.status != TicketState::RecoveryQueued || t.routing_note != note {
                t.status = TicketState::RecoveryQueued;
                super::routing::note(tx, &mut t, &note)?;
                continue;
            }
            let ready: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM live_automatic_runners WHERE runner_id=$1 AND seen_ms >= $2)",
                params![owner.runner_id.to_string(), super::super::unix_ms().saturating_sub(30_000)],
                |row| row.get(0),
            )?;
            if workspace_retry_due(super::super::unix_ms(), t.updated_unix_ms, ready) {
                retry(tx, &mut t, &failed)?;
            }
            continue;
        }
        let clarified = previous.as_ref().is_some_and(|e| e.outcome == "clarified" && e.revision == t.revision);
        let reevaluate = previous.as_ref().is_some_and(|e|
            reevaluate_recovery(t.status, &e.outcome, super::super::unix_ms(), t.updated_unix_ms));
        let clarification = super::questions::clarification_answer(tx, &t, "Recovery")?;
        if let Some(mut e) = previous.filter(|_| !clarified && !reevaluate) {
            if e.outcome != "pending" && e.outcome != "repair" {
                continue;
            }
            if t.revision != e.revision {
                e.outcome = "discarded: intent changed".into();
                save(tx, failed.id, t.id, &e)?;
                continue;
            }
            if let Some(id) = e.repair {
                let repair=super::relational::load_ticket(tx,id)?;
                let execution = repair
                    .execution_command
                    .map(|id| command(tx, id))
                    .transpose()?;
                let succeeded = matches!(repair.status, TicketState::Done | TicketState::InProgress)
                    && execution.as_ref().is_some_and(|c| c.state == CommandState::Succeeded
                    && !command_publication_blocked(c)
                    && matches!(&c.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Succeeded));
                if repair.status == TicketState::Cancelled
                    || execution
                        .as_ref()
                        .is_some_and(|c| c.state == CommandState::Failed)
                {
                    e.outcome = "escalated: repair failed or cancelled".into();
                    super::routing::note(tx, &mut t, "Orchestrator: Reparaturauftrag blockiert oder abgebrochen; Eingriff erforderlich")?;
                    super::desktop::require_intent_attention(tx, &t, "Der Reparaturauftrag ist blockiert oder wurde abgebrochen.")?;
                    save(tx, failed.id, t.id, &e)?;
                    continue;
                }
                if !succeeded {
                    continue;
                }
                e.outcome = if retry(tx, &mut t, &failed)? {
                    "retried after repair"
                } else {
                    super::desktop::require_intent_attention(tx, &t, "Der ursprüngliche Lauf kann nach der Reparatur nicht sicher wiederholt werden.")?;
                    "discarded: project configuration changed"
                }
                .into();
            } else {
                let c = command(tx, e.controller)?;
                if matches!(c.state, CommandState::Pending | CommandState::Accepted) {
                    continue;
                }
                let decision = match &c.result {
                    Some(CommandOutput::Agent { agent })
                        if agent.phase == AgentPhase::Succeeded =>
                    {
                        serde_json::from_str::<Decision>(agent.summary.trim()).ok()
                    }
                    _ => None,
                };
                match decision {
                    Some(Decision::Propose { reason: why }) if reason(&why)
                        && matches!(failed.kind, CommandKind::RunAgent | CommandKind::PrepareWorkspace) =>
                    {
                        let solution = if agent { IntentSolution::ContinueSession } else { IntentSolution::RetryWorkspace };
                        report_blocker(tx, &mut t, &why, Some(solution))?;
                        e.outcome = "proposed: awaiting operator approval".into();
                    }
                    Some(Decision::Clarify { question }) if clarification.is_none()
                        && super::questions::valid_clarification(&question) =>
                    {
                        t.status = TicketState::RecoveryNeedsReply;
                        t.routing_note = "Recovery wartet auf Antwort".into();
                        super::scheduler::save_ticket(tx, &mut t)?;
                        super::questions::request_clarification(tx, &t, &c, "Recovery", question.trim())?;
                        e.revision = t.revision;
                        e.outcome = "awaiting clarification".into();
                    }
                    Some(Decision::Continue { reason: why }) if clarification.is_none() && agent && reason(&why) => {
                        tx.execute_batch("SAVEPOINT recovery_continue")?;
                        let applied = match super::tasks::continue_failed_agent(tx, &mut t, &failed) {
                            Ok(()) => true,
                            Err(StoreError::Invalid(_) | StoreError::WorkConflict | StoreError::RevisionConflict(_)) => {
                                tx.execute_batch("ROLLBACK TO recovery_continue")?;
                                false
                            }
                            Err(error) => return Err(error),
                        };
                        tx.execute_batch("RELEASE recovery_continue")?;
                        e.outcome = if applied {
                            format!("continued: {why}")
                        } else {
                            t=super::relational::load_ticket(tx,t.id)?;
                            escalate_agent(tx, &mut t, "Die bisherige Session kann nicht sicher fortgesetzt werden.")?;
                            "escalated: session continuation was not safe".into()
                        };
                    }
                    Some(Decision::Retry { reason: why }) if clarification.is_none() && !agent && reason(&why) => {
                        e.outcome = if retry(tx, &mut t, &failed)? {
                            format!("retry: {why}")
                        } else {
                            super::desktop::require_intent_attention(tx, &t, "Die Wiederholung ist mit der aktuellen Projektkonfiguration nicht sicher.")?;
                            "discarded: project configuration changed".into()
                        };
                    }
                    Some(Decision::Repair {
                        reason: why,
                        prompt,
                    }) if clarification.is_none() && !agent && reason(&why) && !prompt.trim().is_empty() && prompt.len() <= 12000 => {
                        // Target-Git retries retain the original commit/tag and
                        // journal. The runner owns reconciliation, not a second intent.
                        super::routing::note(tx, &mut t,
                            &format!("Orchestrator: Reparatur im selben Intent: {why}. Diagnoseplan: {prompt}"))?;
                        e.outcome = if retry(tx, &mut t, &failed)? { "retry in original intent" }
                            else { "waiting for original Git prerequisites" }.into();
                        e.revision = t.revision;
                    }
                    Some(Decision::Escalate { reason: why }) if reason(&why) => {
                        e.outcome = format!("escalated: {why}");
                        if agent {
                            escalate_agent(tx, &mut t, &why)?;
                        } else {
                            super::routing::note(tx, &mut t, &format!("Orchestrator: Eingriff erforderlich. {why}"))?;
                            super::desktop::require_intent_attention(tx, &t, &why)?;
                        }
                    }
                    _ => {
                        e.outcome = "escalated: invalid recovery decision".into();
                        if agent {
                            escalate_agent(tx, &mut t, "Die automatische Auswertung konnte keine sichere Lösung bestätigen.")?;
                        } else {
                            super::routing::note(
                            tx,
                            &mut t,
                            "Orchestrator: Recovery-Entscheidung fehlgeschlagen; Diagnose prüfen",
                            )?;
                            super::desktop::require_intent_attention(tx, &t, "Die automatische Auswertung konnte keine sichere Lösung bestätigen.")?;
                        }
                    }
                }
            }
            save(tx, failed.id, t.id, &e)?;
            continue;
        }
        let cause=super::agent_policy::Repair::Intent(t.id);
        if !super::agent_policy::available(tx,cause)? {
            report_blocker(tx,&mut t,"Der automatische Reparaturversuch ist verbraucht. Fehler im Verlauf prüfen und eine weitere Reparatur bewusst starten.",None)?;
            continue;
        }
        let controller = super::factory_orchestrator::controller(tx, p.project_id)?;
        let pins = super::models::ticket(tx, t.id)?;
        let evidence = serde_json::json!({"ticket":t.key,"task":t.prompt.as_ref().map(|s| s.chars().take(4000).collect::<String>()),"failed_command":failed,
            "stream":owner,"prior_attempts":tx.query_row("SELECT COUNT(*) FROM workspace_recoveries WHERE ticket_id=$1",
             [t.id.to_string()], |r| r.get::<_,u32>(0))?});
        let prompt = if agent {
            let recent=super::excerpts::recovery_texts(tx,failed.id)?.iter()
                .map(|text|text.chars().take(750).collect::<String>()).collect::<Vec<_>>();
            let evidence = serde_json::json!({
                "intent": t.prompt.as_deref().unwrap_or(&t.description).chars().take(3000).collect::<String>(),
                "summary": match &failed.result {
                    Some(CommandOutput::Agent { agent }) => agent.summary.chars().take(2000).collect::<String>(),
                    _ => String::new(),
                },
                "recent_session_excerpt_newest_first": recent,
                "runner": owner.runner_id, "command": failed.id,
            });
            embedded_prompt!("orchestrator/recover-failed-intent.md", evidence = evidence)
        } else {
            embedded_prompt!("orchestrator/recover-workspace.md", evidence = evidence)
        };
        let prompt = if matches!(failed.kind, CommandKind::RunAgent | CommandKind::PrepareWorkspace) {
            let action = if agent {
                embedded_prompt!("orchestrator/recovery-continuation-action.md")
            } else {
                embedded_prompt!("orchestrator/recovery-workspace-action.md")
            };
            embedded_prompt!("orchestrator/recovery-approval.md", action = action, prompt = prompt)
        } else {
            prompt
        };
        let prompt = if let Some(answer) = clarification {
            embedded_prompt!("orchestrator/recovery-clarification-answer.md", prompt = prompt, answer = answer)
        } else {
            embedded_prompt!("orchestrator/recovery-clarification-request.md", prompt = prompt)
        };
        let c = Store::enqueue_with_model(tx, controller.id, &EnqueueCommand {
            request_id: RequestId::new(), expected_revision: controller.revision, kind: CommandKind::RunAgent,
            prompt: Some(prompt),
        }, None, "orchestrator", pins.as_ref().and_then(|m| m.orchestrator.as_ref()))?;
        super::agent_policy::claim(tx,cause,c.id)?;
        super::routing::note(
            tx,
            &mut t,
            if agent {
                "Orchestrator untersucht den fehlgeschlagenen Intent"
            } else if failed.kind == CommandKind::TargetGit {
                "Orchestrator untersucht fehlgeschlagene Git-Schritte"
            } else {
                "Orchestrator untersucht fehlgeschlagene Workspace-Vorbereitung"
            },
        )?;
        save(
            tx,
            failed.id,
            t.id,
            &Evaluation {
                revision: t.revision,
                controller: c.id,
                repair: None,
                outcome: "pending".into(),
            },
        )?;
        // Share the controller fairly with routing and question evaluation.
        return Ok(());
    }
    Ok(())
}

#[test]
fn stateless_failed_implementation_recovery_never_waits_for_archive_delivery() {
    let source=include_str!("workspace_recovery.rs");
    let selection=source.split("pub(super) fn tick").nth(1).unwrap()
        .split("let rows = stmt").next().unwrap();
    assert!(selection.contains("c.state='failed'"));
    assert!(selection.contains("cr.agent_phase='failed'"));
    assert!(!selection.contains("archive_status") && !selection.contains("final_scan_complete"),
        "A terminal failure already authorizes diagnosis; native history delivery is independent");
    let mut command:RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
        "agent_spec":{"role":"implementer","manual_turn":true,"prompt":"continue","profile":ExecutionProfile::default()},
        "result":{"agent":{"session_id":"ses_test","message_id":"msg_test","phase":"failed","summary":"Step interrupted"}}
    })).unwrap();
    assert!(diagnosable_agent_failure(&command),"A failed manual continuation is eligible before archive delivery");
    for state in [CommandState::Pending,CommandState::Accepted,CommandState::Succeeded] {
        command.state=state;
        assert!(!diagnosable_agent_failure(&command));
    }
    command.state=CommandState::Failed;
    command.agent_spec.as_mut().unwrap().read_only=true;
    assert!(!diagnosable_agent_failure(&command));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_time_alone_does_not_authorize_another_model_diagnosis() {
        // Model work needs a changed causal input (agent_policy), unlike the
        // idempotent infrastructure retry tested below. Polling/time is no cause.
        for outcome in ["escalated: connection refused", "discarded: intent changed",
            "pending", "repair", "awaiting clarification"] {
            for now in [59_999,60_000,120_000] {
                assert!(!reevaluate_recovery(TicketState::RecoveryQueued,outcome,now,0));
            }
        }
        assert!(!reevaluate_recovery(TicketState::Cancelled, "escalated: connection refused", 120_000, 0));
        assert!(!reevaluate_recovery(TicketState::RecoveryNeedsReply, "awaiting clarification", 120_000, 0));
    }

    #[test]
    fn stateless_workspace_retry_waits_for_runner_health_and_backoff() {
        assert!(!workspace_retry_due(60_001, 1, false));
        assert!(!workspace_retry_due(60_000, 1, true));
        assert!(workspace_retry_due(60_001, 1, true));
        assert!(!workspace_retry_due(1, 60_001, true));
    }
}
