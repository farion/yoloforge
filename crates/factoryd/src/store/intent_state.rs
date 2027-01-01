//! Canonical state transitions. No diagnostic text is ever consulted here.
use super::*;

/// Update only tickets assigned to this command, in the caller's business
/// transaction. Question and command writes call this, never a polling repair.
pub(super) fn observe(tx: &Transaction<'_>, command: CommandId) -> Result<()> {
    observe_in(tx, command, None)
}

pub(super) fn observe_saved(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    observe_in(tx, command.id, Some(command))
}

fn observe_in(
    tx: &Transaction<'_>,
    command: CommandId,
    saved: Option<&RunnerCommand>,
) -> Result<()> {
    let rows = tx
        .prepare(
            "SELECT t.id FROM tickets t WHERE t.execution_command=$1
        AND factory_intent_lifecycle(t.status)='in_progress'
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
        UNION SELECT t.id FROM tickets t JOIN validations v ON v.ticket_id=t.id
        WHERE v.reviewer_id=$1 AND v.retired=0 AND v.source_id=t.execution_command
          AND factory_intent_lifecycle(t.status)='validating'
          AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id) ORDER BY 1",
        )?
        .query_map([command.to_string()], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    for raw in rows {
        let mut ticket =
            relational::load_ticket(tx, raw.parse().map_err(|_| StoreError::Internal)?)?;
        let previous = ticket.status;
        let previous_detail = ticket.routing_note.clone();
        refine_in(tx, &mut ticket, saved)?;
        if ticket.status != previous || ticket.routing_note != previous_detail {
            scheduler::save_refined_ticket(tx, &mut ticket)?;
        }
    }
    Ok(())
}

pub(super) fn refine(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    refine_in(tx, ticket, None)
}

fn refine_in(
    tx: &Transaction<'_>,
    ticket: &mut Ticket,
    saved: Option<&RunnerCommand>,
) -> Result<()> {
    // The writer owns this command row. Recheck the assignment after locking
    // the ticket: a successor or a different reviewer must be loaded separately.
    let resolve = |id| {
        use std::borrow::Cow;
        if let Some(value) = saved.filter(|value| value.id == id) {
            return Ok(Cow::Borrowed(value));
        }
        command_storage::load(tx, id).map(Cow::Owned)
    };
    let previous = ticket.status;
    // `draft` is a legacy transport projection, never an independent state.
    ticket.draft = ticket.status == TicketState::Draft;
    if ticket.status == TicketState::Draft {
        return Ok(());
    }
    if ticket.status.lifecycle() == TicketState::Validating {
        let reviewer: Option<String> = tx
            .query_row(
                "SELECT reviewer_id FROM validations
            WHERE ticket_id=$1 AND source_id=$2 AND retired=0",
                params![
                    ticket.id.to_string(),
                    ticket.execution_command.map(|id| id.to_string())
                ],
                |r| r.get(0),
            )
            .optional()?;
        let command = reviewer
            .map(|id| id.parse().map_err(|_| StoreError::Internal))
            .transpose()?
            .map(resolve)
            .transpose()?;
        let command = command.as_deref();
        let questions = match command {
            Some(command) => reply_status(tx, command.id)?,
            None => ReplyStatus::default(),
        };
        if let Some(activity) = command
            .filter(|_| !questions.needs_reply)
            .map(|command| pause_activity(tx, command, true))
            .transpose()?
            .flatten()
        {
            ticket.status = activity.0;
            ticket.routing_note = activity.1;
            return Ok(());
        }
        if command.is_some()
            || !matches!(
                ticket.status,
                TicketState::ValidationManualQueued
                    | TicketState::ValidationModelProblem
                    | TicketState::ValidationTokenLimit
                    | TicketState::ValidationBlocked
                    | TicketState::ValidationReviewFailed
            )
        {
            let recovery = command
                .as_ref()
                .filter(|command| command.state == CommandState::Accepted)
                .map(|command| recovery_action(tx, command.id))
                .transpose()?
                .flatten();
            let compaction = command
                .as_ref()
                .map(|command| compaction_activity(tx, command, true))
                .transpose()?
                .flatten();
            ticket.status = if questions.needs_reply {
                review_state(command, questions)
            } else {
                recovery
                    .and_then(|action| {
                        action
                            .failure_state(true)
                            .or_else(|| action.wait_state(true))
                    })
                    .or_else(|| compaction.as_ref().map(|activity| activity.0))
                    .unwrap_or_else(|| review_state(command, questions))
            };
            if ticket.status == TicketState::ValidationReviewFailed {
                if let Some(command) = &command {
                    ticket.routing_note = validation::review_failure(
                        command,
                        "Die Reviewer-Ausführung ist fehlgeschlagen.",
                    );
                }
            } else if previous == TicketState::ValidationReviewFailed {
                ticket.routing_note.clear();
            }
            if resolved_blocker(previous, ticket.status) {
                ticket.routing_note.clear();
            }
            if let Some(activity) = compaction.filter(|activity| ticket.status == activity.0) {
                ticket.routing_note = activity.1;
            }
            if !questions.needs_reply
                && recovery.is_some_and(|action| {
                    action
                        .failure_state(true)
                        .or_else(|| action.wait_state(true))
                        .is_some()
                })
            {
                if let Some(detail) = command.as_ref().and_then(|c| c.agent_progress.as_ref()) {
                    ticket.routing_note = detail.summary.clone();
                }
            }
        }
        return Ok(());
    }
    if ticket.status == TicketState::TargetMainConfirmed {
        let source: Option<String> = tx
            .query_row(
                "SELECT COALESCE(a.merge_source,parent.merge_source,
            a.approved_publication_source,c.id) FROM commands c
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent WHERE c.id=$1",
                [ticket.execution_command.map(|id| id.to_string())],
                |r| r.get(0),
            )
            .optional()?;
        let integration = source
            .map(|id| id.parse().map_err(|_| StoreError::Internal))
            .transpose()?
            .map(|id| project_integrations::intent_entry(tx, id))
            .transpose()?
            .flatten();
        ticket.status = if integration
            .as_ref()
            .is_some_and(factory_protocol::project_sync::Integration::factory_integrated)
        {
            TicketState::TargetMainConfirmed
        } else {
            ticket.routing_note="Der gespeicherte Arbeitsstand wird in den Factory-Stand integriert; vorhandene Ergebnisse bleiben erhalten.".into();
            TicketState::TargetMainPending
        };
        return Ok(());
    }
    let Some(command) = ticket.execution_command else {
        return Ok(());
    };
    let eligible = ticket.status.is_discussion()
        || ticket.status.is_execution_recovery()
        || matches!(
            ticket.status,
            TicketState::InProgress
                | TicketState::ImplementationPreparing
                | TicketState::ImplementationStarting
                | TicketState::ImplementationNeedsReply
                | TicketState::ImplementationNeedsApproval
                | TicketState::ImplementationWaitingRunner
                | TicketState::ManualHeld
                | TicketState::HandoffPending
                | TicketState::ImplementationSaving
                | TicketState::ExecutionWaitingCapacity
        );
    if !eligible {
        return Ok(());
    }
    let resolved = resolve(command)?;
    let command = resolved.as_ref();
    let discussion =
        command.agent_spec.as_ref().is_some_and(|s| s.discussion) || ticket.status.is_discussion();
    let questions = reply_status(tx, command.id)?;
    if !questions.needs_reply {
        if let Some(activity) = pause_activity(tx, command, false)? {
            ticket.status = activity.0;
            ticket.routing_note = activity.1;
            return Ok(());
        }
    }
    let phase = command
        .agent_progress
        .as_ref()
        .map(|progress| progress.phase)
        .or_else(|| match &command.result {
            Some(CommandOutput::Agent { agent }) => Some(agent.phase),
            _ => None,
        });
    let awaiting_runner = command.state == CommandState::Accepted
        && matches!(phase, Some(AgentPhase::Unknown | AgentPhase::Interrupted));
    let recovery = recovery_action(tx, command.id)?;
    let (manually_held, handoff_pending): (bool, bool) = tx.query_row(
        "SELECT
        count(*) FILTER(WHERE review_source IS NULL)>0,count(*) FILTER(WHERE review_source=$3)>0
        FROM manual_sessions WHERE stream_id=$1 AND ticket_id=$2 AND held=1",
        params![
            command.stream_id.to_string(),
            ticket.id.to_string(),
            command.id.to_string()
        ],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let followup_queued = (manually_held || handoff_pending)
        && matches!(
            command.state,
            CommandState::Succeeded | CommandState::Failed
        )
        && manual_sessions::has_deferred(tx, command.session_root())?;
    let compaction = compaction_activity(tx, command, false)?;
    ticket.status = if questions.needs_reply {
        match (discussion, questions.needs_approval) {
            (true, true) => TicketState::DiscussionNeedsApproval,
            (false, true) => TicketState::ImplementationNeedsApproval,
            (true, false) => TicketState::DiscussionNeedsReply,
            (false, false) => TicketState::ImplementationNeedsReply,
        }
    } else if command.state == CommandState::Accepted && recovery.is_some() {
        let action = recovery.unwrap();
        if action
            .failure_state(false)
            .or_else(|| action.wait_state(false))
            .is_some()
        {
            if let Some(detail) = command.agent_progress.as_ref() {
                ticket.routing_note = detail.summary.clone();
            }
        }
        recovery_state(action)
    } else if let Some(activity) = &compaction {
        activity.0
    } else if awaiting_runner {
        if discussion {
            TicketState::DiscussionWaitingRunner
        } else {
            TicketState::ImplementationWaitingRunner
        }
    } else if handoff_pending && !followup_queued {
        let confirmed = command.state == CommandState::Succeeded
            && agent_handoff::handoff_answered(tx, command.id)?;
        let next = agent_handoff::pending_status(command, confirmed);
        ticket.routing_note = if next == TicketState::SnapshotRetry {
            SNAPSHOT_RETRY_NOTE.into()
        } else {
            String::new()
        };
        next
    } else if followup_queued
        && !scheduler::capacity_available(tx, ticket.project_id, Some(command.stream_id))?
    {
        ticket.routing_note = TicketState::ExecutionWaitingCapacity
            .explanation(true)
            .into();
        TicketState::ExecutionWaitingCapacity
    } else if discussion && command.kind == CommandKind::PrepareWorkspace {
        // A prepared checkout is not a completed native discussion turn.
        if command.state == CommandState::Failed {
            TicketState::RecoveryQueued
        } else {
            TicketState::DiscussionPreparing
        }
    } else if discussion {
        match command.state {
            CommandState::Pending => TicketState::DiscussionPreparing,
            CommandState::Accepted => TicketState::DiscussionRunning,
            CommandState::Succeeded => TicketState::DiscussionNeedsDecision,
            CommandState::Failed => {
                // A proven unsent continuation leaves the last completed
                // discussion intact. It is not an uncertain native execution.
                let unsent:bool=tx.query_row("SELECT EXISTS(SELECT 1
                    FROM command_results result JOIN command_agents a ON a.command_id=result.command_id
                    JOIN commands previous ON previous.id=a.continuation_previous
                    WHERE result.command_id=$1 AND previous.state='succeeded'
                      AND (result.unsent_continuation OR result.workspace_identity_failed))",
                    [command.id.to_string()],|r|r.get(0))?;
                if unsent {
                    TicketState::DiscussionNeedsDecision
                } else {
                    TicketState::DiscussionWaitingRunner
                }
            }
        }
    } else if manually_held
        && command.state == CommandState::Failed
        && session_stopped_without_result(&command.result)
        && tasks::stopped_recovery_blocked(tx, command)?
    {
        ticket.routing_note =
            "Session auf Nutzerauftrag gestoppt; wartet auf einen neuen Prompt.".into();
        TicketState::ManualHeld
    } else {
        implementation_state(command.kind, command.state, manually_held, followup_queued)
    };
    if resolved_blocker(previous, ticket.status) {
        ticket.routing_note.clear();
    }
    if let Some(activity) = compaction.filter(|activity| ticket.status == activity.0) {
        ticket.routing_note = activity.1;
    }
    Ok(())
}

fn resolved_blocker(previous: TicketState, current: TicketState) -> bool {
    if previous.is_session_operation()
        && !current.is_session_operation()
        && current.pill_status() != "error"
    {
        return true;
    }
    previous != current
        && (matches!(previous.pill_status(), "technical" | "error")
            || previous.is_session_operation())
        && !current.is_session_operation()
        && (current.pill_status() == "working" || current.permits("answer"))
}

fn pause_operation(state: PauseState, review: bool) -> Option<TicketState> {
    Some(match (state, review) {
        (PauseState::Requested | PauseState::InterruptUnverified, false) => {
            TicketState::ExecutionPausing
        }
        (PauseState::Requested | PauseState::InterruptUnverified, true) => {
            TicketState::ValidationPausing
        }
        (
            PauseState::HeldBeforeExecution | PauseState::Frozen | PauseState::SessionInterrupted,
            false,
        ) => TicketState::ExecutionPaused,
        (
            PauseState::HeldBeforeExecution | PauseState::Frozen | PauseState::SessionInterrupted,
            true,
        ) => TicketState::ValidationPaused,
        (PauseState::ResumeRequested, false) => TicketState::ExecutionResuming,
        (PauseState::ResumeRequested, true) => TicketState::ValidationResuming,
        (PauseState::Released, _) => return None,
    })
}

fn compaction_operation(state: CompactionState, review: bool) -> Option<TicketState> {
    Some(match (state, review) {
        (CompactionState::Requested, false) => TicketState::ExecutionCompactionQueued,
        (CompactionState::Requested, true) => TicketState::ValidationCompactionQueued,
        (CompactionState::Admitted | CompactionState::Running, false) => {
            TicketState::ExecutionCompacting
        }
        (CompactionState::Admitted | CompactionState::Running, true) => {
            TicketState::ValidationCompacting
        }
        (CompactionState::Unknown, false) => TicketState::ExecutionCompactionReconciling,
        (CompactionState::Unknown, true) => TicketState::ValidationCompactionReconciling,
        _ => return None,
    })
}

fn pause_activity(
    tx: &Transaction<'_>,
    command: &RunnerCommand,
    review: bool,
) -> Result<Option<(TicketState, String)>> {
    if recovery_action(tx, command.id)? == Some(AgentRecoveryAction::ControlFailure) {
        return Ok(None);
    }
    let control = super::controls::load(tx, command.stream_id)?.filter(|control| {
        (control.command_id.is_none() || control.command_id == Some(command.id))
            && (matches!(
                command.state,
                CommandState::Pending | CommandState::Accepted
            ) || control.state == PauseState::SessionInterrupted)
    });
    Ok(control.and_then(|control| {
        pause_operation(control.state, review).map(|state| (state, control.summary))
    }))
}

fn compaction_activity(
    tx: &Transaction<'_>,
    command: &RunnerCommand,
    review: bool,
) -> Result<Option<(TicketState, String)>> {
    if command.state != CommandState::Accepted {
        return Ok(None);
    }
    Ok(
        super::compaction::latest(tx, command.id)?.and_then(|compaction| {
            compaction_operation(compaction.state, review).map(|state| (state, compaction.summary))
        }),
    )
}

pub(super) fn implementation_state(
    kind: CommandKind,
    state: CommandState,
    manually_held: bool,
    followup_queued: bool,
) -> TicketState {
    match (kind, state) {
        (_, CommandState::Failed) => TicketState::RecoveryQueued,
        (CommandKind::PrepareWorkspace, _) => TicketState::ImplementationPreparing,
        (_, CommandState::Pending) => TicketState::ImplementationStarting,
        (_, CommandState::Succeeded) if followup_queued => TicketState::ImplementationStarting,
        // A follow-up's internal scheduling fence is not user ownership.
        // Archive/snapshot settlement releases it automatically.
        (_, CommandState::Succeeded) if manually_held => TicketState::InProgress,
        _ => TicketState::InProgress,
    }
}

fn recovery_action(
    tx: &Transaction<'_>,
    command: CommandId,
) -> Result<Option<AgentRecoveryAction>> {
    let action: Option<String> = tx
        .query_row(
            "SELECT action FROM command_recovery_actions WHERE command_id=$1",
            [command.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    action
        .map(|a| {
            serde_json::from_value(serde_json::Value::String(a)).map_err(|_| StoreError::Internal)
        })
        .transpose()
}

fn recovery_state(action: AgentRecoveryAction) -> TicketState {
    if let Some(state) = action.failure_state(false) {
        return state;
    }
    if let Some(state) = action.wait_state(false) {
        return state;
    }
    match action {
        AgentRecoveryAction::ReconnectOpenCode => TicketState::ExecutionReconnecting,
        AgentRecoveryAction::RestoreSession => TicketState::ExecutionRestoringSession,
        AgentRecoveryAction::DeliverPrompt => TicketState::ExecutionDeliveringPrompt,
        AgentRecoveryAction::DeliverFollowup => TicketState::ExecutionDeliveringFollowup,
        AgentRecoveryAction::ModelMissing => TicketState::ExecutionModelMissing,
        AgentRecoveryAction::ModelMismatch => TicketState::ExecutionModelMismatch,
        AgentRecoveryAction::WaitForSession => TicketState::ExecutionWaitingSession,
        AgentRecoveryAction::WaitForPromptReceipt => TicketState::ExecutionWaitingPromptReceipt,
        AgentRecoveryAction::WaitForRuntime => TicketState::ExecutionWaitingRuntime,
        _ => unreachable!("Failure actions are handled before transient operations"),
    }
}

#[derive(Clone, Copy, Default)]
struct ReplyStatus {
    needs_reply: bool,
    submitted: bool,
    needs_approval: bool,
}

fn reply_status(tx: &Transaction<'_>, command: CommandId) -> Result<ReplyStatus> {
    Ok(tx.query_row(
        "SELECT
        COALESCE(bool_or(q.state IN ('pending','rejected')), false),
        COALESCE(bool_or(q.state IN ('answer_queued','answered')
             OR (q.state='unknown' AND q.answer_request IS NOT NULL)), false),
        COALESCE(bool_or(q.kind='permission' AND q.state IN ('pending','rejected')), false)
        FROM questions q WHERE q.command_id=$1
        AND NOT EXISTS(SELECT 1 FROM question_native n WHERE n.question_id=q.id
            AND n.permission_action=convert_to($2,'UTF8'))",
        params![command.to_string(), FACTORY_HANDOFF_ACTION],
        |r| {
            Ok(ReplyStatus {
                needs_reply: r.get(0)?,
                submitted: r.get(1)?,
                needs_approval: r.get(2)?,
            })
        },
    )?)
}

fn review_state(command: Option<&RunnerCommand>, questions: ReplyStatus) -> TicketState {
    let Some(command) = command else {
        return TicketState::ValidationQueued;
    };
    if questions.needs_reply && command.state == CommandState::Accepted {
        return if questions.needs_approval {
            TicketState::ValidationNeedsApproval
        } else {
            TicketState::ValidationNeedsReply
        };
    }
    let phase = command.agent_progress.as_ref().map(|p| p.phase);
    match (command.state, phase) {
        (CommandState::Failed, _) | (_, Some(AgentPhase::Failed)) => {
            TicketState::ValidationReviewFailed
        }
        (CommandState::Succeeded, _) => TicketState::ValidationFinalizing,
        (CommandState::Pending, _) => TicketState::ValidationQueued,
        // The Runner may still report WaitingInput after the Factory saved the answer.
        (_, Some(AgentPhase::WaitingInput)) if !questions.submitted => {
            TicketState::ValidationNeedsReply
        }
        (_, Some(AgentPhase::Running | AgentPhase::WaitingInput)) => TicketState::Validating,
        (_, Some(AgentPhase::Unknown | AgentPhase::Interrupted)) => {
            TicketState::ValidationRecovering
        }
        (_, Some(AgentPhase::Finalizing | AgentPhase::Succeeded)) => {
            TicketState::ValidationFinalizing
        }
        _ => TicketState::ValidationStarting,
    }
}

/// Integration and destination receipts change the originating intent in the
/// SAME transaction. Never called by readers or by a state-repair poller.
pub(super) fn integration_transition(
    tx: &Transaction<'_>,
    project: ProjectId,
    sequence: u64,
) -> Result<()> {
    let row = project_integrations::entry(tx, project, sequence)?;
    let Some(source) = row.command else {
        return Ok(());
    };
    let (row, state) =
        project_integrations::intent_progress(tx, source)?.ok_or(StoreError::Internal)?;
    apply_integration_transition(tx, project, source, &row, state)
}

pub(super) fn integration_bug(
    tx: &Transaction<'_>,
    project: ProjectId,
    sequence: u64,
    detail: &str,
) -> Result<()> {
    let mut row = project_integrations::entry(tx, project, sequence)?;
    let Some(source) = row.command.filter(|_| !row.factory_integrated()) else {
        return Ok(());
    };
    row.delivery_reason = Some(detail.into());
    row.blocker = Some("database_bug".into());
    let state = integration_state(&row);
    apply_integration_transition(tx, project, source, &row, state)
}

fn apply_integration_transition(
    tx: &Transaction<'_>,
    project: ProjectId,
    source: CommandId,
    row: &factory_protocol::project_sync::Integration,
    state: TicketState,
) -> Result<()> {
    let ids=tx.prepare("SELECT t.id, c.state, a.role, a.direct_merge_prompt
        FROM tickets t JOIN commands c ON c.id=t.execution_command
        LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
        WHERE t.project_id=$1 AND COALESCE(a.merge_source,parent.merge_source,
            a.approved_publication_source,c.id)=$2
         AND t.status IN ('integration_queued','integration_retry','integration_agent_merge','integration_checkout_blocked',
           'integration_check_queued','integration_check_preparing','integration_check_running',
           'integration_repair_queued','integration_repair_running',
           'integration_checkout_resume','target_main_pending',
           'target_main_confirmed','legacy_factory_confirmed','validation_git_failure',
            'integration_model_problem','integration_failure','integration_bug','integration_reconnecting')
        AND NOT t.draft
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)")?
        .query_map(params![project.to_string(),source.to_string()],|r|Ok((r.get::<_,String>(0)?,
            r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<bool>>(3)?.unwrap_or(false))))?
        .collect::<pg::Result<Vec<_>>>()?;
    for (raw, command, role, direct) in ids {
        // The integration receipt can precede the runner result. In that case
        // work::complete records command success and then sets publication state.
        if awaiting_merge_result(state, &command, role.as_deref(), direct) {
            continue;
        }
        let mut ticket =
            relational::load_ticket(tx, raw.parse().map_err(|_| StoreError::Internal)?)?;
        let note = integration_note(row, state);
        if ticket.status != state || ticket.routing_note != note {
            ticket.status = state;
            ticket.routing_note = note;
            scheduler::save_ticket(tx, &mut ticket)?;
        }
        if row.blocker.is_some() {
            desktop::require_intent_attention(tx, &ticket, &ticket.routing_note)?;
        }
    }
    Ok(())
}

fn awaiting_merge_result(
    state: TicketState,
    command: &str,
    role: Option<&str>,
    direct: bool,
) -> bool {
    state == TicketState::TargetMainConfirmed
        && matches!(command, "pending" | "accepted")
        && (role == Some(APPROVED_PUBLICATION_ROLE) || role == Some(MERGER_ROLE) && direct)
}

fn integration_note(
    row: &factory_protocol::project_sync::Integration,
    state: TicketState,
) -> String {
    if state == TicketState::TargetMainConfirmed {
        INTEGRATION_CONFIRMED_NOTE.into()
    } else {
        row.delivery_reason
            .clone()
            .unwrap_or_else(|| state.explanation(true).into())
    }
}

pub(super) fn candidate_note(
    state: TicketState,
    check: Option<&str>,
    oid: &str,
    runner: Option<&str>,
    exit: Option<i32>,
) -> String {
    let short = oid.chars().take(12).collect::<String>();
    let mut detail = format!("{} Prüfstand: {short}.", state.explanation(true));
    if let Some(name) = runner.filter(|_| {
        check != Some("queued")
            && !matches!(
                state,
                TicketState::IntegrationCheckPreparing | TicketState::IntegrationCheckRunning
            )
    }) {
        detail.push_str(&format!(" Runner: {name}."));
    }
    match (check, exit) {
        (Some("interrupted"), _) => detail.push_str(" Die Prüfung wurde unterbrochen."),
        (Some("script_error"), _) => detail.push_str(" Fehler im Validierungsskript."),
        (Some("failed"), Some(code)) => detail.push_str(&format!(" Exit-Code: {code}.")),
        (Some("succeeded"), _) => detail.push_str(" Die Prüfung dieses Stands war erfolgreich."),
        _ => {}
    }
    detail
}

pub(super) fn candidate_state(
    row: &factory_protocol::project_sync::Integration,
    check: Option<&str>,
    started: bool,
    merger: Option<&str>,
) -> TicketState {
    use factory_protocol::project_sync::IntegrationStatus;
    if row.status == IntegrationStatus::Proposed && row.blocker.is_none() {
        match check {
            Some("queued") => return TicketState::IntegrationCheckQueued,
            Some("running") if started => return TicketState::IntegrationCheckRunning,
            Some("running") => return TicketState::IntegrationCheckPreparing,
            Some("failed" | "script_error" | "interrupted") => {
                return if merger == Some("accepted") {
                    TicketState::IntegrationRepairRunning
                } else {
                    TicketState::IntegrationRepairQueued
                };
            }
            _ => {}
        }
    }
    integration_state(row)
}

pub(super) fn integration_state(row: &factory_protocol::project_sync::Integration) -> TicketState {
    use factory_protocol::project_sync::IntegrationStatus;
    // Checks record the first complete candidate; publication records the final
    // candidate after concurrent main changes or automatic repair. Only the
    // atomic main receipt completes the Intent, never equality with the checked
    // commit and never an individual device's delivery receipt.
    if row.factory_integrated() {
        TicketState::TargetMainConfirmed
    } else if row.status == IntegrationStatus::Integrated {
        TicketState::TargetMainPending
    } else {
        match row.blocker.as_deref() {
            Some("database_bug") => TicketState::IntegrationBug,
            Some("git_failed") => TicketState::ValidationGitFailure,
            Some("model_missing" | "claude_agent_unconfigured") => {
                TicketState::IntegrationModelProblem
            }
            Some("agent_failed") => TicketState::IntegrationQueued,
            Some("execution_idle" | "internal_failure" | "workspace_failed") => {
                TicketState::IntegrationFailure
            }
            Some("opencode_unavailable" | "archive_failed" | "prompt_unconfirmed") => {
                TicketState::IntegrationReconnecting
            }
            Some(_) => TicketState::IntegrationFailure,
            None if row.working && row.status == IntegrationStatus::Conflict => {
                TicketState::IntegrationAgentMerge
            }
            None if row.working => TicketState::IntegrationRetry,
            None => TicketState::IntegrationQueued,
        }
    }
}

/// Generated, pure SQL contract for lifecycle predicates. It stores no data,
/// parses no notes and is indexed for the scheduler's project-scoped queries.
pub(super) fn lifecycle_sql() -> String {
    let cases = TicketState::ALL
        .iter()
        .map(|state| {
            format!(
                "WHEN '{}' THEN '{}'",
                state.code(),
                state.lifecycle().code()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let attention = TicketState::ALL
        .iter()
        .filter(|state| state.requires_attention())
        .map(|state| format!("'{}'", state.code()))
        .collect::<Vec<_>>()
        .join(",");
    // CASE already maps NULL to NULL. STRICT prevents PostgreSQL from
    // inlining a CASE expression and invokes the SQL executor for each row.
    format!(
        "CREATE OR REPLACE FUNCTION factory_intent_lifecycle(value text) RETURNS text
        LANGUAGE sql IMMUTABLE CALLED ON NULL INPUT PARALLEL SAFE AS $contract$
          SELECT CASE value {cases} ELSE NULL END $contract$;
        CREATE OR REPLACE FUNCTION factory_intent_needs_attention(value text) RETURNS boolean
        LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $contract$
          SELECT value IN ({attention}) $contract$;"
    )
}

fn contract_signature() -> String {
    let codes = TicketState::ALL
        .iter()
        .map(|state| state.code())
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "yoloforge:intent-contract:{:x}",
        Sha256::digest(format!("{codes}\n{}", lifecycle_sql()).as_bytes())
    )
}

fn contract_needs_refresh(installed: Option<&str>) -> bool {
    installed != Some(contract_signature().as_str())
}

/// State additions are not necessarily accompanied by a structural migration.
/// Check the installed contract on every open, before admitting any work. The
/// marker belongs to the actual constraint, so dropping it invalidates the marker.
/// Unchanged startups do not rebuild constraints or lifecycle indexes.
pub(super) fn ensure_contract(tx: &Transaction<'_>) -> Result<()> {
    let installed: Option<String> = tx
        .query_row(
            "SELECT obj_description(c.oid,'pg_constraint')
        FROM pg_constraint c WHERE c.conrelid='tickets'::regclass
            AND c.conname='tickets_status_check'",
            [],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    refresh_contract(installed.as_deref(), || install_contract(tx))
}

fn refresh_contract(installed: Option<&str>, install: impl FnOnce() -> Result<()>) -> Result<()> {
    if contract_needs_refresh(installed) {
        install()?;
    }
    Ok(())
}

pub(super) fn install_contract(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(&lifecycle_sql())?;
    tx.execute_batch(&contract_sql()).map_err(|error| {
        eprintln!("Canonical state contract: {error:?}");
        StoreError::Internal
    })?;
    Ok(())
}

fn contract_sql() -> String {
    let codes = TicketState::ALL
        .iter()
        .map(|state| format!("'{}'", state.code()))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "
        SET CONSTRAINTS ALL IMMEDIATE;
        DROP INDEX IF EXISTS tickets_project_lifecycle;
        DROP INDEX IF EXISTS tickets_execution_lifecycle;
        ALTER TABLE tickets DROP CONSTRAINT IF EXISTS tickets_status_check;
        ALTER TABLE tickets ADD CONSTRAINT tickets_status_check CHECK(status IN ({codes}));
        COMMENT ON CONSTRAINT tickets_status_check ON tickets IS '{}';
        CREATE INDEX tickets_project_lifecycle ON tickets
            (project_id,factory_intent_lifecycle(status),created_ms,id);
        CREATE INDEX tickets_execution_lifecycle ON tickets
            (execution_command,factory_intent_lifecycle(status));
        SET CONSTRAINTS ALL DEFERRED;",
        contract_signature()
    )
}

#[cfg(test)]
#[path = "../../tests/unit/store/intent_state/tests.rs"]
mod tests;
