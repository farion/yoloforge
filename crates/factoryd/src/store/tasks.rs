use super::*;

mod missing_session;

const MCP_RESTART_NOTE: &str =
    "Die Factory bereitet einen neuen Arbeitsbereich ohne das ausgefallene MCP vor.";

pub(super) fn recover_missing_worktree(
    tx: &Transaction<'_>,
    owner: &Workstream,
    command: &RunnerCommand,
) -> Result<()> {
    const REASON: &str = "Der Runner konnte den Worktree nicht verifizieren. Der Prompt wurde nicht an OpenCode gesendet.";
    for id in &owner.ticket_ids {
        let raw: Option<(String, String)> = tx
            .query_row(
                "SELECT t.id,r.prompt FROM tickets t JOIN scheduler_runs r ON r.ticket_id=t.id
            WHERE t.id=$1 AND r.agent_id=$2 AND t.execution_command=$2
            AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued')",
                params![id.to_string(), command.id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((raw, prompt)) = raw else {
            continue;
        };
        let mut ticket =
            super::relational::load_ticket(tx, raw.parse().map_err(|_| StoreError::Internal)?)?;
        let retried: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM events
            WHERE kind='task.workspace_requeued' AND aggregate_id=$1)",
            [id.to_string()],
            |row| row.get(0),
        )?;
        if !retried && ticket.requested_session.is_none() && ticket.session_prompt_request.is_none()
        {
            queue_fresh_worktree(tx, &mut ticket, command.id, &prompt)?;
        } else {
            ticket.status = TicketState::RecoveryQueued;
            ticket.routing_note = format!("{REASON} Prüfe die Runner-Zuordnung und das Projekt-Repository, bevor du erneut startest.");
            super::scheduler::save_ticket(tx, &mut ticket)?;
            super::desktop::report_intent_problem(
                tx,
                &ticket,
                &ticket.routing_note,
                Some(IntentSolution::RetryWorkspace),
            )?;
        }
    }
    Ok(())
}

pub(super) fn queue_fresh_worktree(
    tx: &Transaction<'_>,
    ticket: &mut Ticket,
    failed: CommandId,
    prompt: &str,
) -> Result<()> {
    queue_fresh_worktree_with_reason(tx, ticket, failed, prompt,
        "Der Runner konnte den Arbeitsbereich nicht verifizieren. Die Factory bereitet einen neuen Arbeitsbereich vor.")
}

pub(super) fn queue_fresh_worktree_with_reason(
    tx: &Transaction<'_>,
    ticket: &mut Ticket,
    failed: CommandId,
    prompt: &str,
    reason: &str,
) -> Result<()> {
    tx.execute(
        "DELETE FROM scheduler_runs WHERE ticket_id=$1",
        [ticket.id.to_string()],
    )?;
    tx.execute(
        "DELETE FROM stream_tickets WHERE ticket_id=$1",
        [ticket.id.to_string()],
    )?;
    ticket.execution_command = None;
    ticket.requested_session = None;
    ticket.session_prompt_request = None;
    ticket.status = TicketState::Backlog;
    ticket.routing_note = reason.into();
    super::scheduler::save_ticket(tx, ticket)?;
    event(
        tx,
        "task.workspace_requeued",
        ticket.id.to_string(),
        &serde_json::json!({
            "previous_command":failed, "prompt":prompt, "reason":reason
        }),
    )
}
use factory_protocol::models::{ModelSelection, SubmitTaskWithModel};

fn delete_intent_in(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    require_no_publication_recovery(tx, ticket.project_id)?;
    tombstone_intent(tx, ticket)
}

fn tombstone_intent(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    super::draft_resets::require_not_resetting(tx, ticket.id)?;
    super::input_purges::request(tx, ticket)?;
    super::routing::close_clarification(tx, ticket.id)?;
    super::questions::close_intent_clarifications(tx, ticket.id)?;
    let id = ticket.id.to_string();
    ticket.draft = false;
    ticket.status = TicketState::Cancelled;
    ticket.routing_note = "Intent gelöscht".into();
    super::scheduler::save_ticket(tx, ticket)?;
    tx.execute("INSERT INTO deleted_intents(ticket_id) VALUES($1)", [&id])?;
    event(tx, "task.deleted", id, ticket)
}

pub(super) fn deletion_stop_requested(tx: &Connection, command: CommandId) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT
        EXISTS(SELECT 1 FROM events WHERE aggregate_id=$1 AND kind='task.delete_stop_requested')
        OR EXISTS(SELECT 1 FROM agent_policy_stops WHERE command_id=$1)
        OR EXISTS(SELECT 1 FROM commands c JOIN directs d ON d.stream_id=c.stream_id
            WHERE c.id=$1 AND (d.deleted OR d.state='archived'))",
        [command.to_string()],
        |row| row.get(0),
    )?)
}

pub(super) fn stop_deleted_intent(tx: &Transaction<'_>, ticket: &Ticket) -> Result<()> {
    let commands = super::command_storage::select(
        tx,
        "SELECT c.id FROM commands c JOIN stream_tickets st ON st.stream_id=c.stream_id
            WHERE st.ticket_id=$1 AND c.state IN ('pending','accepted')
              AND NOT EXISTS(SELECT 1 FROM stream_tickets linked JOIN tickets t ON t.id=linked.ticket_id
                   WHERE linked.stream_id=c.stream_id AND t.id<>$1
                     AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
                     AND (t.execution_command=c.id OR t.execution_command IS NULL))",
        [ticket.id.to_string()],
    )?;
    for command in commands {
        let owner = super::work::stream(tx, command.stream_id)?;
        if owner.runner_id != command.runner_id || owner.ownership_epoch != command.ownership_epoch
        {
            continue;
        }
        event(
            tx,
            "task.delete_stop_requested",
            command.id.to_string(),
            ticket,
        )?;
        stop_closed_command(tx, command)?;
    }
    Ok(())
}

/// Stop work for a closed owner without releasing an executing command early.
pub(super) fn stop_closed_command(tx: &Transaction<'_>, mut command: RunnerCommand) -> Result<()> {
    let mut owner = super::work::stream(tx, command.stream_id)?;
    if owner.runner_id != command.runner_id || owner.ownership_epoch != command.ownership_epoch {
        return Ok(()); // Do not stop an execution whose identity no longer matches.
    }
    super::questions::close(tx, command.id)?;
    match closed_command_action(command.state, command.kind) {
        ClosedCommandAction::CancelPending => {
            command.state = CommandState::Failed;
            super::work::save_command(tx, &command, "failed")?;
            super::work::save_stream(tx, &mut owner, StreamState::Blocked)?;
        }
        ClosedCommandAction::StopAgent => {
            if !Store::terminate_deleted_runtime(tx, &command)? {
                super::controls::hold_deleted_intent(tx, &mut owner, command.id)?;
            }
        }
        ClosedCommandAction::Wait => {}
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum ClosedCommandAction {
    CancelPending,
    StopAgent,
    Wait,
}

fn closed_command_action(state: CommandState, kind: CommandKind) -> ClosedCommandAction {
    match (state, kind) {
        (CommandState::Pending, _) => ClosedCommandAction::CancelPending,
        (CommandState::Accepted, CommandKind::RunAgent) => ClosedCommandAction::StopAgent,
        _ => ClosedCommandAction::Wait,
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/tasks/support/stateless_closed_chat_cancels_pending_work_and_stops_waiting_or_running_agents.rs"));

pub(super) fn require_no_publication_recovery(tx: &Connection, project: ProjectId) -> Result<()> {
    let busy = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM publication_recovery_holds
        WHERE project_id=$1 AND expires_ms>$2)",
        params![project.to_string(), super::super::unix_ms()],
        |row| row.get::<_, bool>(0),
    )?;
    if busy {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}

pub(super) fn block_unpublished_intents(
    tx: &Transaction<'_>,
    owner: &Workstream,
    command: CommandId,
    review_snapshot: bool,
) -> Result<()> {
    let note = if review_snapshot {
        SNAPSHOT_RETRY_NOTE
    } else {
        "Automatische Übernahme blockiert; Änderungen liegen im Arbeitsbereich."
    };
    set_publication_state(
        tx,
        owner,
        command,
        if review_snapshot {
            TicketState::SnapshotRetry
        } else {
            TicketState::RecoveryQueued
        },
        note,
    )
}

pub(super) fn set_publication_state(
    tx: &Transaction<'_>,
    owner: &Workstream,
    command: CommandId,
    state: TicketState,
    note: &str,
) -> Result<()> {
    if owner.ticket_ids.is_empty() {
        return Ok(());
    }
    let requested_done = state == TicketState::Done;
    let (mut state, mut note) = (state, note.to_owned());
    let mut needs_attention = false;
    if requested_done {
        let source: String = tx.query_row(
            "SELECT COALESCE(a.merge_source,parent.merge_source,
            a.approved_publication_source,c.id) FROM commands c
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent WHERE c.id=$1",
            [command.to_string()],
            |r| r.get(0),
        )?;
        let integration = super::project_integrations::intent_progress(
            tx,
            source.parse().map_err(|_| StoreError::Internal)?,
        )?;
        if integration
            .as_ref()
            .is_some_and(|(row, _)| row.factory_integrated())
        {
            state = TicketState::TargetMainConfirmed;
            note = INTEGRATION_CONFIRMED_NOTE.into();
        } else {
            needs_attention = integration
                .as_ref()
                .is_none_or(|(row, _)| row.blocker.is_some());
            state = integration
                .as_ref()
                .map_or(TicketState::TargetMainPending, |(_, state)| *state);
            note = integration
                .and_then(|(row, _)| row.delivery_reason)
                .unwrap_or_else(|| state.explanation(true).into());
        }
    }
    for mut ticket in super::relational::related_tickets(
        tx,
        &owner.ticket_ids,
        "t.execution_command=$1 AND t.status NOT IN ('cancelled','accepted') AND NOT t.draft",
        params![command.to_string()],
    )? {
        if ticket.status == state && ticket.routing_note == note {
            if needs_attention {
                super::desktop::require_intent_attention(tx, &ticket, &note)?;
            }
            continue;
        }
        ticket.status = state;
        ticket.routing_note = note.clone();
        super::scheduler::save_ticket(tx, &mut ticket)?;
        if needs_attention {
            super::desktop::require_intent_attention(tx, &ticket, &note)?;
        }
    }
    Ok(())
}

pub(super) fn recoverable_publication(
    tx: &Transaction<'_>,
    runner: RunnerId,
    id: CommandId,
    review_snapshot: bool,
) -> Result<Option<(RunnerCommand, Workstream)>> {
    let row: Option<(String, String, String)> = tx.query_row(
        "SELECT c.id,s.id,p.id FROM commands c JOIN streams s ON s.id=c.stream_id
         LEFT JOIN command_agents ca ON ca.command_id=c.id
         JOIN active_projects p ON p.id=s.project_id
         WHERE c.id=$1 AND c.runner_id=$2 AND c.state='succeeded'
            AND NOT EXISTS(SELECT 1 FROM draft_resets d WHERE d.stream_id=s.id)
           AND NOT p.paused
            AND NOT EXISTS(SELECT 1 FROM commands n WHERE n.stream_id=c.stream_id AND n.rowid>c.rowid
                AND (n.state IN ('pending','accepted') OR n.kind='run_agent' OR $4=0))
           AND EXISTS(SELECT 1 FROM archive_status a WHERE a.command_id=
                 CASE WHEN ca.role=$3 THEN ca.approved_publication_source ELSE c.id END
                 AND a.final_scan_complete)
         AND EXISTS(SELECT 1 FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
                WHERE st.stream_id=c.stream_id AND t.execution_command=c.id
                  AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued') AND t.status<>$5
                  AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))
            AND NOT EXISTS(SELECT 1 FROM commands n JOIN streams w ON w.id=n.stream_id
                 WHERE n.state IN ('pending','accepted')
                   AND (n.stream_id=s.id OR ($4=0 AND w.project_id=s.project_id)))",
         params![id.to_string(), runner.to_string(), APPROVED_PUBLICATION_ROLE, review_snapshot, TicketState::MergerExhausted.code()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).optional()?;
    let Some((command, owner, project)) = row else {
        return Ok(None);
    };
    let command =
        super::command_storage::load(tx, command.parse().map_err(|_| StoreError::Internal)?)?;
    let owner =
        super::relational::load_stream(tx, owner.parse().map_err(|_| StoreError::Internal)?)?;
    let project =
        super::relational::load_project(tx, project.parse().map_err(|_| StoreError::Internal)?)?;
    if command.kind != CommandKind::RunAgent
        || command.requires_target_git()
        || owner.runner_id != runner
        || owner.ownership_epoch != command.ownership_epoch
        || !matches!(owner.status, StreamState::Blocked | StreamState::Review)
        || command.agent_spec.as_ref().is_none_or(|s| {
            s.read_only
                || (!review_snapshot && s.defer_publication)
                || factory_protocol::directs::is_manual_role(&s.role)
                || (review_snapshot && !is_implementer(&command))
        })
        || command.workspace_spec.as_ref().is_none_or(|w| {
            w.project_id != project.id
                || w.base_branch != project.base_branch
                || w.setup.as_ref().is_none_or(|setup| {
                    setup.runner_id != runner
                        || !setup.repository_path.is_empty()
                        || (setup.repository_source != project.repository
                            && sync_commit(&setup.repository_source).is_none())
                        || !(super::work::absolute_runner_path(&setup.repository_source)
                            || (review_snapshot && managed_repository(&setup.repository_source)))
                })
        })
        || !matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.phase == AgentPhase::Succeeded
                && publication_was_blocked(&agent.summary)
                && !publication_was_confirmed(&agent.summary)
                && (review_snapshot || !agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX)))
    {
        return Ok(None);
    }
    if review_snapshot && !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM scheduler_runs r JOIN tickets t ON t.id=r.ticket_id
         WHERE r.agent_id=$1 AND t.execution_command=$1 AND factory_intent_lifecycle(t.status) IN ('recovery_queued','in_progress')
         AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
         AND NOT EXISTS(SELECT 1 FROM validations v WHERE v.source_id=$1 AND v.retired=0))",
        [id.to_string()], |row| row.get::<_, bool>(0),
    )? {
        return Ok(None);
    }
    if review_snapshot
        && (super::sessions::closed(tx, command.session_root())?
            || super::termination::load(tx, command.id)?.is_some())
    {
        return Ok(None);
    }
    if !review_snapshot
        && is_implementer(&command)
        && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM scheduler_runs WHERE agent_id=$1)",
            [id.to_string()],
            |row| row.get::<_, bool>(0),
        )?
        && !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM publication_recovery_holds
                WHERE command_id=$1 AND expires_ms>$2)",
            params![id.to_string(), super::super::unix_ms()],
            |row| row.get::<_, bool>(0),
        )?
    {
        return Ok(None);
    }
    Ok(Some((command, owner)))
}
pub(super) fn editable(db: &Connection, t: &Ticket) -> Result<bool> {
    if !editable_before_assignment(t.status, t.execution_command, t.requested_session) {
        return Ok(editable_preparation(db, t)?.is_some());
    }
    Ok(!db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM active_projects WHERE id=$2)
         OR EXISTS(SELECT 1 FROM stream_tickets WHERE ticket_id=$1)
         OR EXISTS(SELECT 1 FROM scheduler_runs WHERE ticket_id=$1)",
        params![t.id.to_string(), t.project_id.to_string()],
        |r| r.get::<_, bool>(0),
    )?)
}

fn editable_preparation(db: &Connection, ticket: &Ticket) -> Result<Option<CommandId>> {
    let Some(command) = ticket.execution_command.filter(|_| {
        ticket.requested_session.is_none()
            && ticket.session_prompt_request.is_none()
            && matches!(
                ticket.status,
                TicketState::ImplementationPreparing | TicketState::DiscussionPreparing
            )
    }) else {
        return Ok(None);
    };
    let allowed: bool = db.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM scheduler_runs r
            JOIN tickets t ON t.id=r.ticket_id JOIN active_projects p ON p.id=t.project_id
            JOIN commands c ON c.id=r.prepare_id AND c.stream_id=r.stream_id
            JOIN streams s ON s.id=r.stream_id AND s.project_id=t.project_id
            WHERE r.ticket_id=$1 AND c.id=$2 AND r.agent_id IS NULL
            AND c.kind='prepare_workspace'
            AND c.runner_id=s.runner_id AND c.ownership_epoch=s.ownership_epoch
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
            AND NOT EXISTS(SELECT 1 FROM draft_resets d WHERE d.stream_id=s.id)
            AND NOT EXISTS(SELECT 1 FROM stream_tickets other
                WHERE other.stream_id=s.id AND other.ticket_id<>t.id)
            AND NOT EXISTS(SELECT 1 FROM commands other WHERE other.stream_id=s.id
                AND other.id<>c.id AND (other.kind='run_agent' OR other.state IN ('pending','accepted')))
            AND NOT EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=t.id AND e.kind='scheduler.started')
        )",
        params![ticket.id.to_string(), command.to_string()],
        |r| r.get(0),
    )?;
    Ok(allowed.then_some(command))
}

pub(super) fn invalidate_assignment_for_edit(
    tx: &Transaction<'_>,
    ticket: &mut Ticket,
) -> Result<()> {
    super::draft_resets::require_not_resetting(tx, ticket.id)?;
    if ticket.execution_command.is_some() {
        let preparation = editable_preparation(tx, ticket)?.ok_or(StoreError::WorkConflict)?;
        let command = super::command_storage::load(tx, preparation)?;
        // A pending preparation can be withdrawn. An accepted preparation
        // keeps its runner ownership until its normal completion, but its
        // result can no longer start an Implementer for this Intent.
        stop_closed_command(tx, command)?;
        return super::intent_actions::clear_assignment(tx, ticket);
    }
    super::routing::invalidate_for_edit(tx, ticket.id)
}

fn editable_before_assignment(
    status: TicketState,
    execution: Option<CommandId>,
    requested_session: Option<CommandId>,
) -> bool {
    execution.is_none()
        && requested_session.is_none()
        && matches!(
            status.lifecycle(),
            TicketState::Backlog | TicketState::Ready
        )
        && status.permits("edit")
}

#[cfg(test)]
#[path = "../../tests/unit/store/tasks/editable_routing.rs"]
mod editable_routing;

// Chat approvals use the same submission path, atomically with the answer.

fn submission_state(draft: bool) -> (TicketState, &'static str) {
    match draft {
        true => (TicketState::Draft, "Entwurf — noch nicht freigegeben"),
        false => (TicketState::Backlog, "Für eine neue Session eingereiht"),
    }
}

pub(super) fn interview_enabled(db: &Connection, ticket: TicketId) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM intent_interviews WHERE ticket_id=$1)",
        [ticket.to_string()],
        |row| row.get(0),
    )?)
}

type TitleInput<'a> = (Option<&'a str>, &'a [PromptImage], &'a [PromptFile]);

fn same_title_input(left: TitleInput<'_>, right: TitleInput<'_>) -> bool {
    left.0.map(str::trim) == right.0.map(str::trim) && left.1 == right.1 && left.2 == right.2
}

#[cfg(test)]
#[path = "../../tests/unit/store/tasks/title_input_tests.rs"]
mod title_input_tests;

const LEGACY_EXECUTION_FAILED: &str = "OpenCode execution failed; inspect session history";
const ROLLOUT_GATEWAY_ERROR: &str = "Provider request failed with HTTP 404: 404 page not found";

fn legacy_rollout_interruption(db: &Connection, command: CommandId) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM
            (SELECT n.error_message_utf8 FROM archive_messages m JOIN archive_native n ON n.sequence=COALESCE(m.body_sequence,m.sequence)
             WHERE m.command_id=$1 AND m.child_session_id IS NULL ORDER BY m.sequence DESC LIMIT 1) last
            WHERE last.error_message_utf8=convert_to($2,'UTF8'))",
        params![command.to_string(), ROLLOUT_GATEWAY_ERROR], |r| r.get(0))?)
}

// Execution recovery uses terminal command facts. Archive delivery is a
// separate background job and cannot authorize or delay the next native turn.
const STOPPED_RECOVERY_CANDIDATES: &str =
            "SELECT t.id FROM tickets t JOIN commands c ON c.id=t.execution_command
             LEFT JOIN command_agents ca ON ca.command_id=c.id
             JOIN command_results cr ON cr.command_id=c.id
              WHERE t.project_id=$1 AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued')
               AND t.status<>'state_unresolved'
               AND c.state='failed' AND c.kind='run_agent'
               AND COALESCE(ca.role,'') IN ('','implementer') AND NOT COALESCE(ca.read_only,false)
                AND (cr.session_stopped OR (
                    cr.agent_summary_utf8=convert_to($3,'UTF8')
                    AND EXISTS(SELECT 1 FROM
                        (SELECT n.error_message_utf8 FROM archive_messages m
                         JOIN archive_native n ON n.sequence=COALESCE(m.body_sequence,m.sequence)
                         WHERE m.command_id=c.id AND m.child_session_id IS NULL ORDER BY m.sequence DESC LIMIT 1) last
                         WHERE last.error_message_utf8=convert_to($4,'UTF8')))
                    OR substring(cr.agent_summary_utf8 FROM 1 FOR octet_length(convert_to($5,'UTF8')))=convert_to($5,'UTF8')
                    OR substring(cr.agent_summary_utf8 FROM 1 FOR octet_length(convert_to($6,'UTF8')))=convert_to($6,'UTF8'))
                    AND (t.status IS DISTINCT FROM $2 OR cr.unsent_continuation)
               AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
               AND NOT EXISTS(SELECT 1 FROM draft_resets d WHERE d.stream_id=c.stream_id)
               AND NOT EXISTS(SELECT 1 FROM session_interrupts WHERE command_id=c.id)
               AND NOT EXISTS(SELECT 1 FROM runtime_terminations WHERE command_id=c.id)
               AND NOT EXISTS(SELECT 1 FROM session_closures WHERE root_command_id=COALESCE(ca.continuation_root,c.id))
               AND NOT EXISTS(SELECT 1 FROM controls WHERE stream_id=c.stream_id AND state!='released')
               AND NOT EXISTS(SELECT 1 FROM cancelled_prompts_without_session WHERE command_id=c.id)
              ORDER BY c.rowid NULLS FIRST,c.id LIMIT 25";

fn automatic_retry_allowed(
    failed: &RunnerCommand,
    legacy_outage: bool,
    explicitly_stopped: bool,
) -> bool {
    // Legacy terminal-result fallback, not managed-server crash recovery.
    // Native execution claims now keep interrupted turns ACCEPTED for every
    // role (including chats/read-only controllers). The Runner reattaches the
    // same turn; do not extend this prompt-producing fallback to those roles.
    // Otherwise native recovery and a new Factory continuation could both run.
    !explicitly_stopped
        && failed.state == CommandState::Failed
        && failed.kind == CommandKind::RunAgent
        && (resumable_interrupted_implementation(failed)
            || legacy_outage
                && !failed.requires_target_git()
                && is_implementer(failed)
                && failed
                    .agent_spec
                    .as_ref()
                    .is_some_and(|spec| !spec.read_only))
}

// Manual ownership prevents automatic review/publication, not recovery of a
// technical interruption. Stop authority comes from the user's durable actions.
const STOPPED_RECOVERY_BLOCKED: &str =
    "SELECT EXISTS(SELECT 1 FROM session_interrupts WHERE command_id=$1)
        OR EXISTS(SELECT 1 FROM runtime_terminations WHERE command_id=$1)
        OR EXISTS(SELECT 1 FROM session_closures WHERE root_command_id=$2)
        OR EXISTS(SELECT 1 FROM controls WHERE stream_id=$3 AND state!='released')
        OR EXISTS(SELECT 1 FROM cancelled_prompts_without_session WHERE command_id=$1)";

pub(super) fn stopped_recovery_blocked(
    tx: &Transaction<'_>,
    failed: &RunnerCommand,
) -> Result<bool> {
    Ok(tx.query_row(
        STOPPED_RECOVERY_BLOCKED,
        params![
            failed.id.to_string(),
            failed.session_root().to_string(),
            failed.stream_id.to_string()
        ],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
#[path = "../../tests/unit/store/tasks/stopped_recovery_tests.rs"]
mod stopped_recovery_tests;

pub(super) fn recover_stopped(tx: &Transaction<'_>, project: ProjectId) -> Result<()> {
    let candidates = {
        super::relational::select_tickets(
            tx,
            STOPPED_RECOVERY_CANDIDATES,
            [
                project.to_string(),
                TicketState::RecoveryNeedsReply.code().into(),
                LEGACY_EXECUTION_FAILED.into(),
                ROLLOUT_GATEWAY_ERROR.into(),
                MCP_EXECUTABLE_BLOCKER.into(),
                MCP_REMOTE_ACCESS_BLOCKER.into(),
            ],
        )?
    };
    for ticket in candidates {
        let Some(previous) = ticket.execution_command else {
            continue;
        };
        let failed = super::command_storage::load(tx, previous)?;
        if stopped_recovery_blocked(tx, &failed)? {
            continue;
        }
        if blocked_mcp(&failed).is_none()
            && super::super::unix_ms().saturating_sub(failed.created_unix_ms) < 60_000
        {
            continue;
        }
        tx.execute_batch("SAVEPOINT resume_stopped_intent")?;
        match retry_failed_inner(
            tx,
            ticket.id,
            &RetryTask {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                previous_command: previous,
            },
            true,
        ) {
            Ok(_) => {}
            Err(
                error @ (StoreError::Invalid(_)
                | StoreError::WorkConflict
                | StoreError::RevisionConflict(_)),
            ) => {
                tx.execute_batch("ROLLBACK TO resume_stopped_intent")?;
                let mut blocked = super::relational::load_ticket(tx, ticket.id)?;
                blocked.status = TicketState::RecoveryQueued;
                super::routing::note(tx, &mut blocked,
                    &format!("Factory konnte den Folgeauftrag noch nicht einreihen: {error:?}. Der bestehende Intent wird automatisch erneut versucht."))?;
            }
            Err(error) => return Err(error),
        }
        tx.execute_batch("RELEASE resume_stopped_intent")?;
    }
    Ok(())
}

pub(super) fn blocked_mcp(command: &RunnerCommand) -> Option<(&str, &str, &str)> {
    let Some(CommandOutput::Agent { agent }) = &command.result else {
        return None;
    };
    if command.state != CommandState::Failed || agent.phase != AgentPhase::Failed {
        return None;
    }
    let spec = command.agent_spec.as_ref()?;
    if let Some(id) = agent.summary.strip_prefix(MCP_EXECUTABLE_BLOCKER) {
        spec.local_mcps.iter().find(|mcp| mcp.id == id).map(|mcp| (mcp.id.as_str(), mcp.name.as_str(),
            "Programm fehlt oder ist nicht ausführbar. Prüfe den Programmpfad in den MCP-Einstellungen."))
    } else {
        let id = agent.summary.strip_prefix(MCP_REMOTE_ACCESS_BLOCKER)?;
        spec.remote_mcps.iter().find(|mcp| mcp.id == id).map(|mcp| (mcp.id.as_str(), mcp.name.as_str(),
            "Die Factory lehnt den Zugriff ab. Prüfe die Freigabe und Verbindung in den MCP-Einstellungen."))
    }
}

fn can_restart_mcp(tx: &Transaction<'_>, ticket: &Ticket, failed: &RunnerCommand) -> Result<bool> {
    if ticket.draft
        || ticket.execution_command != Some(failed.id)
        || failed.requires_target_git()
        || !is_implementer(failed)
        || failed
            .agent_spec
            .as_ref()
            .is_none_or(|spec| spec.read_only || spec.continuation.is_some())
        || blocked_mcp(failed).is_none()
        || super::manual_sessions::held(tx, failed.stream_id)?
    {
        return Ok(false);
    }
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduler_runs WHERE ticket_id=$1 AND agent_id=$2)
        AND (SELECT id FROM commands WHERE stream_id=$3 ORDER BY rowid DESC NULLS LAST LIMIT 1)=$2
        AND NOT EXISTS(SELECT 1 FROM commands WHERE stream_id=$3 AND state IN ('pending','accepted'))
        AND NOT EXISTS(SELECT 1 FROM deleted_intents WHERE ticket_id=$1)",
        params![ticket.id.to_string(), failed.id.to_string(), failed.stream_id.to_string()], |r| r.get(0))?)
}

pub(super) fn can_skip_mcp(
    tx: &Transaction<'_>,
    ticket: &Ticket,
    failed: &RunnerCommand,
    mcp: &str,
) -> Result<bool> {
    if blocked_mcp(failed).is_none_or(|(id, _, _)| id != mcp)
        || !can_restart_mcp(tx, ticket, failed)?
    {
        return Ok(false);
    }
    Ok(true)
}

pub(super) fn retry_failed(tx: &Transaction<'_>, id: TicketId, body: &RetryTask) -> Result<Ticket> {
    retry_failed_inner(tx, id, body, false)
}

fn continuation_assignment_matches(
    current: Option<CommandId>,
    owner: &Workstream,
    failed: &RunnerCommand,
) -> bool {
    current == Some(failed.id)
        && owner.id == failed.stream_id
        && owner.runner_id == failed.runner_id
        && owner.ownership_epoch == failed.ownership_epoch
}

pub(super) fn continue_failed_agent(
    tx: &Transaction<'_>,
    ticket: &mut Ticket,
    failed: &RunnerCommand,
) -> Result<()> {
    let owner = super::work::stream(tx, failed.stream_id)?;
    if !continuation_assignment_matches(ticket.execution_command, &owner, failed)
        || failed.kind != CommandKind::RunAgent
        || failed.state != CommandState::Failed
        || owner.project_id != ticket.project_id
        || owner.ticket_ids.as_slice() != [ticket.id]
        || failed.requires_target_git()
        || failed
            .agent_spec
            .as_ref()
            .is_none_or(|s| s.read_only || !matches!(s.role.as_str(), "" | "implementer"))
        || !matches!(&failed.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed)
        || !tx.query_row(
            "SELECT id=$1 FROM commands WHERE stream_id=$2 ORDER BY rowid DESC NULLS LAST LIMIT 1",
            params![failed.id.to_string(), owner.id.to_string()],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(StoreError::WorkConflict);
    }
    let restart = missing_session::recovery_prompt(tx, failed)?;
    if !missing_session::lost_worker(failed)
        && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM questions WHERE command_id=$1 AND state<>'answered')",
            [failed.id.to_string()],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(StoreError::WorkConflict);
    }
    let (model, skills, mcps) =
        super::session_options::implementation_continuation(tx, ticket, failed)?;
    let mut next = Store::enqueue_intent_recovery(
        tx,
        owner.id,
        &EnqueueCommand {
            request_id: RequestId::new(),
            expected_revision: owner.revision,
            kind: CommandKind::RunAgent,
            prompt: Some(
                restart
                    .clone()
                    .unwrap_or_else(|| INTENT_RECOVERY_PROMPT.into()),
            ),
        },
        restart.is_none().then_some(failed.id),
        Some(&model),
        (&skills, &mcps),
        &ticket.key,
    )?;
    if next.workspace_spec != failed.workspace_spec {
        return Err(StoreError::WorkConflict);
    }
    super::validation::defer_publication(tx, &mut next)?;
    tx.execute(
        "UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2 AND agent_id=$3",
        params![
            next.id.to_string(),
            ticket.id.to_string(),
            failed.id.to_string()
        ],
    )?;
    ticket.execution_command = Some(next.id);
    // The continuation is already executable, not awaiting a new assignment.
    // A queued lifecycle lets source routing demote this running assignment.
    ticket.status = super::intent_state::implementation_state(next.kind, next.state, false, false);
    super::routing::note(
        tx,
        ticket,
        if restart.is_some() {
            "Die ursprüngliche OpenCode-Session fehlt. Neuer Kontext übernimmt im erhaltenen Arbeitsbereich die aktuellen Anweisungen und gleicht vorhandene Änderungen ab; frühere Aktionen werden nicht erneut zugestellt."
        } else {
            INTENT_CONTINUED_AFTER_FAILURE_NOTE
        },
    )?;
    event(
        tx,
        "task.session_recovered",
        ticket.id.to_string(),
        &serde_json::json!({
            "ticket":ticket,"previous_command":failed.id,"command":next.id
        }),
    )
}

pub(super) fn recover_lost_worker(
    tx: &Transaction<'_>,
    ticket: &mut Ticket,
    failed: &RunnerCommand,
) -> Result<bool> {
    if !missing_session::lost_worker(failed) {
        return Ok(false);
    }
    if stopped_recovery_blocked(tx, failed)? {
        return Ok(true);
    }
    continue_failed_agent(tx, ticket, failed)?;
    Ok(true)
}

#[path = "tasks/publication_recovery.rs"]
mod publication_recovery;
#[path = "tasks/submission.rs"]
mod submission;
pub(super) use submission::{submit_configured, submit_in_transaction};

#[path = "tasks/retry.rs"]
mod retry;
use retry::retry_failed_inner;

mod actions;
