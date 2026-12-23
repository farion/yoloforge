//! Canonical state transitions. No diagnostic text is ever consulted here.
use super::*;

/// Update only tickets assigned to this command, in the caller's business
/// transaction. Question and command writes call this, never a polling repair.
pub(super) fn observe(tx: &Transaction<'_>, command: CommandId) -> Result<()> {
    let rows=tx.prepare("SELECT t.id FROM tickets t WHERE t.execution_command=$1
        AND factory_intent_lifecycle(t.status)='in_progress'
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)")?
        .query_map([command.to_string()],|r|r.get::<_,String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    for raw in rows {
        let mut ticket=relational::load_ticket(tx,raw.parse().map_err(|_|StoreError::Internal)?)?;
        let previous=ticket.status;
        let previous_detail=ticket.routing_note.clone();
        refine(tx,&mut ticket)?;
        if ticket.status!=previous || ticket.routing_note!=previous_detail { scheduler::save_ticket(tx,&mut ticket)?; }
    }
    let rows=tx.prepare("SELECT t.id FROM tickets t JOIN validations v ON v.ticket_id=t.id
        WHERE v.reviewer_id=$1 AND v.retired=0 AND v.source_id=t.execution_command
          AND factory_intent_lifecycle(t.status)='validating'
          AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)")?
        .query_map([command.to_string()],|r|r.get::<_,String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    for raw in rows {
        let mut ticket=relational::load_ticket(tx,raw.parse().map_err(|_|StoreError::Internal)?)?;
        let previous=ticket.status;
        let previous_detail=ticket.routing_note.clone();
        refine(tx,&mut ticket)?;
        if ticket.status!=previous || ticket.routing_note!=previous_detail { scheduler::save_ticket(tx,&mut ticket)?; }
    }
    Ok(())
}

pub(super) fn refine(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    let previous=ticket.status;
    // `draft` is a legacy transport projection, never an independent state.
    ticket.draft=ticket.status==TicketState::Draft;
    if ticket.status==TicketState::Draft {return Ok(());}
    if ticket.status.lifecycle()==TicketState::Validating {
        let reviewer:Option<String>=tx.query_row("SELECT reviewer_id FROM validations
            WHERE ticket_id=$1 AND source_id=$2 AND retired=0",
            params![ticket.id.to_string(),ticket.execution_command.map(|id|id.to_string())],
            |r|r.get(0)).optional()?;
        let command=reviewer.map(|id|id.parse().map_err(|_|StoreError::Internal))
            .transpose()?.map(|id|command_storage::load(tx,id)).transpose()?;
        if let Some(activity)=command.as_ref().map(|command|pause_activity(tx,command,true)).transpose()?.flatten() {
            ticket.status=activity.0;
            ticket.routing_note=activity.1;
            return Ok(());
        }
        if command.is_some() || !matches!(ticket.status,TicketState::ValidationManualQueued
            |TicketState::ValidationModelProblem|TicketState::ValidationTokenLimit|TicketState::ValidationBlocked) {
            let questions=match &command {
                Some(command)=>reply_status(tx,command.id)?,
                None=>ReplyStatus::default(),
            };
            let recovery = command.as_ref().filter(|command|command.state==CommandState::Accepted)
                .map(|command| recovery_action(tx, command.id)).transpose()?.flatten();
            let compaction=command.as_ref().map(|command|compaction_activity(tx,command,true)).transpose()?.flatten();
            ticket.status=if questions.needs_reply {review_state(command.as_ref(),questions)}
                else {recovery.and_then(|action|action.failure_state(true).or_else(||action.wait_state(true)))
                    .or_else(||compaction.as_ref().map(|activity|activity.0))
                    .unwrap_or_else(||review_state(command.as_ref(),questions))};
            if resolved_blocker(previous,ticket.status) {ticket.routing_note.clear();}
            if let Some(activity)=compaction.filter(|activity|ticket.status==activity.0) {
                ticket.routing_note=activity.1;
            }
            if !questions.needs_reply && recovery.is_some_and(|action|action.failure_state(true).or_else(||action.wait_state(true)).is_some()) {
                if let Some(detail)=command.as_ref().and_then(|c|c.agent_progress.as_ref()) {
                    ticket.routing_note=detail.summary.clone();
                }
            }
        }
        return Ok(());
    }
    if ticket.status==TicketState::TargetMainConfirmed {
        let source:Option<String>=tx.query_row("SELECT COALESCE(a.merge_source,parent.merge_source,
            a.approved_publication_source,c.id) FROM commands c
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent WHERE c.id=$1",
            [ticket.execution_command.map(|id|id.to_string())],|r|r.get(0)).optional()?;
        let integration=source.map(|id|id.parse().map_err(|_|StoreError::Internal))
            .transpose()?.map(|id|project_integrations::intent_entry(tx,id)).transpose()?.flatten();
        ticket.status=if integration.as_ref().is_some_and(factory_protocol::project_sync::Integration::factory_integrated) {
            TicketState::TargetMainConfirmed
        } else {
            ticket.routing_note="Der gespeicherte Arbeitsstand wird in den Factory-Stand integriert; vorhandene Ergebnisse bleiben erhalten.".into();
            TicketState::TargetMainPending
        };
        return Ok(());
    }
    let Some(command)=ticket.execution_command else {return Ok(());};
    let eligible=ticket.status.is_discussion() || ticket.status.is_execution_recovery() || matches!(ticket.status,
        TicketState::InProgress|TicketState::ImplementationPreparing|TicketState::ImplementationStarting
        |TicketState::ImplementationNeedsReply|TicketState::ImplementationNeedsApproval|TicketState::ImplementationWaitingRunner|TicketState::ManualHeld|TicketState::HandoffPending|TicketState::ExecutionWaitingCapacity);
    if !eligible {return Ok(());}
    let command=command_storage::load(tx,command)?;
    if let Some(activity)=pause_activity(tx,&command,false)? {
        ticket.status=activity.0;
        ticket.routing_note=activity.1;
        return Ok(());
    }
    let discussion=command.agent_spec.as_ref().is_some_and(|s|s.discussion)
        || ticket.status.is_discussion();
    let questions=reply_status(tx,command.id)?;
    let phase=command.agent_progress.as_ref().map(|progress|progress.phase)
        .or_else(||match &command.result {Some(CommandOutput::Agent {agent})=>Some(agent.phase),_=>None});
    let awaiting_runner=command.state==CommandState::Accepted
        && matches!(phase,Some(AgentPhase::Unknown|AgentPhase::Interrupted));
    let recovery=recovery_action(tx,command.id)?;
    let manually_held:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM manual_sessions
        WHERE stream_id=$1 AND ticket_id=$2 AND held=1 AND review_source IS NULL)",
         params![command.stream_id.to_string(),ticket.id.to_string()],|r|r.get(0))?;
    let handoff_pending:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM manual_sessions
        WHERE stream_id=$1 AND ticket_id=$2 AND held=1 AND review_source=$3)",
        params![command.stream_id.to_string(),ticket.id.to_string(),command.id.to_string()],|r|r.get(0))?;
    let followup_queued = manually_held && command.state == CommandState::Succeeded
        && manual_sessions::has_deferred(tx, command.session_root())?;
    let compaction=compaction_activity(tx,&command,false)?;
    ticket.status=if questions.needs_reply {
        match (discussion,questions.needs_approval) {
            (true,true)=>TicketState::DiscussionNeedsApproval,
            (false,true)=>TicketState::ImplementationNeedsApproval,
            (true,false)=>TicketState::DiscussionNeedsReply,
            (false,false)=>TicketState::ImplementationNeedsReply,
        }
    } else if command.state==CommandState::Accepted && recovery.is_some() {
        let action=recovery.unwrap();
        if action.failure_state(false).or_else(||action.wait_state(false)).is_some() {
            if let Some(detail)=command.agent_progress.as_ref() {
                ticket.routing_note=detail.summary.clone();
            }
        }
        recovery_state(action)
    } else if let Some(activity)=&compaction {
        activity.0
    } else if awaiting_runner {
        if discussion {TicketState::DiscussionWaitingRunner} else {TicketState::ImplementationWaitingRunner}
    } else if handoff_pending {
        TicketState::HandoffPending
    } else if manually_held && !matches!(command.state,CommandState::Pending|CommandState::Accepted)
        && manual_sessions::has_deferred(tx,command.session_root())?
        && !scheduler::capacity_available(tx,ticket.project_id,Some(command.stream_id))? {
        ticket.routing_note=TicketState::ExecutionWaitingCapacity.explanation(true).into();
        TicketState::ExecutionWaitingCapacity
    } else if discussion && command.kind==CommandKind::PrepareWorkspace {
        // A prepared checkout is not a completed native discussion turn.
        if command.state==CommandState::Failed {TicketState::RecoveryQueued}
        else {TicketState::DiscussionPreparing}
    } else if discussion {
        match command.state {
            CommandState::Pending=>TicketState::DiscussionPreparing,
            CommandState::Accepted=>TicketState::DiscussionRunning,
            CommandState::Succeeded=>TicketState::DiscussionNeedsDecision,
            CommandState::Failed=>{
                // A proven unsent continuation leaves the last completed
                // discussion intact. It is not an uncertain native execution.
                let unsent:bool=tx.query_row("SELECT EXISTS(SELECT 1
                    FROM command_results result JOIN command_agents a ON a.command_id=result.command_id
                    JOIN commands previous ON previous.id=a.continuation_previous
                    WHERE result.command_id=$1 AND previous.state='succeeded'
                      AND (result.unsent_continuation OR result.workspace_identity_failed))",
                    [command.id.to_string()],|r|r.get(0))?;
                if unsent {TicketState::DiscussionNeedsDecision} else {TicketState::DiscussionWaitingRunner}
            },
        }
    } else if manually_held && command.state==CommandState::Failed
        && session_stopped_without_result(&command.result)
        && tasks::stopped_recovery_blocked(tx,&command)? {
        ticket.routing_note="Session auf Nutzerauftrag gestoppt; wartet auf einen neuen Prompt.".into();
        TicketState::ManualHeld
    } else {
        implementation_state(command.kind, command.state, manually_held, followup_queued)
    };
    if resolved_blocker(previous,ticket.status) {ticket.routing_note.clear();}
    if let Some(activity)=compaction.filter(|activity|ticket.status==activity.0) {
        ticket.routing_note=activity.1;
    }
    Ok(())
}

fn resolved_blocker(previous:TicketState,current:TicketState)->bool {
    if previous.is_session_operation() && !current.is_session_operation() && current.pill_status()!="error" {
        return true;
    }
    previous!=current && (matches!(previous.pill_status(),"technical"|"error") || previous.is_session_operation())
        && !current.is_session_operation()
        && (current.pill_status()=="working" || current.permits("answer"))
}

fn pause_operation(state:PauseState,review:bool)->Option<TicketState> {
    Some(match (state,review) {
        (PauseState::Requested|PauseState::InterruptUnverified,false)=>TicketState::ExecutionPausing,
        (PauseState::Requested|PauseState::InterruptUnverified,true)=>TicketState::ValidationPausing,
        (PauseState::HeldBeforeExecution|PauseState::Frozen|PauseState::SessionInterrupted,false)=>TicketState::ExecutionPaused,
        (PauseState::HeldBeforeExecution|PauseState::Frozen|PauseState::SessionInterrupted,true)=>TicketState::ValidationPaused,
        (PauseState::ResumeRequested,false)=>TicketState::ExecutionResuming,
        (PauseState::ResumeRequested,true)=>TicketState::ValidationResuming,
        (PauseState::Released,_)=>return None,
    })
}

fn compaction_operation(state:CompactionState,review:bool)->Option<TicketState> {
    Some(match (state,review) {
        (CompactionState::Requested,false)=>TicketState::ExecutionCompactionQueued,
        (CompactionState::Requested,true)=>TicketState::ValidationCompactionQueued,
        (CompactionState::Admitted|CompactionState::Running,false)=>TicketState::ExecutionCompacting,
        (CompactionState::Admitted|CompactionState::Running,true)=>TicketState::ValidationCompacting,
        (CompactionState::Unknown,false)=>TicketState::ExecutionCompactionReconciling,
        (CompactionState::Unknown,true)=>TicketState::ValidationCompactionReconciling,
        _=>return None,
    })
}

fn pause_activity(tx:&Transaction<'_>,command:&RunnerCommand,review:bool)->Result<Option<(TicketState,String)>> {
    if recovery_action(tx,command.id)?==Some(AgentRecoveryAction::ControlFailure) {return Ok(None);}
    let control=super::controls::load(tx,command.stream_id)?.filter(|control|
        (control.command_id.is_none() || control.command_id==Some(command.id))
            && (matches!(command.state,CommandState::Pending|CommandState::Accepted)
                || control.state==PauseState::SessionInterrupted));
    Ok(control.and_then(|control|pause_operation(control.state,review).map(|state|(state,control.summary))))
}

fn compaction_activity(tx:&Transaction<'_>,command:&RunnerCommand,review:bool)->Result<Option<(TicketState,String)>> {
    if command.state!=CommandState::Accepted {return Ok(None);}
    Ok(super::compaction::latest(tx,command.id)?.and_then(|compaction|
        compaction_operation(compaction.state,review).map(|state|(state,compaction.summary))))
}

pub(super) fn implementation_state(
    kind: CommandKind, state: CommandState, manually_held: bool, followup_queued: bool,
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

fn recovery_action(tx:&Transaction<'_>, command:CommandId)->Result<Option<AgentRecoveryAction>> {
    let action:Option<String>=tx.query_row("SELECT action FROM command_recovery_actions WHERE command_id=$1",
        [command.to_string()],|r|r.get(0)).optional()?;
    action.map(|a|serde_json::from_value(serde_json::Value::String(a))
        .map_err(|_|StoreError::Internal)).transpose()
}

fn recovery_state(action:AgentRecoveryAction)->TicketState {
    if let Some(state)=action.failure_state(false) { return state; }
    if let Some(state)=action.wait_state(false) { return state; }
    match action {
        AgentRecoveryAction::ReconnectOpenCode=>TicketState::ExecutionReconnecting,
        AgentRecoveryAction::RestoreSession=>TicketState::ExecutionRestoringSession,
        AgentRecoveryAction::DeliverPrompt=>TicketState::ExecutionDeliveringPrompt,
        AgentRecoveryAction::DeliverFollowup=>TicketState::ExecutionDeliveringFollowup,
        AgentRecoveryAction::ModelMissing=>TicketState::ExecutionModelMissing,
        AgentRecoveryAction::ModelMismatch=>TicketState::ExecutionModelMismatch,
        AgentRecoveryAction::WaitForSession=>TicketState::ExecutionWaitingSession,
        AgentRecoveryAction::WaitForPromptReceipt=>TicketState::ExecutionWaitingPromptReceipt,
        AgentRecoveryAction::WaitForRuntime=>TicketState::ExecutionWaitingRuntime,
        _=>unreachable!("Failure actions are handled before transient operations"),
    }
}

#[derive(Clone, Copy, Default)]
struct ReplyStatus {
    needs_reply: bool,
    submitted: bool,
    needs_approval: bool,
}

fn reply_status(tx: &Transaction<'_>, command: CommandId) -> Result<ReplyStatus> {
    Ok(tx.query_row("SELECT
        COALESCE(bool_or(q.state IN ('pending','rejected')), false),
        COALESCE(bool_or(q.state IN ('answer_queued','answered')
             OR (q.state='unknown' AND q.answer_request IS NOT NULL)), false),
        COALESCE(bool_or(q.kind='permission' AND q.state IN ('pending','rejected')), false)
        FROM questions q WHERE q.command_id=$1
        AND NOT EXISTS(SELECT 1 FROM question_native n WHERE n.question_id=q.id
            AND n.permission_action=convert_to($2,'UTF8'))",
        params![command.to_string(),FACTORY_HANDOFF_ACTION],|r|Ok(ReplyStatus {
            needs_reply:r.get(0)?, submitted:r.get(1)?,needs_approval:r.get(2)?,
        }))?)
}

fn review_state(command: Option<&RunnerCommand>, questions: ReplyStatus) -> TicketState {
    let Some(command)=command else {return TicketState::ValidationQueued;};
    if questions.needs_reply && questions.needs_approval
        && command.state==CommandState::Accepted {return TicketState::ValidationNeedsApproval;}
    let phase=command.agent_progress.as_ref().map(|p|p.phase);
    match (command.state,phase) {
        (CommandState::Failed,_)=>TicketState::ValidationRecovering,
        (CommandState::Succeeded,_)=>TicketState::ValidationFinalizing,
        (CommandState::Pending,_)=>TicketState::ValidationQueued,
        (_,Some(AgentPhase::Running|AgentPhase::WaitingInput)) if questions.needs_reply=>TicketState::ValidationNeedsReply,
        // The Runner may still report WaitingInput after the Factory saved the answer.
        (_,Some(AgentPhase::WaitingInput)) if !questions.submitted=>TicketState::ValidationNeedsReply,
        (_,Some(AgentPhase::Running|AgentPhase::WaitingInput))=>TicketState::Validating,
        (_,Some(AgentPhase::Unknown|AgentPhase::Interrupted|AgentPhase::Failed))=>TicketState::ValidationRecovering,
        (_,Some(AgentPhase::Finalizing|AgentPhase::Succeeded))=>TicketState::ValidationFinalizing,
        _=>TicketState::ValidationStarting,
    }
}

pub(super) fn migrate_reviews(tx: &Transaction<'_>) -> Result<()> {
    install_contract(tx)?;
    let ids=tx.prepare("SELECT id FROM tickets WHERE factory_intent_lifecycle(status)='validating'")?
        .query_map([],|r|r.get::<_,String>(0))?.collect::<pg::Result<Vec<_>>>()?;
    for id in ids {
        let mut ticket=relational::load_ticket(tx,id.parse().map_err(|_|StoreError::Internal)?)?;
        scheduler::save_ticket(tx,&mut ticket)?;
    }
    Ok(())
}

fn assigned_execution_state(status: TicketState, command: CommandState) -> Option<TicketState> {
    if !matches!(status, TicketState::ImplementationQueued | TicketState::WaitingSource | TicketState::WaitingRunner)
        || !matches!(command, CommandState::Pending | CommandState::Accepted) {
        return None;
    }
    Some(implementation_state(CommandKind::RunAgent, command, false, false))
}

/// One-time upgrade of continuations previously labelled as unassigned work.
/// Only the current scheduler-owned implementation may restore the state;
/// historical, discussion and completed commands never start an implementation.
pub(super) fn migrate_assigned_executions(tx: &Transaction<'_>) -> Result<()> {
    let tickets=relational::select_tickets(tx,
        "SELECT t.id FROM tickets t
         JOIN scheduler_runs r ON r.ticket_id=t.id AND r.agent_id=t.execution_command
         JOIN commands c ON c.id=t.execution_command AND c.stream_id=r.stream_id
         JOIN command_agents a ON a.command_id=c.id
         WHERE t.status IN ('implementation_queued','waiting_source','waiting_runner')
           AND NOT t.draft AND c.kind='run_agent' AND c.state IN ('pending','accepted')
           AND NOT a.read_only AND NOT a.discussion AND a.role=''
           AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)", [])?;
    for mut ticket in tickets {
        let command=command_storage::load(tx,ticket.execution_command.ok_or(StoreError::Internal)?)?;
        if let Some(state)=assigned_execution_state(ticket.status,command.state) {
            ticket.status=state;
            ticket.routing_note.clear();
            scheduler::save_ticket(tx,&mut ticket)?;
        }
    }
    Ok(())
}

/// Integration and destination receipts change the originating intent in the
/// SAME transaction. Never called by readers or by a state-repair poller.
pub(super) fn integration_transition(tx: &Transaction<'_>,project: ProjectId,sequence: u64) -> Result<()> {
    let row=project_integrations::entry(tx,project,sequence)?;
    let Some(source)=row.command else {return Ok(());};
    let row=project_integrations::intent_entry(tx,source)?.ok_or(StoreError::Internal)?;
    let state=integration_state(&row);
    let ids=tx.prepare("SELECT t.id FROM tickets t JOIN commands c ON c.id=t.execution_command
        LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
        WHERE t.project_id=$1 AND COALESCE(a.merge_source,parent.merge_source,
            a.approved_publication_source,c.id)=$2
         AND t.status IN ('integration_queued','integration_retry','integration_agent_merge','integration_checkout_blocked',
           'integration_checkout_resume','target_main_pending',
           'target_main_confirmed','legacy_factory_confirmed','validation_git_failure',
           'integration_model_problem','integration_failure','integration_reconnecting')
        AND NOT t.draft
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)")?
        .query_map(params![project.to_string(),source.to_string()],|r|r.get::<_,String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    for raw in ids {
        let mut ticket=relational::load_ticket(tx,raw.parse().map_err(|_|StoreError::Internal)?)?;
        let note=integration_note(&row,state);
        if ticket.status!=state || ticket.routing_note!=note {
            ticket.status=state;
            ticket.routing_note=note;
            scheduler::save_ticket(tx,&mut ticket)?;
        }
        if row.blocker.is_some() {desktop::require_intent_attention(tx,&ticket,&ticket.routing_note)?;}
    }
    Ok(())
}

fn integration_note(row:&factory_protocol::project_sync::Integration,state:TicketState)->String {
    if state==TicketState::TargetMainConfirmed {INTEGRATION_CONFIRMED_NOTE.into()}
    else {row.delivery_reason.clone().unwrap_or_else(||state.explanation(true).into())}
}

pub(super) fn integration_state(row:&factory_protocol::project_sync::Integration)->TicketState {
    use factory_protocol::project_sync::IntegrationStatus;
    if row.factory_integrated() {TicketState::TargetMainConfirmed}
    else if row.status==IntegrationStatus::Integrated {TicketState::TargetMainPending}
    else {
        match row.blocker.as_deref() {
            Some("git_failed")=>TicketState::ValidationGitFailure,
            Some("model_missing"|"claude_agent_unconfigured")=>TicketState::IntegrationModelProblem,
            Some("agent_failed")=>TicketState::IntegrationQueued,
            Some("execution_idle"|"internal_failure"|"workspace_failed")=>TicketState::IntegrationFailure,
            Some("opencode_unavailable"|"archive_failed"|"prompt_unconfirmed")=>TicketState::IntegrationReconnecting,
            Some(_)=>TicketState::IntegrationFailure,
             None if row.working && row.status==IntegrationStatus::Conflict=>TicketState::IntegrationAgentMerge,
             None if row.working=>TicketState::IntegrationRetry,
            None=>TicketState::IntegrationQueued,
        }
    }
}

/// Generated, pure SQL contract for lifecycle predicates. It stores no data,
/// parses no notes and is indexed for the scheduler's project-scoped queries.
pub(super) fn lifecycle_sql() -> String {
    let cases=TicketState::ALL.iter().map(|state|format!("WHEN '{}' THEN '{}'",
        state.code(),state.lifecycle().code())).collect::<Vec<_>>().join("\n");
    let attention=TicketState::ALL.iter().filter(|state|state.requires_attention())
        .map(|state|format!("'{}'",state.code())).collect::<Vec<_>>().join(",");
    format!("CREATE OR REPLACE FUNCTION factory_intent_lifecycle(value text) RETURNS text
        LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $contract$
          SELECT CASE value {cases} ELSE NULL END $contract$;
        CREATE OR REPLACE FUNCTION factory_intent_needs_attention(value text) RETURNS boolean
        LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $contract$
          SELECT value IN ({attention}) $contract$;")
}

pub(super) fn install_contract(tx: &Transaction<'_>) -> Result<()> {
    update_contract(tx, false)
}

fn contract_signature() -> String {
    let codes=TicketState::ALL.iter().map(|state|state.code()).collect::<Vec<_>>().join(",");
    format!("yoloforge:intent-contract:{:x}",Sha256::digest(format!("{codes}\n{}",lifecycle_sql()).as_bytes()))
}

fn contract_needs_refresh(installed: Option<&str>) -> bool {
    installed!=Some(contract_signature().as_str())
}

/// State additions are not necessarily accompanied by a structural migration.
/// Check the installed contract on every open, before admitting any work. The
/// marker belongs to the actual constraint, so dropping it invalidates the marker.
/// Unchanged startups do not rebuild constraints or lifecycle indexes.
pub(super) fn ensure_contract(tx: &Transaction<'_>) -> Result<()> {
    let installed:Option<String>=tx.query_row("SELECT obj_description(c.oid,'pg_constraint')
        FROM pg_constraint c WHERE c.conrelid='tickets'::regclass
            AND c.conname='tickets_status_check'",[],|r|r.get(0)).optional()?.flatten();
    if contract_needs_refresh(installed.as_deref()) {install_contract(tx)?;}
    Ok(())
}

fn update_contract(tx: &Transaction<'_>, classify_legacy: bool) -> Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS command_recovery_actions(
        command_id text PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
        action text NOT NULL CHECK(action IN ('reconnect_open_code','restore_session','deliver_prompt',
            'deliver_followup','model_missing','model_mismatch','wait_for_session','wait_for_prompt_receipt','wait_for_runtime')))")?;
    tx.execute_batch(&lifecycle_sql())?;
    tx.execute_batch(&contract_sql(classify_legacy)).map_err(|error| {
        eprintln!("Canonical state contract: {error:?}"); StoreError::Internal
    })?;
    Ok(())
}

fn contract_sql(classify_legacy: bool) -> String {
    let codes=TicketState::ALL.iter().map(|state|format!("'{}'",state.code()))
        .collect::<Vec<_>>().join(",");
    // Schema 86 must classify the original statuses before retiring the legacy code.
    let (legacy_code, normalize) = if classify_legacy { (",'blocked'", "") } else {
        ("", "UPDATE tickets SET status=CASE WHEN execution_command IS NULL THEN 'backlog'
                 ELSE 'recovery_queued' END,
             revision=revision+1
             WHERE status='blocked';")
    };
    format!("
        SET CONSTRAINTS ALL IMMEDIATE;
        DROP INDEX IF EXISTS tickets_project_lifecycle;
        DROP INDEX IF EXISTS tickets_execution_lifecycle;
        ALTER TABLE tickets DROP CONSTRAINT IF EXISTS tickets_status_check;
        {normalize}
        ALTER TABLE tickets ADD CONSTRAINT tickets_status_check CHECK(status IN ({codes}{legacy_code}));
        COMMENT ON CONSTRAINT tickets_status_check ON tickets IS '{}';
        CREATE INDEX tickets_project_lifecycle ON tickets
            (project_id,factory_intent_lifecycle(status),created_ms,id);
        CREATE INDEX tickets_execution_lifecycle ON tickets
            (execution_command,factory_intent_lifecycle(status));
        SET CONSTRAINTS ALL DEFERRED;",contract_signature())
}

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<()> {
    update_contract(tx, true)?;
    tx.execute_batch(include_str!("../../postgres/086_canonical_intent_state.sql")).map_err(|error| {
        eprintln!("Canonical state migration: {error:?}"); StoreError::Internal
    })?;
    install_contract(tx)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stateless_open_refreshes_stale_intent_contracts_without_rebuilding_current_ones() {
        assert!(contract_needs_refresh(None));
        assert!(contract_needs_refresh(Some("old-contract")));
        assert!(!contract_needs_refresh(Some(&contract_signature())));
        let lifecycle=lifecycle_sql();
        let constraint=contract_sql(false);
        let allowed=constraint.split_once("CHECK(status IN (").unwrap().1
            .split_once("));").unwrap().0.split(',')
            .map(|code|code.trim_matches('\'')).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(allowed,TicketState::ALL.iter().map(|state|state.code()).collect());
        assert!(allowed.contains("integration_agent_merge"));
        assert!(!allowed.contains("blocked"));
        assert!(constraint.contains(&format!("COMMENT ON CONSTRAINT tickets_status_check ON tickets IS '{}'",contract_signature())));
        for state in TicketState::ALL {
            assert!(lifecycle.contains(&format!("WHEN '{}' THEN '{}'",
                state.code(),state.lifecycle().code())));
        }
        assert!(lifecycle.contains("WHEN 'integration_agent_merge' THEN 'in_progress'"));
        // The check must run for already-upgraded databases too, not only
        // inside a migration that an older binary may already have applied.
        let startup=include_str!("../store.rs");
        let current=startup.split_once("anyhow::ensure!(version == SCHEMA_VERSION").unwrap().1;
        assert!(current.split_once("tx.commit()?").unwrap().0.contains("intent_state::ensure_contract(&tx)"));
    }

    #[test]
    fn stateless_internal_pause_and_compaction_operations_never_offer_manual_resume() {
        for review in [false,true] {
            let column=if review {TicketState::Validating.overview()} else {TicketState::InProgress.overview()};
            for pause in [PauseState::Requested,PauseState::InterruptUnverified,PauseState::ResumeRequested] {
                let state=pause_operation(pause,review).unwrap();
                assert_eq!(state.overview(),column);
                assert_eq!(state.pill_status(),"working");
                assert!(!state.permits("resume"));
            }
            for pause in [PauseState::Frozen,PauseState::HeldBeforeExecution,PauseState::SessionInterrupted] {
                let state=pause_operation(pause,review).unwrap();
                assert_eq!(state.overview(),column);
                assert_eq!(state.pill_status(),"technical");
                assert!(!state.requires_attention());
                assert!(!state.permits("resume"));
            }
            assert!(pause_operation(PauseState::Released,review).is_none());
            for (compaction,pill) in [(CompactionState::Requested,"technical"),
                (CompactionState::Admitted,"working"),(CompactionState::Running,"working"),
                (CompactionState::Unknown,"technical")] {
                let state=compaction_operation(compaction,review).unwrap();
                assert_eq!(state.overview(),column);
                assert_eq!(state.pill_status(),pill);
                assert!(!state.requires_attention());
            }
            for terminal in [CompactionState::Succeeded,CompactionState::Failed,CompactionState::Rejected,CompactionState::Aborted] {
                assert!(compaction_operation(terminal,review).is_none());
            }
        }
        assert!(resolved_blocker(TicketState::ExecutionPaused,TicketState::RecoveryQueued));
        assert!(resolved_blocker(TicketState::ValidationCompacting,TicketState::ValidationQueued));
        assert!(resolved_blocker(TicketState::ExecutionResuming,TicketState::InProgress));
    }

    #[test]
    fn stateless_resumed_work_and_questions_drop_the_previous_wait_or_error_cause() {
        for (previous,current) in [
            (TicketState::WaitingWorktree,TicketState::InProgress),
            (TicketState::ExecutionWaitingTurn,TicketState::InProgress),
            (TicketState::ValidationWaitingWorktree,TicketState::Validating),
            (TicketState::ValidationWaitingTurn,TicketState::ValidationNeedsApproval),
            (TicketState::InternalFailure,TicketState::ExecutionRestoringSession),
        ] {
            assert!(resolved_blocker(previous,current),"{previous:?} -> {current:?}");
        }
        assert!(!resolved_blocker(TicketState::InternalFailure,TicketState::InternalFailure));
        assert!(!resolved_blocker(TicketState::InProgress,TicketState::WaitingWorktree));
        assert!(!resolved_blocker(TicketState::WaitingWorktree,TicketState::PermissionDenied));
    }

    #[test]
    fn stateless_integration_distinguishes_git_from_agent_and_returns_to_git() {
        use factory_protocol::project_sync::{Integration,IntegrationStatus};
        let mut row=Integration {sequence:1,source:"intent".into(),command:Some(CommandId::new()),
            oid:"a".repeat(40),status:IntegrationStatus::Queued,base:None,resolution:None,result:None,
            target_confirmed:false,delivery_reason:None,merger_retry_available:false,working:true,blocker:None};
        for (stage,state,label) in [
            (IntegrationStatus::Queued,TicketState::IntegrationRetry,"Git Merge"),
            (IntegrationStatus::Conflict,TicketState::IntegrationAgentMerge,"Agent Merge"),
            (IntegrationStatus::Proposed,TicketState::IntegrationRetry,"Git Merge"),
        ] {
            row.status=stage;
            assert_eq!(integration_state(&row),state);
            assert_eq!(state.label_de(),label);
            assert_eq!(state.label_en(),label);
            assert_eq!(state.pill_status(),"working");
            row.working=false;
            assert_eq!(integration_state(&row),TicketState::IntegrationQueued);
            row.working=true;
        }
        row.status=IntegrationStatus::Conflict;
        row.blocker=Some("model_missing".into());
        assert_eq!(integration_state(&row),TicketState::IntegrationModelProblem);
    }

    #[test]
    fn stateless_integration_failure_is_red_and_clears_after_factory_integration() {
        use factory_protocol::project_sync::{Integration,IntegrationStatus};
        let mut integration=Integration {sequence:1,source:"intent".into(),command:Some(CommandId::new()),
            oid:"a".repeat(40),status:IntegrationStatus::Queued,base:None,resolution:None,result:None,
            target_confirmed:false,delivery_reason:None,merger_retry_available:false,working:false,blocker:None};
        assert_eq!(integration_state(&integration),TicketState::IntegrationQueued);
        integration.working=true;
        assert_eq!(integration_state(&integration),TicketState::IntegrationRetry);
        integration.status=IntegrationStatus::Conflict;
        assert_eq!(integration_state(&integration),TicketState::IntegrationAgentMerge);
        assert_eq!(integration_state(&integration).pill_status(),"working");
        assert!(!integration_state(&integration).requires_attention());
        integration.status=IntegrationStatus::Queued;
        integration.working=false;
        for (blocker,state) in [
            ("git_failed",TicketState::ValidationGitFailure),
            ("model_missing",TicketState::IntegrationModelProblem),
            ("internal_failure",TicketState::IntegrationFailure),
            ("workspace_failed",TicketState::IntegrationFailure),
            ("unsupported_blocker",TicketState::IntegrationFailure),
        ] {
            integration.blocker=Some(blocker.into());
            assert_eq!(integration_state(&integration),state);
            assert_eq!(state.pill_status(),"error");
        }
        integration.blocker=Some("agent_failed".into());
        assert_eq!(integration_state(&integration),TicketState::IntegrationQueued);
        assert!(!integration_state(&integration).requires_attention());
        for blocker in ["opencode_unavailable","archive_failed","prompt_unconfirmed"] {
            integration.blocker=Some(blocker.into());
            assert_eq!(integration_state(&integration),TicketState::IntegrationReconnecting);
            assert_eq!(integration_state(&integration).pill_status(),"technical");
        }
        integration.status=IntegrationStatus::Integrated;
        integration.result=Some("b".repeat(40));
        assert_eq!(integration_state(&integration),TicketState::TargetMainConfirmed,
            "A stale error cannot downgrade a completed Factory integration");
    }

    #[test]
    fn stateless_integration_recovery_replaces_current_error_but_never_claims_early_success() {
        use factory_protocol::project_sync::{Integration,IntegrationStatus};
        for blocker in ["internal_failure","workspace_failed","git_failed","validation_failed"] {
            let mut row:Integration=serde_json::from_value(serde_json::json!({
                "sequence":704,"source":"intent","oid":"a".repeat(40),
                "status":"conflict","blocker":blocker,"delivery_reason":"previous failure"
            })).unwrap();
            let failed=integration_state(&row);
            assert_eq!(failed.pill_status(),"error");
            let historical_error=integration_note(&row,failed);
            // The execution write clears the blocker and replaces the owner;
            // merely setting working cannot suppress a still-active error.
            row.working=true;
            assert_eq!(integration_state(&row),failed);
            row.blocker=None;
            row.delivery_reason=None;
            let recovering=integration_state(&row);
            assert_eq!(recovering,TicketState::IntegrationAgentMerge);
            assert_eq!(recovering.pill_status(),"working");
            assert_ne!(integration_note(&row,recovering),historical_error);
            assert!(!row.factory_integrated());
            // Another failed attempt becomes the current error again.
            row.working=false;
            row.blocker=Some("workspace_failed".into());
            row.delivery_reason=Some("new failure".into());
            assert_eq!(integration_state(&row),TicketState::IntegrationFailure);
            assert_eq!(integration_note(&row,integration_state(&row)),"new failure");
            assert_eq!(historical_error,"previous failure");
            row.blocker=None;
            row.delivery_reason=None;
            row.working=true;
            assert_eq!(integration_state(&row),recovering);
            row.status=IntegrationStatus::Proposed;
            assert_eq!(integration_state(&row),TicketState::IntegrationRetry);
            assert!(!row.factory_integrated());
            row.status=IntegrationStatus::Integrated;
            row.result=Some("b".repeat(40));
            // Historical diagnostics must never become the success detail.
            row.delivery_reason=Some("previous failure".into());
            assert_eq!(integration_state(&row),TicketState::TargetMainConfirmed);
            assert_eq!(integration_note(&row,integration_state(&row)),INTEGRATION_CONFIRMED_NOTE);
        }
    }

    #[test]
    fn stateless_permission_requests_are_distinct_from_user_questions() {
        let command:RunnerCommand=serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap();
        let status=review_state(Some(&command),ReplyStatus {
            needs_reply:true,needs_approval:true,submitted:false,
        });
        assert_eq!(status,TicketState::ValidationNeedsApproval);
        assert_eq!(status.pill_status(),"user");
    }
    #[test]
    fn stateless_assigned_continuation_is_implementation_not_runner_queue() {
        for (command, expected) in [
            (CommandState::Pending, TicketState::ImplementationStarting),
            (CommandState::Accepted, TicketState::InProgress),
        ] {
            // Same decision used when enqueueing an automatic continuation.
            let state=implementation_state(CommandKind::RunAgent,command,false,false);
            assert_eq!(state,expected);
            assert_eq!(state.overview(),IntentOverviewColumn::Implementer);
            assert_eq!(state.lifecycle(),TicketState::InProgress);
            for queued in [TicketState::ImplementationQueued,TicketState::WaitingSource,TicketState::WaitingRunner] {
                assert_eq!(assigned_execution_state(queued,command),Some(expected));
            }
        }
        for state in [TicketState::Draft,TicketState::Backlog,TicketState::Ready,
            TicketState::DiscussionQueued,TicketState::DiscussionNeedsDecision,
            TicketState::Validating,TicketState::Done,TicketState::Cancelled] {
            assert_eq!(assigned_execution_state(state,CommandState::Accepted),None);
        }
        for command in [CommandState::Succeeded,CommandState::Failed] {
            assert_eq!(assigned_execution_state(TicketState::WaitingSource,command),None);
        }
    }
    #[test]
    fn stateless_manual_ownership_does_not_make_agent_work_user_attention() {
        for (command, followup, expected, pill) in [
            (CommandState::Pending, false, TicketState::ImplementationStarting, "working"),
            (CommandState::Accepted, false, TicketState::InProgress, "working"),
            (CommandState::Succeeded, true, TicketState::ImplementationStarting, "working"),
            (CommandState::Succeeded, false, TicketState::InProgress, "working"),
            (CommandState::Failed, false, TicketState::RecoveryQueued, "technical"),
        ] {
            let state = implementation_state(CommandKind::RunAgent, command, true, followup);
            assert_eq!(state, expected);
            assert_eq!(state.pill_status(), pill);
        }
        assert_eq!(TicketState::ImplementationNeedsReply.pill_status(), "user");
        assert!(TicketState::ManualHeld.permits("handoff"));
    }
    #[test]
    fn stateless_execution_recovery_reports_the_operation_not_diagnostic_prose() {
        for action in [AgentRecoveryAction::ReconnectOpenCode,AgentRecoveryAction::RestoreSession,
            AgentRecoveryAction::DeliverPrompt,AgentRecoveryAction::DeliverFollowup,
            AgentRecoveryAction::ModelMissing,AgentRecoveryAction::ModelMismatch,AgentRecoveryAction::WaitForSession,
            AgentRecoveryAction::WaitForPromptReceipt,AgentRecoveryAction::WaitForRuntime] {
            let state=recovery_state(action);
            assert!(state.is_execution_recovery());
            assert_eq!(state.overview(),IntentOverviewColumn::Implementer);
            assert!(!state.label_de().contains("prüf"));
            assert!(!state.label_de().contains("Nachweis"));
            assert!(!state.permits("reconcile"));
            assert_eq!(state.requires_attention(),matches!(action,
                AgentRecoveryAction::ModelMissing|AgentRecoveryAction::ModelMismatch|AgentRecoveryAction::WaitForSession));
        }
        let report:ObserveAgentReport=serde_json::from_value(serde_json::json!({
            "ownership_epoch":1,"progress":{"session_id":"s","message_id":"m","phase":"unknown","summary":"raw native detail"}
        })).unwrap();
        assert_eq!(report.recovery,None,"Legacy observations do not invent an operation");
    }
    #[test]
    fn stateless_review_status_requires_a_running_reviewer_not_just_a_validation_request() {
        let no_questions=ReplyStatus::default();
        assert_eq!(review_state(None,no_questions),TicketState::ValidationQueued);
        let mut command:RunnerCommand=serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1
        })).unwrap();
        assert_eq!(review_state(Some(&command),no_questions),TicketState::ValidationQueued);
        command.state=CommandState::Accepted;
        for (phase,state) in [
            (AgentPhase::Starting,TicketState::ValidationStarting),
            (AgentPhase::Running,TicketState::Validating),
            (AgentPhase::Unknown,TicketState::ValidationRecovering),
            (AgentPhase::Interrupted,TicketState::ValidationRecovering),
            (AgentPhase::WaitingInput,TicketState::ValidationNeedsReply),
            (AgentPhase::Finalizing,TicketState::ValidationFinalizing),
        ] {
            command.agent_progress=Some(AgentProgress {session_id:"s".into(),message_id:"m".into(),
                phase,summary:"This prose is not state evidence".into()});
            assert_eq!(review_state(Some(&command),no_questions),state);
            if state!=TicketState::ValidationNeedsReply {assert!(!state.requires_attention());}
            assert_ne!(state.tone(),"error");
        }
        command.agent_progress.as_mut().unwrap().phase=AgentPhase::WaitingInput;
        assert_eq!(review_state(Some(&command),ReplyStatus {needs_reply:false,submitted:true,needs_approval:false}),TicketState::Validating);
        assert_eq!(review_state(Some(&command),ReplyStatus {needs_reply:true,submitted:true,needs_approval:false}),TicketState::ValidationNeedsReply);
        command.state=CommandState::Failed;
        assert_eq!(review_state(Some(&command),no_questions),TicketState::ValidationRecovering);
        command.state=CommandState::Succeeded;
        assert_eq!(review_state(Some(&command),no_questions),TicketState::ValidationFinalizing);
    }
    #[test]
    fn stateless_notes_are_never_state_inputs() {
        let source=include_str!("intent_state.rs").split("#[cfg(test)]").next().unwrap();
        for forbidden in ["routing_note ==","routing_note !=","routing_note.as_str()",
            "routing_note.starts_with","routing_note.contains"] {
            assert!(!source.contains(forbidden));
        }
        for &state in TicketState::ALL {
            assert_eq!(TicketState::parse(state.code()),Some(state));
        }
        for state in [TicketState::InProgress,TicketState::IntegrationQueued,
            TicketState::IntegrationRetry,TicketState::TargetMainPending] {assert!(!state.requires_attention());}
        for state in [TicketState::StateUnresolved,TicketState::DiscussionNeedsDecision,
            TicketState::DiscussionNeedsReply] {assert!(state.requires_attention());}
        assert!(!TicketState::TargetMainPending.requires_attention());
        assert_eq!(TicketState::parse("target_main_blocked"),None);
    }

    #[test]
    fn postgres_canonical_migration_and_note_independence() {
        let store=Store::open_test(Path::new(":memory:")).unwrap();
        let project=store.create_project(CreateProject {
            request_id:RequestId::new(),name:"Canonical state regression".into(),key:None,
            repository:"/repo".into(),base_branch:"main".into(),logo:None,runner_mapping:None,
        }).unwrap();
        let ticket=store.create_ticket(CreateTicket {
            request_id:RequestId::new(),project_id:project.id,title:"Retained original".into(),
            description:"Original description".into(),acceptance_criteria:String::new(),
            priority:1,
        }).unwrap();
        let mut connection=store.0.get().unwrap();
        let tx=connection.transaction().unwrap();
        let mut original=relational::load_ticket(&tx,ticket.id).unwrap();
        original.status=TicketState::DiscussionQueued;
        original.routing_note="not a control field".into();
        relational::save_ticket_header(&tx,&mut original).unwrap();
        for note in [DISCUSSION_CLOSED_NOTE,INTEGRATION_CONFIRMED_NOTE,MERGER_ATTEMPTS_EXHAUSTED_NOTE,""] {
            tx.execute("UPDATE tickets SET routing_note=$1 WHERE id=$2",params![note,ticket.id.to_string()]).unwrap();
            let loaded=relational::load_ticket(&tx,ticket.id).unwrap();
            assert_eq!(loaded.status,TicketState::DiscussionQueued);
            assert!(!loaded.status.permits("close"));
            assert!(!loaded.status.completed());
            assert!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM archived_intents WHERE id=$1)",
                [ticket.id.to_string()],|r|r.get::<_,bool>(0)).unwrap());
        }
        for &state in TicketState::ALL {
            let (phase,attention):(String,bool)=tx.query_row(
                "SELECT factory_intent_lifecycle($1),factory_intent_needs_attention($1)",
                [state.code()],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
            assert_eq!(phase,state.lifecycle().code());
            assert_eq!(attention,state.requires_attention());
        }
        let owner=Store::create_stream_in(&tx,&CreateStream {
            request_id:RequestId::new(),project_id:project.id,runner_id:RunnerId::new(),
            goal:"Typed discussion transitions".into(),ticket_ids:vec![ticket.id],
        }).unwrap();
        let mut command=RunnerCommand {
            id:CommandId::new(),stream_id:owner.id,runner_id:owner.runner_id,
            ownership_epoch:owner.ownership_epoch,kind:CommandKind::RunAgent,state:CommandState::Pending,
            intent_key:Some(ticket.key.clone()),workspace_spec:None,result:None,agent_progress:None,
            created_unix_ms:1,agent_spec:Some(AgentSpec {
                factory_handoff:false,user_prompt:None,discussion:true,manual_turn:false,
                defer_publication:false,repo_skills:None,factory_skills:vec![],local_mcps:vec![],
                remote_mcps:vec![],files:vec![],role:String::new(),review_of:None,review_source:None,
                images:vec![],read_only:true,continuation:None,prompt:"Is this a question?".into(),
                profile:ExecutionProfile::default(),
            }),
        };
        let mut preparation=RunnerCommand {
            id:CommandId::new(),kind:CommandKind::PrepareWorkspace,agent_spec:None,
            ..command.clone()
        };
        command_storage::insert(&tx,&preparation).unwrap();
        original.execution_command=Some(preparation.id);
        original.status=TicketState::DiscussionPreparing;
        scheduler::save_ticket(&tx,&mut original).unwrap();
        preparation.state=CommandState::Succeeded;
        command_storage::save_observation(&tx,&preparation).unwrap();
        let prepared=relational::load_ticket(&tx,ticket.id).unwrap();
        assert_eq!(prepared.status,TicketState::DiscussionPreparing);
        assert!(!prepared.status.permits("close"));
        assert!(!prepared.status.permits("implement"));
        command_storage::insert(&tx,&command).unwrap();
        original.execution_command=Some(command.id);
        original.status=TicketState::DiscussionPreparing;
        scheduler::save_ticket(&tx,&mut original).unwrap();
        assert_eq!(original.status,TicketState::DiscussionPreparing);
        command.state=CommandState::Accepted;
        command_storage::save_observation(&tx,&command).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::DiscussionRunning);
        command.agent_progress=Some(AgentProgress {
            session_id:command.session_id(),message_id:"typed-progress".into(),
            phase:AgentPhase::Interrupted,summary:"This prose is not state evidence.".into(),
        });
        command_storage::save_observation(&tx,&command).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::DiscussionWaitingRunner);
        questions::request_clarification(&tx,&original,&command,"Review","An actual typed form").unwrap();
        let scoped = questions::pending_intent_clarifications(&tx, ticket.id, Some(command.id)).unwrap();
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[0].external.payload["fields"][0]["title"], "An actual typed form");
        assert!(questions::pending_intent_clarifications(&tx, ticket.id, Some(preparation.id)).unwrap().is_empty());
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::DiscussionNeedsReply);
        questions::close(&tx,command.id).unwrap();
        assert!(questions::pending_intent_clarifications(&tx, ticket.id, Some(command.id)).unwrap().is_empty());
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::DiscussionWaitingRunner);
        for action in [AgentRecoveryAction::ReconnectOpenCode,AgentRecoveryAction::DeliverPrompt,
            AgentRecoveryAction::DeliverFollowup,AgentRecoveryAction::ModelMissing,AgentRecoveryAction::ModelMismatch,
            AgentRecoveryAction::WaitForSession] {
            let code=serde_json::to_value(action).unwrap().as_str().unwrap().to_owned();
            tx.execute("INSERT INTO command_recovery_actions(command_id,action) VALUES($1,$2)
                ON CONFLICT(command_id) DO UPDATE SET action=excluded.action",
                params![command.id.to_string(),code]).unwrap();
            observe(&tx,command.id).unwrap();
            assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,recovery_state(action));
        }
        tx.execute("DELETE FROM command_recovery_actions WHERE command_id=$1",[command.id.to_string()]).unwrap();
        command.state=CommandState::Succeeded;
        command_storage::save_observation(&tx,&command).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::DiscussionNeedsDecision);
        tx.execute("UPDATE tickets SET status='in_progress',routing_note='original explanation with ?' WHERE id=$1",
            [ticket.id.to_string()]).unwrap();
        migrate(&tx).unwrap();
        let migrated=relational::load_ticket(&tx,ticket.id).unwrap();
        assert_eq!(migrated.status,TicketState::DiscussionNeedsDecision);
        assert_eq!(migrated.routing_note,"original explanation with ?");
        command.agent_spec.as_mut().unwrap().discussion=false;
        command_storage::save(&tx,&command).unwrap();
        original.status=TicketState::ImplementationStarting;
        scheduler::save_ticket(&tx,&mut original).unwrap();
        command.state=CommandState::Accepted;
        command_storage::save_observation(&tx,&command).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::ImplementationWaitingRunner);
        command.agent_progress.as_mut().unwrap().phase=AgentPhase::Running;
        command_storage::save_observation(&tx,&command).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::InProgress);
        tx.execute("INSERT INTO manual_sessions(root_id,stream_id,ticket_id,held)
            VALUES($1,$2,$3,1)",params![command.id.to_string(),owner.id.to_string(),ticket.id.to_string()]).unwrap();
        tx.execute("UPDATE tickets SET status='manual_held' WHERE id=$1",[ticket.id.to_string()]).unwrap();
        manual_sessions::migrate_held_statuses(&tx).unwrap();
        original=relational::load_ticket(&tx,ticket.id).unwrap();
        assert_eq!(original.status,TicketState::InProgress);
        questions::request_clarification(&tx,&original,&command,"Manual","A typed manual question").unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::ImplementationNeedsReply);
        questions::close(&tx,command.id).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::InProgress);
        tx.execute("DELETE FROM manual_sessions WHERE root_id=$1",[command.id.to_string()]).unwrap();
        original.status=TicketState::InProgress;
        scheduler::save_ticket(&tx,&mut original).unwrap();
        command.state=CommandState::Failed;
        command_storage::save_observation(&tx,&command).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::RecoveryQueued);
        command.state=CommandState::Succeeded;
        command_storage::save_observation(&tx,&command).unwrap();
        original.status=TicketState::IntegrationQueued;
        scheduler::save_ticket(&tx,&mut original).unwrap();
        let sequence:u64=tx.query_row("INSERT INTO project_integrations(project_id,source,command_id,
            oid,status,merger_command) VALUES($1,'intent',$2,$3,'conflict',$2) RETURNING sequence",
            params![project.id.to_string(),command.id.to_string(),"a".repeat(40)],|r|r.get(0)).unwrap();
        tx.execute("INSERT INTO factory_merger_executions(command_id,project_id,workspace_path)
            VALUES($1,$2,'/retained/merger')",params![command.id.to_string(),project.id.to_string()]).unwrap();
        for blocker in ["opencode_unavailable","prompt_unconfirmed"] {
            tx.execute("UPDATE factory_merger_executions SET blocker=$1 WHERE command_id=$2",
                params![blocker,command.id.to_string()]).unwrap();
            integration_transition(&tx,project.id,sequence).unwrap();
            let blocked=relational::load_ticket(&tx,ticket.id).unwrap();
            assert_eq!(blocked.status,TicketState::IntegrationRetry);
            assert_eq!(blocked.routing_note,super::factory_merger::blocker_reason(blocker));
            let revision=blocked.revision;
            integration_transition(&tx,project.id,sequence).unwrap();
            assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().revision,revision);
        }
        tx.execute("UPDATE factory_merger_executions SET blocker=NULL WHERE command_id=$1",
            [command.id.to_string()]).unwrap();
        integration_transition(&tx,project.id,sequence).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::IntegrationQueued);
        tx.execute("UPDATE project_integrations SET status='integrated',result_oid=oid WHERE sequence=$1",
            [sequence]).unwrap();
        integration_transition(&tx,project.id,sequence).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::TargetMainConfirmed);
        assert!(!desktop::intent_problems(&tx).unwrap().iter().any(|problem|problem.ticket_id==ticket.id));
        let warnings:u64=tx.query_row("SELECT count(*) FROM events WHERE aggregate_id=$1
            AND kind='intent.attention_required'",[ticket.id.to_string()],|r|r.get(0)).unwrap();
        tx.execute("INSERT INTO runner_identities(id,name) VALUES($1,'canonical-test-target')",
            [owner.runner_id.to_string()]).unwrap();
        tx.execute("INSERT INTO project_main_targets(project_id,runner_id,path,branch,revision)
            VALUES($1,$2,'/test/main','main',1)",params![project.id.to_string(),owner.runner_id.to_string()]).unwrap();
        let receipt=RequestId::new();
        tx.execute("INSERT INTO integration_main_deliveries(request_id,integration_sequence,project_id,
            runner_id,target_revision,path,branch,required_oid,state)
            VALUES($1,$2,$3,$4,1,'/test/main','main',$5,'pending')",
            params![receipt.to_string(),sequence,project.id.to_string(),owner.runner_id.to_string(),"a".repeat(40)]).unwrap();
        integration_transition(&tx,project.id,sequence).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::TargetMainConfirmed);
        assert!(!desktop::intent_problems(&tx).unwrap().iter().any(|problem|problem.ticket_id==ticket.id));
        let mut pending=relational::load_ticket(&tx,ticket.id).unwrap();
        routing::note(&tx,&mut pending,"Explanation changed, delivery is still automatic.").unwrap();
        desktop::require_intent_attention(&tx,&pending,"An old warning must not be re-opened.").unwrap();
        assert!(!desktop::intent_problems(&tx).unwrap().iter().any(|problem|problem.ticket_id==ticket.id));
        assert_eq!(tx.query_row("SELECT count(*) FROM events WHERE aggregate_id=$1
            AND kind='intent.attention_required'",[ticket.id.to_string()],|r|r.get::<_,u64>(0)).unwrap(),warnings);
        tx.execute("UPDATE integration_main_deliveries SET state='confirmed',main_oid=required_oid,
            factory_oid=required_oid,observed_ms=1,lease_token=$2 WHERE request_id=$1",
            params![receipt.to_string(),RequestId::new().to_string()]).unwrap();
        integration_transition(&tx,project.id,sequence).unwrap();
        let mut completed=relational::load_ticket(&tx,ticket.id).unwrap();
        assert_eq!(completed.status,TicketState::TargetMainConfirmed);
        let completion_time=completed.state_changed_unix_ms;
        assert!(completion_time>0);
        completed.title="Changed title, not a new completion".into();
        completed.routing_note="Changed explanation".into();
        scheduler::save_ticket(&tx,&mut completed).unwrap();
        assert_eq!(completed.state_changed_unix_ms,completion_time);
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().state_changed_unix_ms,completion_time);
        let event_sequence:u64=tx.query_row("SELECT sequence FROM events WHERE aggregate_id=$1
            AND kind='ticket.updated' ORDER BY sequence DESC LIMIT 1",[ticket.id.to_string()],|r|r.get(0)).unwrap();
        let payload=structured_storage::event_payloads_by_sequences(&tx,&[event_sequence]).unwrap();
        assert_eq!(payload[&event_sequence]["state_changed_unix_ms"],completion_time);
        assert!(tx.query_row("SELECT EXISTS(SELECT 1 FROM archived_intents WHERE id=$1)",
              [ticket.id.to_string()],|r|r.get::<_,bool>(0)).unwrap());
        tx.execute("UPDATE tickets SET status='done',routing_note='original receipt note' WHERE id=$1",
            [ticket.id.to_string()]).unwrap();
        migrate(&tx).unwrap();
        assert_eq!(relational::load_ticket(&tx,ticket.id).unwrap().status,TicketState::TargetMainConfirmed);
        tx.execute("UPDATE tickets SET routing_note='arbitrary prose' WHERE id=$1",[ticket.id.to_string()]).unwrap();
        assert!(tx.query_row("SELECT EXISTS(SELECT 1 FROM archived_intents WHERE id=$1)",
             [ticket.id.to_string()],|r|r.get::<_,bool>(0)).unwrap());
        // Simulate pre-86 rows in this one isolated schema. The one-time
        // classifier must retain the original prose, never replay the work.
        tx.execute("UPDATE tickets SET status='done',execution_command=NULL,routing_note=$1 WHERE id=$2",
            params!["invented old completion",ticket.id.to_string()]).unwrap();
        migrate(&tx).unwrap();
        let unresolved=relational::load_ticket(&tx,ticket.id).unwrap();
        assert_eq!(unresolved.status,TicketState::StateUnresolved);
        assert!(unresolved.routing_note.starts_with("invented old completion"));
        assert!(unresolved.routing_note.contains("prüfen"));
        assert_eq!(unresolved.description,"Original description");
        assert!(unresolved.execution_command.is_none());
        assert!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM archived_intents WHERE id=$1)",
            [ticket.id.to_string()],|r|r.get::<_,bool>(0)).unwrap());
        drop(tx); // rollback the simulated legacy data
        drop(connection);
        for forged in [TicketState::TargetMainConfirmed,TicketState::DiscussionNeedsDecision,
            TicketState::DiscussionClosed,TicketState::Done,TicketState::WaitingAcceptance,TicketState::Accepted] {
            assert!(store.update_ticket(ticket.id,UpdateTicket {
                request_id:RequestId::new(),expected_revision:ticket.revision,title:None,description:None,
                acceptance_criteria:None,priority:None,status:Some(forged),
            }).is_err());
            assert_eq!(store.task_payload(ticket.id).unwrap().status,TicketState::Backlog);
        }
        store.0.get().unwrap().execute("UPDATE tickets SET state_changed_ms=1 WHERE id=$1",
            [ticket.id.to_string()]).unwrap();
        let cancelled=store.update_ticket(ticket.id,UpdateTicket {
            request_id:RequestId::new(),expected_revision:ticket.revision,title:None,description:None,
            acceptance_criteria:None,priority:None,status:Some(TicketState::Cancelled),
        }).unwrap();
        assert!(cancelled.state_changed_unix_ms>1);
        assert_eq!(cancelled.state_changed_unix_ms,store.task_payload(ticket.id).unwrap().state_changed_unix_ms);
        let edited=store.update_ticket(ticket.id,UpdateTicket {
            request_id:RequestId::new(),expected_revision:cancelled.revision,title:Some("Edited after cancellation".into()),
            description:None,acceptance_criteria:None,priority:None,status:None,
        }).unwrap();
        assert_eq!(edited.state_changed_unix_ms,cancelled.state_changed_unix_ms);
    }

    #[test]
    fn postgres_upgrade_from_84_and_85_preserves_originals() {
        for version in [84,85] {
            let directory=tempfile::tempdir().unwrap();
            let path=directory.path().join("store");
            let store=Store::open_test(&path).unwrap();
            let project=store.create_project(CreateProject {
                request_id:RequestId::new(),name:format!("Upgrade {version}"),key:None,
                repository:"/repo".into(),base_branch:"main".into(),logo:None,runner_mapping:None,
            }).unwrap();
            let ticket=store.create_ticket(CreateTicket {
                request_id:RequestId::new(),project_id:project.id,title:"Original title".into(),
                description:"Original details".into(),acceptance_criteria:"Original criteria".into(),priority:1,
            }).unwrap();
            let events:u64;
            {
                let db=store.0.get().unwrap();
                db.execute("UPDATE tickets SET status='done',routing_note='unknown historical explanation' WHERE id=$1",
                    [ticket.id.to_string()]).unwrap();
                db.execute_batch(include_str!("../../postgres/071_ticket_archive.sql")).unwrap();
                db.execute_batch("DROP INDEX tickets_project_lifecycle;
                    DROP INDEX tickets_execution_lifecycle;
                    DROP FUNCTION factory_intent_lifecycle(text);
                    DROP FUNCTION factory_intent_needs_attention(text);
                    ALTER TABLE tickets DROP CONSTRAINT tickets_canonical_draft;
                    ALTER TABLE tickets DROP CONSTRAINT tickets_status_check;
                    ALTER TABLE tickets ADD CONSTRAINT tickets_status_check
                        CHECK(status IN ('backlog','ready','in_progress','blocked','review',
                            'validating','rework_queued','done','cancelled'));
                    DROP INDEX tickets_legacy_factory_completion;
                    CREATE INDEX tickets_legacy_factory_completion ON tickets(created_ms,id)
                        WHERE status='done' AND routing_note='Ergebnis im Factory-Stand bestätigt.';").unwrap();
                db.execute_batch("ALTER TABLE tickets DROP COLUMN state_changed_ms;
                    ALTER TABLE history_ticket DROP COLUMN state_changed_unix_ms_present,
                        DROP COLUMN state_changed_unix_ms_value;
                    ALTER TABLE history_task_edit DROP COLUMN ticket_state_changed_unix_ms_present,
                        DROP COLUMN ticket_state_changed_unix_ms_value;
                    ALTER TABLE history_task_retry_evidence DROP COLUMN ticket_state_changed_unix_ms_present,
                        DROP COLUMN ticket_state_changed_unix_ms_value;
                    ALTER TABLE history_task_reallocated_evidence DROP COLUMN ticket_state_changed_unix_ms_present,
                        DROP COLUMN ticket_state_changed_unix_ms_value;").unwrap();
                if version==84 {
                    // This isolated fixture has no timeline entries. Remove
                    // only the source-85 additions to reproduce production84.
                    db.execute_batch("ALTER TABLE project_merger_git_operations
                        DROP COLUMN integration_step,DROP COLUMN commit_oid,
                        DROP COLUMN target_branch,DROP COLUMN blocker;").unwrap();
                }
                db.execute("UPDATE factory_schema SET version=$1",[version]).unwrap();
                events=db.query_row("SELECT count(*) FROM events",[],|r|r.get(0)).unwrap();
            }
            // Exercise the 84/85 -> 86 canonical migration itself. The fixture
            // also has post-86 tables; replaying the later cutovers would not
            // model a historical database (Inbox deliberately dropped notifications).
            {
                let mut db=store.0.get().unwrap();
                let tx=db.transaction().unwrap();
                tx.execute_batch(include_str!("../../postgres/086_intent_state_time.sql")).unwrap();
                if version==84 {
                    tx.execute_batch(include_str!("../../postgres/085_merger_timeline.sql")).unwrap();
                }
                migrate(&tx).unwrap();
                tx.execute("UPDATE factory_schema SET version=$1",[SCHEMA_VERSION]).unwrap();
                tx.commit().unwrap();
            }
            let upgraded=store;
            let recovered=upgraded.task_payload(ticket.id).unwrap();
            assert_eq!(recovered.status,TicketState::StateUnresolved);
            assert_eq!(recovered.description,"Original details");
            assert_eq!(recovered.acceptance_criteria,"Original criteria");
            assert!(recovered.routing_note.starts_with("unknown historical explanation"));
            let db=upgraded.0.get().unwrap();
            assert_eq!(db.query_row("SELECT version FROM factory_schema",[],|r|r.get::<_,u32>(0)).unwrap(),SCHEMA_VERSION);
            assert_eq!(db.query_row("SELECT count(*) FROM events",[],|r|r.get::<_,u64>(0)).unwrap(),events);
        }
    }
}
