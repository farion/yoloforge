use super::*;

const MERGER_POLICY_MARKER: &str = "factory_merge_policy=pinned-target-v2";
const OLD_MERGER_PREFLIGHT: &str =
    "Merger konnte nicht starten: Projektordner enthaelt eigene Aenderungen; nichts ueberschrieben";

/// The Merger may only publish through this path if its parent is an approved
/// publication command and that exact source has a Reviewer or operator approval.
pub(super) fn reviewed_source(
    tx: &Connection,
    command: &RunnerCommand,
) -> Result<Option<(RunnerCommand, RunnerCommand)>> {
    let Some(spec) = command.agent_spec.as_ref() else {
        return Ok(None);
    };
    let approval = if direct_merge_source(command).is_some() {
        command.clone()
    } else if spec.role == MERGER_ROLE {
        let Some(parent) = spec
            .prompt
            .lines()
            .next()
            .and_then(|line| line.strip_prefix(MERGE_PARENT_PREFIX))
            .and_then(|id| id.parse::<CommandId>().ok())
        else {
            return Ok(None);
        };
        let Some(found) = super::command_storage::select(
            tx,
            "SELECT c.id FROM commands c JOIN command_agents a ON a.command_id=c.id
             WHERE c.id=$1 AND c.stream_id=$2 AND a.role=$3 AND a.direct_merge_prompt",
            params![
                parent.to_string(),
                command.stream_id.to_string(),
                MERGER_ROLE
            ],
        )?
        .pop() else {
            return Ok(None);
        };
        found
    } else {
        return Ok(None);
    };
    let Some(source) = direct_merge_source(&approval) else {
        return Ok(None);
    };
    let approved = super::command_storage::select(
        tx,
        "SELECT source.id FROM commands source
        WHERE source.id=$1 AND source.stream_id=$2 AND source.state='succeeded'
          AND (EXISTS(SELECT 1 FROM validations v JOIN commands reviewer ON reviewer.id=v.reviewer_id
            LEFT JOIN command_results rr ON rr.command_id=reviewer.id
            WHERE v.source_id=source.id AND v.retired=0 AND reviewer.state='succeeded'
            AND (rr.reviewer_action='approve'
            OR EXISTS(SELECT 1 FROM events e WHERE e.kind='validation.rework_limit_reached'
               AND e.aggregate_id=v.ticket_id AND e.source_command_id=source.id
               AND e.reviewer_id=reviewer.id)))
            OR EXISTS(SELECT 1 FROM events e WHERE e.kind='publication.manually_approved'
              AND e.source_command_id=source.id
              AND e.command_id=$3))",
        params![source.to_string(), command.stream_id.to_string(), approval.id.to_string()],
    )?.pop();
    Ok(approved
        .filter(implementation_complete)
        .map(|s| (approval, s)))
}

fn failed_merger_attempts(tx: &Connection, stream: StreamId, source: CommandId) -> Result<u32> {
    Ok(tx.query_row(
        "SELECT COUNT(*) FROM commands m
         JOIN command_agents ma ON ma.command_id=m.id
         LEFT JOIN command_results mr ON mr.command_id=m.id
         JOIN commands approval ON approval.stream_id=m.stream_id
         JOIN command_agents aa ON aa.command_id=approval.id
         WHERE m.stream_id=$1 AND m.state IN ('succeeded','failed')
           AND m.rowid > COALESCE((
             SELECT MAX(start.rowid) FROM events e JOIN commands start
               ON start.id=e.command_id
             WHERE e.kind='publication.manually_approved' AND start.stream_id=$1
               AND e.source_command_id=$3
               AND e.retry_of_command_id IS NULL
           ),0)
           AND ma.role=$2
           AND aa.role=$2
           AND aa.merge_source=$3
           AND ma.merge_parent=approval.id
           AND NOT COALESCE(mr.publication_confirmed_prefix,false)",
        params![stream.to_string(), MERGER_ROLE, source.to_string()],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/merger/support/counts_failed_agent_merges_not_direct_integration_or_confirmed_merges.rs"));

fn reviewed_delivery(tx: &Transaction<'_>, project: Option<ProjectId>) -> Result<()> {
    let scope = crate::background::project_scope(project, "t.project_id");
    let rows = {
        let mut stmt = tx.prepare(&format!("SELECT t.id,c.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
            JOIN commands c ON c.id=t.execution_command
            LEFT JOIN delivery_retries scan ON scan.ticket_id=t.id AND scan.step='main-confirmation'
            WHERE {scope} AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued') AND c.state IN ('succeeded','failed')
              AND NOT p.paused AND NOT t.draft
              AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
              AND NOT EXISTS(SELECT 1 FROM draft_resets d WHERE d.stream_id=c.stream_id)
              AND NOT EXISTS(SELECT 1 FROM commands n WHERE n.stream_id=c.stream_id AND n.rowid>c.rowid
                  AND (n.state IN ('pending','accepted') OR n.kind='run_agent'))
               AND t.status<>$2 AND t.status NOT IN ('state_unresolved','legacy_factory_confirmed')
               AND COALESCE(scan.next_ms,0)<=$1
             ORDER BY COALESCE(scan.next_ms,0),c.rowid NULLS FIRST,c.id LIMIT 16"))?;
        let rows = stmt.query_map(
            params![crate::unix_ms(), TicketState::MergerExhausted.code()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )?;
        rows.collect::<pg::Result<Vec<_>>>()?
    };
    let ids = rows
        .iter()
        .map(|(id, _)| id.parse().map_err(|_| StoreError::Internal))
        .collect::<Result<Vec<TicketId>>>()?;
    let cmd_ids = rows
        .iter()
        .map(|(_, id)| id.parse().map_err(|_| StoreError::Internal))
        .collect::<Result<Vec<CommandId>>>()?;
    let latest_commands = super::command_storage::for_ids(tx, &cmd_ids)?;
    for (latest, mut ticket) in latest_commands
        .into_iter()
        .zip(super::relational::tickets_for_ids(tx, &ids)?)
    {
        super::delivery::defer(tx, ticket.id, "main-confirmation")?;
        if ticket.status == TicketState::MergerExhausted {
            continue;
        }
        let summary = match &latest.result {
            Some(CommandOutput::Agent { agent }) => agent.summary.as_str(),
            _ => "",
        };
        if review_snapshot_retry_pending(&latest)
            && tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduler_runs r WHERE r.ticket_id=$1 AND r.agent_id=$2)",
                params![ticket.id.to_string(), latest.id.to_string()], |r| r.get::<_, bool>(0))?
        {
            // The source command is the durable recovery job. Its eligibility
            // can change as the archive finishes or the runner reconnects.
            if !super::manual_sessions::held(tx, latest.stream_id)?
                && super::validation::can_review_report(tx, &latest)? {
                ticket.status = TicketState::Validating;
                ticket.routing_note.clear();
                super::scheduler::save_ticket(tx, &mut ticket)?;
            } else if ticket.status != TicketState::SnapshotRetry {
                ticket.status = TicketState::SnapshotRetry;
                ticket.routing_note = SNAPSHOT_RETRY_NOTE.into();
                super::scheduler::save_ticket(tx, &mut ticket)?;
            }
            continue;
        }
        let Some((approval, source)) = reviewed_source(tx, &latest)? else {
            continue;
        };
        let owner = super::work::stream(tx, latest.stream_id)?;
        if owner.runner_id != source.runner_id
            || owner.ownership_epoch != source.ownership_epoch
            || owner.runner_id != latest.runner_id
            || owner.ownership_epoch != latest.ownership_epoch
        {
            continue;
        }
        use factory_protocol::project_sync::IntegrationStatus;
        let integration = super::project_integrations::intent_entry(tx, source.id)?;
        if let Some(row) = &integration {
            if row.status == IntegrationStatus::Integrated {
                if row.factory_integrated() {
                    super::tasks::set_publication_state(
                        tx,
                        &owner,
                        latest.id,
                        TicketState::Done,
                        INTEGRATION_CONFIRMED_NOTE,
                    )?;
                    super::delivery::clear(tx, ticket.id, "integration")?;
                    super::delivery::clear(tx, ticket.id, "main-confirmation")?;
                } else {
                    let reason = row.delivery_reason.clone().ok_or(StoreError::Internal)?;
                    let state = TicketState::TargetMainPending;
                    if ticket.status != state {
                        ticket.status = state;
                        ticket.routing_note = reason.clone();
                        super::scheduler::save_ticket(tx, &mut ticket)?;
                    }
                    if row.blocker.is_some() {
                        super::desktop::require_intent_attention(tx, &ticket, &reason)?;
                    }
                }
                continue;
            }
            let state = super::intent_state::integration_state(row);
            let reason = row
                .delivery_reason
                .clone()
                .unwrap_or_else(|| state.explanation(true).into());
            if ticket.status != state || ticket.routing_note != reason {
                ticket.status = state;
                ticket.routing_note = reason;
                super::scheduler::save_ticket(tx, &mut ticket)?;
            }
            if row.status == IntegrationStatus::Proposed {
                continue;
            }
            if row.blocker.as_deref() == Some("git_failed") {
                super::desktop::require_intent_attention(tx,&ticket,
                    "Git-Integration fehlgeschlagen. Factory-Log und Git-Speicher prüfen; der gespeicherte Stand wird automatisch erneut versucht.")?;
            }
            // All central conflicts are owned by the project Merger, never by
            // the originating Intent's runner/worktree.
            continue;
        }
        if super::sessions::closed(tx, source.session_root())? {
            continue;
        }
        if publication_was_confirmed(summary) && latest.state == CommandState::Succeeded {
            super::tasks::set_publication_state(
                tx,
                &owner,
                latest.id,
                TicketState::Done,
                "Ergebnis auf dem Zielbranch bestätigt.",
            )?;
            super::delivery::clear(tx, ticket.id, "integration")?;
            continue;
        }
        if failed_merger_attempts(tx, latest.stream_id, source.id)? >= 1
            && !super::agent_policy::available(tx, super::agent_policy::Repair::Intent(ticket.id))?
        {
            ticket.status = TicketState::MergerExhausted;
            ticket.routing_note = MERGER_ATTEMPTS_EXHAUSTED_NOTE.into();
            super::scheduler::save_ticket(tx, &mut ticket)?;
            super::delivery::clear(tx, ticket.id, "integration")?;
            super::desktop::require_intent_attention(tx, &ticket,
                "Der automatische Merger-Reparaturversuch ist beendet. Git-Fehler im Runner-Log prüfen; weitere Reparatur bewusst starten.")?;
            continue;
        }
        // Migrate previously parked checkouts back into automatic recovery.
        if ticket.status == TicketState::IntegrationCheckoutBlocked {
            super::delivery::clear(tx, ticket.id, "integration")?;
        }
        let note = INTEGRATION_RETRY_NOTE;
        let state = TicketState::IntegrationRetry;
        if ticket.status != state {
            ticket.status = state;
            ticket.routing_note = note.into();
            super::scheduler::save_ticket(tx, &mut ticket)?;
        }
        if !super::delivery::ready(tx, ticket.id, "integration")? {
            continue;
        }
        super::delivery::defer(tx, ticket.id, "integration")?;
        // Compatibility with completed delivery commands from older runners
        // and local-checkout publication. New runners retain technical failures
        // in the original command. Only the recorded conflict outcome may
        // authorize a content-resolution turn, never arbitrary diagnostic text.
        let merge = tx
            .query_row(
                "SELECT COALESCE(publication_conflict,false)
            FROM command_results WHERE command_id=$1",
                [latest.id.to_string()],
                |r| r.get::<_, bool>(0),
            )
            .optional()?
            .unwrap_or(false);
        if merge
            && !super::agent_policy::available(tx, super::agent_policy::Repair::Intent(ticket.id))?
        {
            ticket.status = TicketState::MergerExhausted;
            ticket.routing_note = MERGER_ATTEMPTS_EXHAUSTED_NOTE.into();
            super::scheduler::save_ticket(tx, &mut ticket)?;
            super::desktop::require_intent_attention(tx, &ticket, &ticket.routing_note)?;
            continue;
        }
        let (model, prompt) = if merge {
            let model = match super::models::role_selection(tx, owner.project_id, MERGER_ROLE) {
                Ok(model) => model,
                Err(StoreError::Invalid(_)) => continue,
                Err(error) => return Err(error),
            };
            // Retry in the same worktree, against a newly pinned target.
            let diagnosis: String = summary
                .split("\n\nAgentenergebnis:")
                .next()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .take(2048)
                .collect();
            (model, format!("{MERGE_PARENT_PREFIX}{}\n{MERGER_RECOVERY_PROMPT_MARKER}\n{REVIEWED_MERGER_POLICY}\n{}",
                approval.id, embedded_prompt!("merger/retry-reviewed-delivery.md", diagnosis = diagnosis)))
        } else {
            (None, format!("{DIRECT_MERGE_PREFIX}{}", source.id))
        };
        tx.execute_batch("SAVEPOINT reviewed_delivery")?;
        match Store::enqueue_reviewed_delivery(
            tx,
            &owner,
            &EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: owner.revision,
                kind: CommandKind::RunAgent,
                prompt: Some(prompt),
            },
            model.as_ref(),
            &source,
            &ticket.key,
        ) {
            Ok(mut next) => {
                if merge {
                    super::agent_policy::claim(
                        tx,
                        super::agent_policy::Repair::Intent(ticket.id),
                        next.id,
                    )?;
                }
                if !merge {
                    // A direct retry has a new command ID. Carry forward only
                    // an approval already bound to the same immutable source.
                    let prior_seq: Option<u64> = tx
                        .query_row(
                            "SELECT sequence FROM events
                        WHERE kind='publication.manually_approved' AND aggregate_id=$1
                          AND command_id=$2 AND source_command_id=$3
                        ORDER BY sequence DESC NULLS LAST LIMIT 1",
                            params![
                                ticket.id.to_string(),
                                approval.id.to_string(),
                                source.id.to_string()
                            ],
                            |r| r.get(0),
                        )
                        .optional()?;
                    if let Some(seq) = prior_seq {
                        let mut evidence =
                            super::structured_storage::event_payloads_by_sequences(tx, &[seq])?
                                .remove(&seq)
                                .ok_or(StoreError::Internal)?;
                        evidence["command_id"] = serde_json::json!(next.id);
                        evidence["retry_of"] = serde_json::json!(approval.id);
                        event(
                            tx,
                            "publication.manually_approved",
                            ticket.id.to_string(),
                            &evidence,
                        )?;
                    }
                }
                if merge {
                    next.agent_spec
                        .as_mut()
                        .ok_or(StoreError::Internal)?
                        .prompt
                        .push_str(&embedded_prompt!(
                            "merger/reviewed-delivery-refs.md",
                            approval_id = approval.id,
                            command_id = next.id
                        ));
                }
                if merge {
                    super::work::save_command(tx, &next, "pending")?;
                }
                tx.execute(
                    "UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2 AND agent_id=$3",
                    params![
                        next.id.to_string(),
                        ticket.id.to_string(),
                        latest.id.to_string()
                    ],
                )?;
                ticket.execution_command = Some(next.id);
                ticket.status = TicketState::IntegrationQueued;
                ticket.routing_note = if merge {
                    "Merger gleicht den geprüften Stand mit dem Zielbranch ab."
                } else {
                    "Übernahme des geprüften Stands eingereiht."
                }
                .into();
                super::scheduler::save_ticket(tx, &mut ticket)?;
                event(
                    tx,
                    "publication.retry_queued",
                    ticket.id.to_string(),
                    &serde_json::json!({
                        "previous_command":latest.id, "command_id":next.id, "source_command_id":source.id, "merger":merge,
                    }),
                )?;
            }
            Err(
                error @ (StoreError::WorkConflict
                | StoreError::RevisionConflict(_)
                | StoreError::Invalid(_)),
            ) => {
                tx.execute_batch("ROLLBACK TO reviewed_delivery")?;
                eprintln!(
                    "Reviewed delivery deferred for {} ({}): {error:?}",
                    ticket.key, latest.id
                );
            }
            Err(error) => return Err(error),
        }
        tx.execute_batch("RELEASE reviewed_delivery")?;
    }
    Ok(())
}

/// Retire commands the new runner cannot execute. Never rewrite an accepted
/// command: its former runner may already have touched Git.
fn retire_removed_pending_commands(tx: &Transaction<'_>, project: Option<ProjectId>) -> Result<()> {
    let commands = super::command_storage::select(
        tx,
        &format!("SELECT c.id FROM commands c LEFT JOIN command_agents ca ON ca.command_id=c.id
         JOIN streams s ON s.id=c.stream_id
         WHERE {} AND c.state='pending' AND (ca.role=$1 OR c.kind IN ('review_checkpoint','integrate_review'))",
            crate::background::project_scope(project,"s.project_id")),
        [APPROVED_PUBLICATION_ROLE],
    )?;
    for mut command in commands {
        let mut owner = super::work::stream(tx, command.stream_id)?;
        let replacement = command
            .agent_spec
            .as_ref()
            .filter(|spec| spec.role == APPROVED_PUBLICATION_ROLE)
            .and_then(|spec| spec.prompt.parse::<CommandId>().ok());
        command.state = CommandState::Failed;
        if let Some(source) = replacement {
            // This record will not be executed. Keep only the link needed to
            // verify the review and enqueue a fresh Merger command.
            let spec = command.agent_spec.as_mut().ok_or(StoreError::Internal)?;
            spec.role = MERGER_ROLE.into();
            spec.prompt = format!("{DIRECT_MERGE_PREFIX}{source}");
        }
        super::work::save_command(tx, &command, "failed")?;
        super::work::save_stream(tx, &mut owner, StreamState::Blocked)?;
        if replacement.is_none() || reviewed_source(tx, &command)?.is_none() {
            let note = "Alter Git-Auftrag entfernt. Lösung: Den vorhandenen Arbeitsstand in einem neuen Intent zur Prüfung einreichen.";
            super::tasks::set_publication_state(
                tx,
                &owner,
                command.id,
                TicketState::RecoveryQueued,
                note,
            )?;
            super::desktop::require_execution_attention(tx, &owner, command.id, note)?;
        }
    }
    Ok(())
}

fn uncommitted_result_prefix() -> String {
    format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: {MERGER_UNCOMMITTED_RESULT}\n")
}

fn attempted_current_recovery(command: &RunnerCommand) -> bool {
    is_merger_recovery(command)
        && command
            .agent_spec
            .as_ref()
            .is_some_and(|spec| spec.prompt.lines().any(|line| line == MERGER_POLICY_MARKER))
}

pub(super) fn can_recover(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<bool> {
    if attempted_current_recovery(command) {
        return Ok(false);
    }
    let Some(CommandOutput::Agent { agent }) = &command.result else {
        return Ok(false);
    };
    if agent.summary.starts_with(&uncommitted_result_prefix()) {
        return Ok(true);
    }
    if agent.summary == OLD_MERGER_PREFLIGHT {
        return Ok(!tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM runtime_bindings WHERE command_id=$1)",
            [command.id.to_string()],
            |row| row.get::<_, bool>(0),
        )?);
    }
    Ok(false)
}

pub(super) fn publication_attention_reason(
    tx: &Transaction<'_>,
    command: &RunnerCommand,
) -> Result<Option<&'static str>> {
    if command
        .agent_spec
        .as_ref()
        .is_some_and(|s| s.defer_publication || s.role == APPROVED_PUBLICATION_ROLE)
        || reviewed_source(tx, command)?.is_some()
    {
        return Ok(None);
    }
    let Some(CommandOutput::Agent { agent }) = &command.result else {
        return Ok(None);
    };
    let merger = command
        .agent_spec
        .as_ref()
        .is_some_and(|spec| spec.role == MERGER_ROLE);
    if merger && !publication_was_confirmed(&agent.summary) {
        if can_recover(tx, command)? {
            return Ok(None);
        }
        return Ok(Some(
            "Merger hat die Übernahme nicht abgeschlossen; Änderungen bleiben erhalten.",
        ));
    }
    Ok((publication_was_blocked(&agent.summary)
        && !agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX))
    .then_some("Die Übernahme in den Zielbranch ist blockiert. Der Arbeitsstand bleibt erhalten."))
}

fn find_existing_publication_problems(tx: &Transaction<'_>) -> Result<()> {
    // Older servers recorded the actual runner failure without an attention event.
    // Never backfill an inferred problem from a missing success confirmation alone.
    let mut query = tx.prepare(
        "SELECT t.id,c.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
         JOIN commands c ON c.id=t.execution_command
         LEFT JOIN command_agents ca ON ca.command_id=c.id
         LEFT JOIN command_results cr ON cr.command_id=c.id
         WHERE factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued') AND NOT t.draft AND NOT p.paused
           AND c.state IN ('succeeded','failed')
           AND (c.rowid=(SELECT MAX(n.rowid) FROM commands n WHERE n.stream_id=c.stream_id)
                OR (COALESCE(cr.publication_conflict,false)
                    AND EXISTS(SELECT 1 FROM commands m JOIN command_agents ma ON ma.command_id=m.id
                        WHERE m.stream_id=c.stream_id AND m.rowid>c.rowid
                        AND m.rowid=(SELECT MAX(n.rowid) FROM commands n WHERE n.stream_id=c.stream_id)
                        AND m.state IN ('succeeded','failed') AND ma.role=$1)))
           AND (ca.role=$1 OR COALESCE(cr.publication_blocked,false) OR COALESCE(cr.publication_conflict,false))
           AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
           AND NOT EXISTS(SELECT 1 FROM events e WHERE e.kind=$2 AND e.aggregate_id=t.id
                AND e.command_id=c.id)",
    )?;
    let rows = query
        .query_map(params![MERGER_ROLE, INTENT_ATTENTION_EVENT], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let ids = rows
        .iter()
        .map(|(id, _)| id.parse().map_err(|_| StoreError::Internal))
        .collect::<Result<Vec<TicketId>>>()?;
    let cmd_ids = rows
        .iter()
        .map(|(_, id)| id.parse().map_err(|_| StoreError::Internal))
        .collect::<Result<Vec<CommandId>>>()?;
    let commands = super::command_storage::for_ids(tx, &cmd_ids)?;
    for (command, ticket) in commands
        .into_iter()
        .zip(super::relational::tickets_for_ids(tx, &ids)?)
    {
        let superseded_conflict = matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX))
            && tx.query_row("SELECT EXISTS(SELECT 1 FROM commands m JOIN command_agents ma ON ma.command_id=m.id
                JOIN commands c ON c.stream_id=m.stream_id
                WHERE c.id=$1 AND m.rowid>c.rowid AND ma.role=$2)",
                params![command.id.to_string(), MERGER_ROLE], |r| r.get::<_, bool>(0))?;
        let reason = if superseded_conflict {
            Some("Die Übernahme ist blockiert. Nicht integrierte Änderungen bleiben erhalten.")
        } else {
            publication_attention_reason(tx, &command)?
        };
        if let Some(reason) = reason {
            super::desktop::require_intent_attention(tx, &ticket, reason)?;
        }
    }
    Ok(())
}

pub(super) fn owns_conflict(original: &RunnerCommand, owner: &Workstream) -> bool {
    original.runner_id == owner.runner_id
        && original.ownership_epoch == owner.ownership_epoch
        && !owner.ticket_ids.is_empty()
        && !original.requires_target_git()
        && original.agent_spec.as_ref().is_some_and(|spec| {
            !spec.read_only
                && !spec.defer_publication
                && spec.role != MERGER_ROLE
                && !factory_protocol::directs::is_manual_role(&spec.role)
        })
        && matches!(&original.result, Some(CommandOutput::Agent { agent })
            if agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX))
        && original
            .workspace_spec
            .as_ref()
            .and_then(|s| s.setup.as_ref())
            .is_some_and(|setup| {
                setup.repository_path.is_empty()
                    && (managed_repository(&setup.repository_source)
                        || super::work::absolute_runner_path(&setup.repository_source))
            })
}

impl Store {
    /// A real merge conflict is attempted once, with a bounded recovery for
    /// an old checkout preflight failure or an uncommitted Merger result.
    pub fn merger_tick(&self) -> Result<()> {
        self.merger_tick_in(None)
    }

    pub(crate) fn merger_project_tick(&self, project: ProjectId) -> Result<()> {
        self.merger_tick_in(Some(project))
    }

    fn merger_tick_in(&self, project: Option<ProjectId>) -> Result<()> {
        let mut db = self.0.background("orchestration")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        retire_removed_pending_commands(&tx, project)?;
        reviewed_delivery(&tx, project)?;
        let scope = crate::background::project_scope(project, "s.project_id");
        let rows = super::command_storage::select(
            &tx,
            &format!("SELECT c.id FROM commands c JOIN streams s ON s.id=c.stream_id
             LEFT JOIN command_agents ca ON ca.command_id=c.id
             LEFT JOIN command_results cr ON cr.command_id=c.id
             JOIN active_projects p ON p.id=s.project_id
              WHERE {scope} AND NOT p.paused
                AND c.kind='run_agent'
                AND c.rowid=(SELECT MAX(n.rowid) FROM commands n WHERE n.stream_id=c.stream_id)
                AND (
                    (c.state='succeeded'
                     AND COALESCE(ca.role,'') NOT IN ($1,'direct')
                     AND COALESCE(cr.publication_conflict,false)
                     AND EXISTS(SELECT 1 FROM archive_status a WHERE a.command_id=
                         CASE WHEN ca.role=$2 THEN ca.approved_publication_source ELSE c.id END
                         AND a.final_scan_complete))
                    OR (c.state='succeeded'
                        AND ca.role=$1
                        AND COALESCE(cr.merger_uncommitted,false)
                        AND EXISTS(SELECT 1 FROM archive_status a WHERE a.command_id=c.id AND a.final_scan_complete))
                    OR (c.state='failed' AND ca.role=$1
                        AND cr.agent_phase='failed'
                        AND COALESCE(cr.old_merger_preflight,false)
                        AND NOT EXISTS(SELECT 1 FROM runtime_bindings r WHERE r.command_id=c.id))
                )
             ORDER BY c.rowid NULLS FIRST"),
            params![MERGER_ROLE, APPROVED_PUBLICATION_ROLE],
        )?;
        for latest in rows {
            if reviewed_source(&tx, &latest)?.is_some() {
                continue;
            }
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM scheduler_runs WHERE agent_id=$1)",
                [latest.id.to_string()],
                |r| r.get::<_, bool>(0),
            )? {
                continue;
            }
            let recovery = latest
                .agent_spec
                .as_ref()
                .is_some_and(|spec| spec.role == MERGER_ROLE);
            let original = if recovery {
                if attempted_current_recovery(&latest) {
                    continue;
                }
                let Some(parent) = latest
                    .agent_spec
                    .as_ref()
                    .and_then(|spec| spec.prompt.lines().next())
                    .and_then(|line| line.strip_prefix(MERGE_PARENT_PREFIX))
                    .and_then(|id| id.parse::<CommandId>().ok())
                else {
                    continue;
                };
                let Some(found) = super::command_storage::select(
                    &tx,
                    "SELECT c.id FROM commands c
                     LEFT JOIN command_agents ca ON ca.command_id=c.id
                     JOIN archive_status a ON a.command_id=
                         CASE WHEN ca.role=$3 THEN ca.approved_publication_source ELSE c.id END
                     WHERE c.id=$1 AND c.stream_id=$2 AND c.state='succeeded' AND a.final_scan_complete",
                    params![parent.to_string(), latest.stream_id.to_string(), APPROVED_PUBLICATION_ROLE],
                )?.pop() else { continue; };
                found
            } else {
                latest.clone()
            };
            let owner = super::work::stream(&tx, original.stream_id)?;
            if !owns_conflict(&original, &owner)
                || super::sessions::closed(&tx, original.session_root())?
                || (recovery
                    && (latest.workspace_spec != original.workspace_spec
                        || latest.runner_id != owner.runner_id
                        || latest.ownership_epoch != owner.ownership_epoch))
            {
                continue;
            }
            let mut tickets = Vec::new();
            for ticket in super::relational::tickets_for_ids(&tx, &owner.ticket_ids)? {
                if ticket.execution_command == Some(latest.id)
                    && ticket.status != TicketState::Cancelled
                    && (!recovery || ticket.status.lifecycle() == TicketState::RecoveryQueued)
                {
                    tickets.push(ticket);
                }
            }
            if tickets.is_empty() {
                continue;
            }
            let mut allowed = true;
            for ticket in &tickets {
                if !super::agent_policy::available(
                    &tx,
                    super::agent_policy::Repair::Intent(ticket.id),
                )? {
                    allowed = false;
                    break;
                }
            }
            if !allowed {
                continue;
            }
            let model = match super::models::role_selection(&tx, owner.project_id, MERGER_ROLE) {
                Ok(Some(model)) => model,
                Ok(None) | Err(StoreError::Invalid(_)) => continue,
                Err(err) => return Err(err),
            };
            let marker = if recovery {
                format!("{MERGER_RECOVERY_PROMPT_MARKER}\n")
            } else {
                String::new()
            };
            let prompt = format!(
                "{MERGE_PARENT_PREFIX}{}\n{marker}{MERGER_POLICY_MARKER}\n{}",
                original.id,
                embedded_prompt!("merger/resolve-conflict.md", original_id = original.id)
            );
            tx.execute_batch("SAVEPOINT merge_result")?;
            let result = Store::enqueue_with_pins(
                &tx,
                owner.id,
                &EnqueueCommand {
                    request_id: RequestId::new(),
                    expected_revision: owner.revision,
                    kind: CommandKind::RunAgent,
                    prompt: Some(prompt),
                },
                None,
                MERGER_ROLE,
                Some(&model),
                Some((&Default::default(), &McpProfile::default())),
                None,
                false,
                original
                    .intent_key
                    .as_deref()
                    .or_else(|| (tickets.len() == 1).then(|| tickets[0].key.as_str())),
            );
            match result {
                Ok(merge) => {
                    if recovery && merge.workspace_spec != original.workspace_spec {
                        tx.execute_batch("ROLLBACK TO merge_result; RELEASE merge_result")?;
                        continue;
                    }
                    for mut ticket in tickets {
                        super::agent_policy::claim(
                            &tx,
                            super::agent_policy::Repair::Intent(ticket.id),
                            merge.id,
                        )?;
                        ticket.execution_command = Some(merge.id);
                        ticket.status = TicketState::IntegrationQueued;
                        ticket.revision.0 += 1;
                        ticket.updated_unix_ms = super::super::unix_ms();
                        ticket.routing_note = if recovery {
                            "Merger zur Wiederaufnahme eingereiht; ursprünglicher Snapshot bleibt erhalten."
                        } else { "Merger bearbeitet einen Git-Konflikt." }.into();
                        super::relational::save_ticket_header(&tx, &mut ticket)?;
                        tx.execute("UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2 AND agent_id=$3",
                            params![merge.id.to_string(), ticket.id.to_string(), latest.id.to_string()])?;
                        if recovery {
                            event(
                                &tx,
                                "task.merger_recovered",
                                ticket.id.to_string(),
                                &serde_json::json!({
                                    "previous_command": latest.id, "command": merge.id, "snapshot_command": original.id,
                                }),
                            )?;
                        }
                        event(&tx, "ticket.updated", ticket.id.to_string(), &ticket)?;
                    }
                }
                Err(
                    StoreError::Invalid(_)
                    | StoreError::WorkConflict
                    | StoreError::RevisionConflict(_),
                ) => tx.execute_batch("ROLLBACK TO merge_result")?,
                Err(error) => return Err(error),
            }
            tx.execute_batch("RELEASE merge_result")?;
        }
        find_existing_publication_problems(&tx)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/merger/tests.rs"]
mod tests;
