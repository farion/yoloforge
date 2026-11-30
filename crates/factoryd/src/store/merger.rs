use super::*;

const MERGER_POLICY_MARKER: &str = "factory_merge_policy=pinned-target-v2";
const OLD_MERGER_PREFLIGHT: &str = "Merger konnte nicht starten: Projektordner enthaelt eigene Aenderungen; nichts ueberschrieben";

/// The Merger may only publish through this path if its parent is an approved
/// publication command and that exact source has a Reviewer or operator approval.
pub(super) fn reviewed_source(tx: &Connection, command: &RunnerCommand) -> Result<Option<(RunnerCommand, RunnerCommand)>> {
    let Some(spec) = command.agent_spec.as_ref() else { return Ok(None) };
    let approval = if direct_merge_source(command).is_some() {
        command.clone()
    } else if spec.role == MERGER_ROLE {
        let Some(parent) = spec.prompt.lines().next().and_then(|line| line.strip_prefix(MERGE_PARENT_PREFIX))
            .and_then(|id| id.parse::<CommandId>().ok()) else { return Ok(None) };
        let raw: Option<String> = tx.query_row("SELECT data FROM commands WHERE id=?1 AND stream_id=?2
                AND json_extract(data,'$.agent_spec.role')=?3 AND instr(json_extract(data,'$.agent_spec.prompt'),?4)=1",
            params![parent.to_string(), command.stream_id.to_string(), MERGER_ROLE, DIRECT_MERGE_PREFIX], |r| r.get(0)).optional()?;
        let Some(raw) = raw else { return Ok(None) };
        serde_json::from_str(&raw)?
    } else { return Ok(None) };
    let Some(source) = direct_merge_source(&approval) else {
        return Ok(None);
    };
    let raw: Option<String> = tx.query_row("SELECT source.data FROM commands source
        WHERE source.id=?1 AND source.stream_id=?2 AND source.state='succeeded'
          AND (EXISTS(SELECT 1 FROM validations v JOIN commands reviewer ON reviewer.id=v.reviewer_id
            WHERE v.source_id=source.id AND v.retired=0 AND reviewer.state='succeeded'
            AND (json_extract(CASE WHEN json_valid(json_extract(reviewer.data,'$.result.agent.summary'))
              THEN json_extract(reviewer.data,'$.result.agent.summary') ELSE '{}' END,'$.action')='approve'
            OR EXISTS(SELECT 1 FROM events e WHERE e.kind='validation.rework_limit_reached'
               AND e.aggregate_id=v.ticket_id AND json_extract(e.payload,'$.source_command_id')=source.id
               AND json_extract(e.payload,'$.reviewer_id')=reviewer.id)))
            OR EXISTS(SELECT 1 FROM events e WHERE e.kind='publication.manually_approved'
              AND json_extract(e.payload,'$.source_command_id')=source.id
              AND json_extract(e.payload,'$.command_id')=?3))",
        params![source.to_string(), command.stream_id.to_string(), approval.id.to_string()], |r| r.get(0)).optional()?;
    Ok(raw.map(|raw| serde_json::from_str(&raw).map(|s| (approval, s))).transpose()?)
}

fn failed_merger_attempts(tx: &Connection, stream: StreamId, source: CommandId) -> Result<u32> {
    let prefix = format!("{DIRECT_MERGE_PREFIX}{source}");
    Ok(tx.query_row(
        "SELECT COUNT(*) FROM commands m JOIN commands approval ON approval.stream_id=m.stream_id
         WHERE m.stream_id=?1 AND m.state IN ('succeeded','failed')
           AND m.rowid > COALESCE((
             SELECT MAX(start.rowid) FROM events e JOIN commands start
               ON start.id=json_extract(e.payload,'$.command_id')
             WHERE e.kind='publication.manually_approved' AND start.stream_id=?1
               AND json_extract(e.payload,'$.source_command_id')=?6
               AND json_type(e.payload,'$.retry_of') IS NULL
           ),0)
           AND json_extract(m.data,'$.agent_spec.role')=?2
           AND json_extract(approval.data,'$.agent_spec.prompt')=?3
           AND instr(json_extract(m.data,'$.agent_spec.prompt'),?4 || approval.id || char(10))=1
           AND COALESCE(instr(json_extract(m.data,'$.result.agent.summary'),?5),0)<>1",
        params![stream.to_string(), MERGER_ROLE, prefix, MERGE_PARENT_PREFIX, PUBLICATION_CONFIRMED_PREFIX, source.to_string()],
        |r| r.get(0),
    )?)
}

#[test]
fn counts_failed_agent_merges_not_direct_integration_or_confirmed_merges() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE commands(id TEXT, stream_id TEXT, state TEXT, data TEXT);
        CREATE TABLE events(kind TEXT, payload TEXT)").unwrap();
    let stream = StreamId::new();
    let source = CommandId::new();
    let approval = CommandId::new();
    let insert = |id: CommandId, state, prompt: String, summary: &str| {
        db.execute("INSERT INTO commands VALUES (?1,?2,?3,?4)", params![id.to_string(),
            stream.to_string(), state, serde_json::json!({
                "agent_spec": {"role": MERGER_ROLE, "prompt": prompt},
                "result": {"agent": {"summary": summary}}
            }).to_string()]).unwrap();
    };
    insert(approval, "succeeded", format!("{DIRECT_MERGE_PREFIX}{source}"), PUBLICATION_CONFLICT_PREFIX);
    let prompt = format!("{MERGE_PARENT_PREFIX}{approval}\nResolve conflict");
    insert(CommandId::new(), "succeeded", prompt.clone(), PUBLICATION_BLOCKED_PREFIX);
    insert(CommandId::new(), "pending", prompt.clone(), "");
    insert(CommandId::new(), "succeeded", prompt.clone(), PUBLICATION_CONFIRMED_PREFIX);
    assert_eq!(failed_merger_attempts(&db, stream, source).unwrap(), 1);
    insert(CommandId::new(), "failed", prompt, "Git operation failed");
    assert_eq!(failed_merger_attempts(&db, stream, source).unwrap(), 2);
    let retry = CommandId::new();
    insert(retry, "succeeded", format!("{DIRECT_MERGE_PREFIX}{source}"), PUBLICATION_CONFLICT_PREFIX);
    db.execute("INSERT INTO events VALUES ('publication.manually_approved',?1)",
        [serde_json::json!({"command_id": retry, "source_command_id": source}).to_string()]).unwrap();
    assert_eq!(failed_merger_attempts(&db, stream, source).unwrap(), 0);
    insert(CommandId::new(), "failed", format!("{MERGE_PARENT_PREFIX}{retry}\nResolve conflict"), "Git operation failed");
    assert_eq!(failed_merger_attempts(&db, stream, source).unwrap(), 1);
}

fn reviewed_delivery(tx: &Transaction<'_>) -> Result<()> {
    let rows = {
        let mut stmt = tx.prepare("SELECT t.data,c.data FROM tickets t JOIN active_projects p ON p.id=t.project_id
            JOIN commands c ON c.id=json_extract(t.data,'$.execution_command')
            WHERE json_extract(t.data,'$.status') IN ('in_progress','blocked') AND c.state IN ('succeeded','failed')
              AND COALESCE(json_extract(p.data,'$.paused'),0)=0 AND COALESCE(json_extract(t.data,'$.draft'),0)=0
              AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
              AND NOT EXISTS(SELECT 1 FROM draft_resets d WHERE d.stream_id=c.stream_id)
              AND NOT EXISTS(SELECT 1 FROM commands n WHERE n.stream_id=c.stream_id AND n.rowid>c.rowid
                  AND (n.state IN ('pending','accepted') OR json_extract(n.data,'$.kind')='run_agent'))
            ORDER BY c.rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (ticket, latest) in rows {
        let mut ticket: Ticket = serde_json::from_str(&ticket)?;
        if ticket.routing_note == MERGER_ATTEMPTS_EXHAUSTED_NOTE { continue; }
        let latest: RunnerCommand = serde_json::from_str(&latest)?;
        let summary = match &latest.result { Some(CommandOutput::Agent { agent }) => agent.summary.as_str(), _ => "" };
        if is_implementer(&latest)
            && !latest.requires_target_git() && latest.state == CommandState::Succeeded && publication_was_blocked(summary)
            && tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduler_runs r WHERE r.ticket_id=?1 AND r.agent_id=?2)",
                params![ticket.id.to_string(), latest.id.to_string()], |r| r.get::<_, bool>(0))?
        {
            // The source command is the durable recovery job. Its eligibility
            // can change as the archive finishes or the runner reconnects.
            if ticket.status != TicketState::InProgress || ticket.routing_note != SNAPSHOT_RETRY_NOTE {
                ticket.status = TicketState::InProgress;
                ticket.routing_note = SNAPSHOT_RETRY_NOTE.into();
                super::scheduler::save_ticket(tx, &mut ticket)?;
            }
            continue;
        }
        let Some((approval, source)) = reviewed_source(tx, &latest)? else { continue };
        let owner = super::work::stream(tx, latest.stream_id)?;
        if owner.runner_id != source.runner_id || owner.ownership_epoch != source.ownership_epoch
            || owner.runner_id != latest.runner_id || owner.ownership_epoch != latest.ownership_epoch
            || super::sessions::closed(tx, source.session_root())?
        { continue; }
        if publication_was_confirmed(summary) && latest.state == CommandState::Succeeded {
            super::tasks::set_publication_state(tx, &owner, latest.id, TicketState::Done, "Ergebnis auf dem Zielbranch bestätigt.")?;
            super::delivery::clear(tx, ticket.id, "integration")?;
            continue;
        }
        if failed_merger_attempts(tx, latest.stream_id, source.id)? >= 2 {
            ticket.status = TicketState::Blocked;
            ticket.routing_note = MERGER_ATTEMPTS_EXHAUSTED_NOTE.into();
            super::scheduler::save_ticket(tx, &mut ticket)?;
            super::delivery::clear(tx, ticket.id, "integration")?;
            super::desktop::require_intent_attention(tx, &ticket,
                "Merge zweimal fehlgeschlagen. Git-Fehler im Runner-Log prüfen und beheben; danach die Übernahme manuell prüfen oder den Intent erneut einreihen.")?;
            continue;
        }
        let checkout_overlap = summary.contains(LOCAL_PUBLICATION_OVERLAP);
        // Migrate previously parked checkouts back into automatic recovery.
        if ticket.routing_note == INTEGRATION_CHECKOUT_BLOCKED_NOTE {
            super::delivery::clear(tx, ticket.id, "integration")?;
        }
        let note = INTEGRATION_RETRY_NOTE;
        if ticket.status != TicketState::InProgress || ticket.routing_note != note {
            ticket.status = TicketState::InProgress;
            ticket.routing_note = note.into();
            super::scheduler::save_ticket(tx, &mut ticket)?;
        }
        if !super::delivery::ready(tx, ticket.id, "integration")? { continue; }
        super::delivery::defer(tx, ticket.id, "integration")?;
        let merge = !summary.lines().take(2).any(|line| line.contains(LOCAL_PUBLICATION_CLEAN_PREVIEW))
            && (summary.starts_with(PUBLICATION_CONFLICT_PREFIX)
                || reviewed_merger(&latest)
                || (checkout_overlap && !summary.contains("Git output exceeds inspection limit")));
        let (model, prompt) = if merge {
            let model = match super::models::role_selection(tx, owner.project_id, MERGER_ROLE) {
                Ok(model) => model,
                Err(StoreError::Invalid(_)) => continue,
                Err(error) => return Err(error),
            };
            // Retry in the same worktree, against a newly pinned target.
            let diagnosis: String = summary.split("\n\nAgentenergebnis:").next().unwrap_or("")
                .chars().filter(|c| !c.is_control() || *c == '\n').take(2048).collect();
            (model, format!("{MERGE_PARENT_PREFIX}{}\n{MERGER_RECOVERY_PROMPT_MARKER}\n{REVIEWED_MERGER_POLICY}\n{}",
                approval.id, embedded_prompt!("merger/retry-reviewed-delivery.md", diagnosis = diagnosis)))
        } else {
            (None, format!("{DIRECT_MERGE_PREFIX}{}", source.id))
        };
        tx.execute_batch("SAVEPOINT reviewed_delivery")?;
        match Store::enqueue_reviewed_delivery(tx, &owner, &EnqueueCommand {
            request_id: RequestId::new(), expected_revision: owner.revision, kind: CommandKind::RunAgent, prompt: Some(prompt),
        }, model.as_ref(), &source) {
            Ok(mut next) => {
                if !merge {
                    // A direct retry has a new command ID. Carry forward only
                    // an approval already bound to the same immutable source.
                    let prior: Option<String> = tx.query_row("SELECT payload FROM events
                        WHERE kind='publication.manually_approved' AND aggregate_id=?1
                          AND json_extract(payload,'$.command_id')=?2 AND json_extract(payload,'$.source_command_id')=?3",
                        params![ticket.id.to_string(), approval.id.to_string(), source.id.to_string()], |r| r.get(0)).optional()?;
                    if let Some(prior) = prior {
                        let mut evidence: serde_json::Value = serde_json::from_str(&prior)?;
                        evidence["command_id"] = serde_json::json!(next.id);
                        evidence["retry_of"] = serde_json::json!(approval.id);
                        event(tx, "publication.manually_approved", ticket.id.to_string(), &evidence)?;
                    }
                }
                if merge {
                    next.agent_spec.as_mut().ok_or(StoreError::Internal)?.prompt.push_str(&embedded_prompt!(
                        "merger/reviewed-delivery-refs.md", approval_id = approval.id, command_id = next.id));
                }
                if merge {
                    super::work::save_command(tx, &next, "pending")?;
                }
                tx.execute("UPDATE scheduler_runs SET agent_id=?1 WHERE ticket_id=?2 AND agent_id=?3",
                    params![next.id.to_string(), ticket.id.to_string(), latest.id.to_string()])?;
                ticket.execution_command = Some(next.id);
                ticket.routing_note = if merge { "Merger gleicht den geprüften Stand mit dem Zielbranch ab." }
                    else { "Übernahme des geprüften Stands eingereiht." }.into();
                super::scheduler::save_ticket(tx, &mut ticket)?;
                event(tx, "publication.retry_queued", ticket.id.to_string(), &serde_json::json!({
                    "previous_command":latest.id, "command_id":next.id, "source_command_id":source.id, "merger":merge,
                }))?;
            }
            Err(error @ (StoreError::WorkConflict | StoreError::RevisionConflict(_) | StoreError::Invalid(_))) => {
                tx.execute_batch("ROLLBACK TO reviewed_delivery")?;
                eprintln!("Reviewed delivery deferred for {} ({}): {error:?}", ticket.key, latest.id);
            }
            Err(error) => return Err(error),
        }
        tx.execute_batch("RELEASE reviewed_delivery")?;
    }
    Ok(())
}

/// Retire commands the new runner cannot execute. Never rewrite an accepted
/// command: its former runner may already have touched Git.
fn retire_removed_pending_commands(tx: &Transaction<'_>) -> Result<()> {
    let rows = {
        let mut stmt = tx.prepare("SELECT data FROM commands WHERE state='pending'
            AND (json_extract(data,'$.agent_spec.role')=?1
                 OR json_extract(data,'$.kind') IN ('review_checkpoint','integrate_review'))")?;
        let rows = stmt.query_map([APPROVED_PUBLICATION_ROLE], |row| row.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for raw in rows {
        let mut command: RunnerCommand = serde_json::from_str(&raw)?;
        let mut owner = super::work::stream(tx, command.stream_id)?;
        let replacement = command.agent_spec.as_ref()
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
            super::tasks::set_publication_state(tx, &owner, command.id, TicketState::Blocked, note)?;
            super::desktop::require_execution_attention(tx, &owner, command.id, note)?;
        }
    }
    Ok(())
}

fn uncommitted_result_prefix() -> String {
    format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: {MERGER_UNCOMMITTED_RESULT}\n")
}

fn attempted_current_recovery(command: &RunnerCommand) -> bool {
    is_merger_recovery(command) && command.agent_spec.as_ref().is_some_and(|spec|
        spec.prompt.lines().any(|line| line == MERGER_POLICY_MARKER))
}

pub(super) fn can_recover(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<bool> {
    if attempted_current_recovery(command) { return Ok(false); }
    let Some(CommandOutput::Agent { agent }) = &command.result else { return Ok(false); };
    if agent.summary.starts_with(&uncommitted_result_prefix()) {
        return Ok(true);
    }
    if agent.summary == OLD_MERGER_PREFLIGHT {
        return Ok(!tx.query_row("SELECT EXISTS(SELECT 1 FROM runtime_bindings WHERE command_id=?1)",
            [command.id.to_string()], |row| row.get::<_, bool>(0))?);
    }
    Ok(false)
}

pub(super) fn publication_attention_reason(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<Option<&'static str>> {
    if command.agent_spec.as_ref().is_some_and(|s| s.defer_publication || s.role == APPROVED_PUBLICATION_ROLE)
        || reviewed_source(tx, command)?.is_some()
    { return Ok(None); }
    let Some(CommandOutput::Agent { agent }) = &command.result else { return Ok(None); };
    let merger = command.agent_spec.as_ref().is_some_and(|spec| spec.role == MERGER_ROLE);
    if merger && !publication_was_confirmed(&agent.summary) {
        if can_recover(tx, command)? { return Ok(None); }
        return Ok(Some("Merger hat die Übernahme nicht abgeschlossen; Änderungen bleiben erhalten."));
    }
    Ok((publication_was_blocked(&agent.summary) && !agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX))
        .then_some("Die Übernahme in den Zielbranch ist blockiert. Der Arbeitsstand bleibt erhalten."))
}

fn find_existing_publication_problems(tx: &Transaction<'_>) -> Result<()> {
    // Older servers recorded the actual runner failure without an Inbox entry.
    // Never backfill an inferred problem from a missing success confirmation alone.
    let mut query = tx.prepare(
        "SELECT t.data,c.data FROM tickets t JOIN active_projects p ON p.id=t.project_id
         JOIN commands c ON c.id=json_extract(t.data,'$.execution_command')
         WHERE json_extract(t.data,'$.status') IN ('in_progress','blocked')
           AND COALESCE(json_extract(t.data,'$.draft'),0)=0 AND COALESCE(json_extract(p.data,'$.paused'),0)=0
           AND c.state IN ('succeeded','failed')
           AND (c.rowid=(SELECT MAX(n.rowid) FROM commands n WHERE n.stream_id=c.stream_id)
                OR (instr(json_extract(c.data,'$.result.agent.summary'),?5)=1
                    AND EXISTS(SELECT 1 FROM commands m WHERE m.stream_id=c.stream_id AND m.rowid>c.rowid
                        AND m.rowid=(SELECT MAX(n.rowid) FROM commands n WHERE n.stream_id=c.stream_id)
                        AND m.state IN ('succeeded','failed') AND json_extract(m.data,'$.agent_spec.role')=?1)))
           AND (json_extract(c.data,'$.agent_spec.role')=?1 OR instr(json_extract(c.data,'$.result.agent.summary'),?2)=1
                OR instr(json_extract(c.data,'$.result.agent.summary'),?3)>0
                OR instr(json_extract(c.data,'$.result.agent.summary'),?5)=1)
           AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
           AND NOT EXISTS(SELECT 1 FROM events e WHERE e.kind=?4 AND e.aggregate_id=t.id
                AND json_extract(e.payload,'$.command_id')=c.id)",
    )?;
    let rows = query.query_map(params![MERGER_ROLE, PUBLICATION_BLOCKED_PREFIX,
        "Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:", INTENT_ATTENTION_EVENT,
        PUBLICATION_CONFLICT_PREFIX],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (ticket, command) in rows {
        let command: RunnerCommand = serde_json::from_str(&command)?;
        let superseded_conflict = matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX))
            && tx.query_row("SELECT EXISTS(SELECT 1 FROM commands m JOIN commands c ON c.stream_id=m.stream_id
                WHERE c.id=?1 AND m.rowid>c.rowid AND json_extract(m.data,'$.agent_spec.role')=?2)",
                params![command.id.to_string(), MERGER_ROLE], |r| r.get::<_, bool>(0))?;
        let reason = if superseded_conflict {
            Some("Die Übernahme ist blockiert. Nicht integrierte Änderungen bleiben erhalten.")
        } else {
            publication_attention_reason(tx, &command)?
        };
        if let Some(reason) = reason {
            super::desktop::require_intent_attention(tx, &serde_json::from_str::<Ticket>(&ticket)?, reason)?;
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
        let mut db = self.0.lock().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        retire_removed_pending_commands(&tx)?;
        reviewed_delivery(&tx)?;
        let rows = {
            let mut query = tx.prepare(
                "SELECT c.data FROM commands c JOIN streams s ON s.id=c.stream_id
                 JOIN active_projects p ON p.id=s.project_id
                 WHERE COALESCE(json_extract(p.data,'$.paused'),0)=0
                    AND json_extract(c.data,'$.kind')='run_agent'
                    AND c.rowid=(SELECT MAX(n.rowid) FROM commands n WHERE n.stream_id=c.stream_id)
                    AND (
                        (c.state='succeeded'
                         AND COALESCE(json_extract(c.data,'$.agent_spec.role'),'') NOT IN (?1,'direct')
                         AND instr(json_extract(c.data,'$.result.agent.summary'),?2)=1
                          AND EXISTS(SELECT 1 FROM archive_status a WHERE a.command_id=
                              CASE WHEN json_extract(c.data,'$.agent_spec.role')=?5
                                   THEN json_extract(c.data,'$.agent_spec.prompt') ELSE c.id END
                              AND json_extract(a.data,'$.final_scan_complete')=1))
                        OR (c.state='succeeded'
                            AND json_extract(c.data,'$.agent_spec.role')=?1
                            AND instr(json_extract(c.data,'$.result.agent.summary'),?4)=1
                            AND EXISTS(SELECT 1 FROM archive_status a WHERE a.command_id=c.id AND json_extract(a.data,'$.final_scan_complete')=1))
                        OR (c.state='failed' AND json_extract(c.data,'$.agent_spec.role')=?1
                            AND json_extract(c.data,'$.result.agent.phase')='failed'
                            AND json_extract(c.data,'$.result.agent.summary')=?3
                            AND NOT EXISTS(SELECT 1 FROM runtime_bindings r WHERE r.command_id=c.id))
                    )
                 ORDER BY c.rowid"
            )?;
            let rows = query
                .query_map(params![MERGER_ROLE, PUBLICATION_CONFLICT_PREFIX,
                     OLD_MERGER_PREFLIGHT, uncommitted_result_prefix(), APPROVED_PUBLICATION_ROLE], |row| {
                    row.get::<_, String>(0)
                })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for row in rows {
            let latest: RunnerCommand = serde_json::from_str(&row)?;
            if reviewed_source(&tx, &latest)?.is_some() { continue; }
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduler_runs WHERE agent_id=?1)",
                [latest.id.to_string()], |r| r.get::<_, bool>(0))? { continue; }
            let recovery = latest.agent_spec.as_ref().is_some_and(|spec| spec.role == MERGER_ROLE);
            let original = if recovery {
                if attempted_current_recovery(&latest) {
                    continue;
                }
                let Some(parent) = latest.agent_spec.as_ref().and_then(|spec| spec.prompt.lines().next())
                    .and_then(|line| line.strip_prefix(MERGE_PARENT_PREFIX))
                    .and_then(|id| id.parse::<CommandId>().ok()) else { continue; };
                let raw: Option<String> = tx.query_row(
                    "SELECT c.data FROM commands c JOIN archive_status a ON a.command_id=
                         CASE WHEN json_extract(c.data,'$.agent_spec.role')=?3
                              THEN json_extract(c.data,'$.agent_spec.prompt') ELSE c.id END
                     WHERE c.id=?1 AND c.stream_id=?2 AND c.state='succeeded'
                          AND json_extract(a.data,'$.final_scan_complete')=1",
                    params![parent.to_string(), latest.stream_id.to_string(), APPROVED_PUBLICATION_ROLE], |row| row.get(0),
                ).optional()?;
                let Some(raw) = raw else { continue; };
                serde_json::from_str(&raw)?
            } else {
                latest.clone()
            };
            let owner = super::work::stream(&tx, original.stream_id)?;
            if !owns_conflict(&original, &owner)
                || super::sessions::closed(&tx, original.session_root())?
                || (recovery && (latest.workspace_spec != original.workspace_spec
                    || latest.runner_id != owner.runner_id || latest.ownership_epoch != owner.ownership_epoch))
            {
                continue;
            }
            let mut tickets = Vec::new();
            for id in &owner.ticket_ids {
                let raw: String = tx.query_row(
                    "SELECT data FROM tickets WHERE id=?1",
                    [id.to_string()],
                    |row| row.get(0),
                )?;
                let ticket: Ticket = serde_json::from_str(&raw)?;
                if ticket.execution_command == Some(latest.id)
                    && ticket.status != TicketState::Cancelled
                    && (!recovery || ticket.status == TicketState::Blocked)
                {
                    tickets.push(ticket);
                }
            }
            if tickets.is_empty() {
                continue;
            }
            let model = match super::models::role_selection(&tx, owner.project_id, MERGER_ROLE) {
                Ok(Some(model)) => model,
                Ok(None) | Err(StoreError::Invalid(_)) => continue,
                Err(err) => return Err(err),
            };
             let marker = if recovery { format!("{MERGER_RECOVERY_PROMPT_MARKER}\n") } else { String::new() };
             let prompt = format!("{MERGE_PARENT_PREFIX}{}\n{marker}{MERGER_POLICY_MARKER}\n{}",
                original.id, embedded_prompt!("merger/resolve-conflict.md", original_id = original.id));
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
            );
            match result {
                Ok(merge) => {
                    if recovery && merge.workspace_spec != original.workspace_spec {
                        tx.execute_batch("ROLLBACK TO merge_result; RELEASE merge_result")?;
                        continue;
                    }
                    for mut ticket in tickets {
                        ticket.execution_command = Some(merge.id);
                        ticket.status = TicketState::InProgress;
                        ticket.revision.0 += 1;
                        ticket.updated_unix_ms = super::super::unix_ms();
                        ticket.routing_note = if recovery {
                            "Merger zur Wiederaufnahme eingereiht; ursprünglicher Snapshot bleibt erhalten."
                        } else { "Merger bearbeitet einen Git-Konflikt." }.into();
                        tx.execute(
                            "UPDATE tickets SET revision=?1,data=?2 WHERE id=?3",
                            params![
                                ticket.revision.0,
                                serde_json::to_string(&ticket)?,
                                ticket.id.to_string()
                            ],
                        )?;
                        tx.execute("UPDATE scheduler_runs SET agent_id=?1 WHERE ticket_id=?2 AND agent_id=?3",
                            params![merge.id.to_string(), ticket.id.to_string(), latest.id.to_string()])?;
                        if recovery {
                            event(&tx, "task.merger_recovered", ticket.id.to_string(), &serde_json::json!({
                                "previous_command": latest.id, "command": merge.id, "snapshot_command": original.id,
                            }))?;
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
mod tests {
    use super::*;
    use factory_protocol::models::{
        FactoryModelSettings, ModelAccess, ModelSelection, RoleModels, SetFactoryModels,
    };

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum MergerBlock {
        OldPreflight,
        Uncommitted,
        TargetOverlap,
    }

    #[test]
    fn conflict_enqueues_once_with_merger_model_but_dirty_target_does_not() {
        check_merger_recovery(true, MergerBlock::OldPreflight);
    }

    #[test]
    fn unsuccessful_merger_recovery_does_not_queue_again() {
        check_merger_recovery(false, MergerBlock::OldPreflight);
    }

    #[test]
    fn unpublished_merger_gets_one_recovery_run() {
        check_merger_recovery(true, MergerBlock::Uncommitted);
    }

    #[test]
    fn committed_merger_with_overlapping_target_edits_is_not_rerun() {
        check_merger_recovery(false, MergerBlock::TargetOverlap);
    }

    fn check_merger_recovery(success: bool, block: MergerBlock) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("factory.db")).unwrap();
        let runner = RunnerId::new();
        let project = store
            .create_project(CreateProject {
                request_id: RequestId::new(),
                key: None,
                logo: None,
                name: "Merger test".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
                runner_mapping: Some(ProjectRunnerMapping::Runner(runner)),
            })
            .unwrap();
        let selection = |name: &str| ModelSelection {
            access_id: format!("factory-{name}"),
            model_id: name.into(),
        };
        store
            .set_factory_models(SetFactoryModels {
                request_id: RequestId::new(),
                settings: FactoryModelSettings {
                    revision: Revision(0),
                    default_model: Some(selection("worker")),
                    roles: RoleModels {
                        merger: Some(selection("merge")),
                        ..Default::default()
                    },
                    accesses: ["worker", "merge"]
                        .into_iter()
                        .map(|name| ModelAccess {
                            id: format!("factory-{name}"),
                            name: name.into(),
                            models: vec![name.into()],
                            transports: Default::default(),
                        })
                        .collect(),
                },
            })
            .unwrap();
        let mut sources = Vec::new();
        for reason in [PUBLICATION_BLOCKED_PREFIX, PUBLICATION_CONFLICT_PREFIX] {
            let mut ticket = store
                .submit_task(SubmitTask {
                    task: SaveTask {
                        request_id: RequestId::new(),
                        id: None,
                        expected_revision: Revision(0),
                        project_id: project.id,
                        requested_session: None,
                        prompt: "Implement change".into(),
                        images: vec![],
                    },
                    draft: false,
                    edit_token: None,
                    files: vec![],
                })
                .unwrap();
            let owner = store
                .create_stream(CreateStream {
                    request_id: RequestId::new(),
                    project_id: project.id,
                    goal: "Work".into(),
                    runner_id: runner,
                    ticket_ids: vec![ticket.id],
                })
                .unwrap();
            let enqueue = |revision, kind, prompt| {
                store
                    .enqueue(
                        owner.id,
                        EnqueueCommand {
                            request_id: RequestId::new(),
                            expected_revision: revision,
                            kind,
                            prompt,
                        },
                    )
                    .unwrap()
            };
            let finish = |cmd: &RunnerCommand, result| {
                store
                    .acknowledge(
                        runner,
                        cmd.id,
                        AckCommand {
                            request_id: RequestId::new(),
                            ownership_epoch: 1,
                        },
                    )
                    .unwrap();
                if cmd.kind == CommandKind::RunAgent {
                    store
                        .report_archive(
                            runner,
                            cmd.id,
                            ReportArchive {
                                ownership_epoch: 1,
                                batch: ArchiveBatch {
                                    session_id: cmd.session_id(),
                                    revision: 1,
                                    captured_unix_ms: 1,
                                    final_scan_complete: true,
                                    messages: vec![],
                                },
                            },
                        )
                        .unwrap();
                }
                store
                    .complete(
                        runner,
                        cmd.id,
                        CommandResult {
                            request_id: RequestId::new(),
                            ownership_epoch: 1,
                            result,
                        },
                    )
                    .unwrap()
            };
            let prepare = enqueue(owner.revision, CommandKind::PrepareWorkspace, None);
            finish(
                &prepare,
                CommandOutput::Workspace {
                    workspace: Workspace {
                        branch: owner.branch.clone(),
                        path: format!("/work/{}", owner.id),
                        base_commit: "a".repeat(40),
                    },
                },
            );
            let revision = store
                .snapshot()
                .unwrap()
                .streams
                .iter()
                .find(|s| s.id == owner.id)
                .unwrap()
                .revision;
            let work = enqueue(revision, CommandKind::RunAgent, Some("Work".into()));
            ticket.execution_command = Some(work.id);
            store
                .0
                .lock()
                .unwrap()
                .execute(
                    "UPDATE tickets SET data=?1 WHERE id=?2",
                    params![
                        serde_json::to_string(&ticket).unwrap(),
                        ticket.id.to_string()
                    ],
                )
                .unwrap();
            finish(
                &work,
                CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: work.session_id(),
                        message_id: agent_message_id(work.id),
                        phase: AgentPhase::Succeeded,
                        summary: format!("{reason}\nOriginal result retained"),
                    },
                },
            );
            sources.push((ticket.id, work));
        }
        store.merger_tick().unwrap();
        store.merger_tick().unwrap();
        let pending = store.pending(runner).unwrap();
        assert_eq!(pending.len(), 1);
        let merge = &pending[0];
        {
            let mut db = store.0.lock().unwrap();
            let tx = db.transaction().unwrap();
            let other = super::super::work::stream(&tx, sources[0].1.stream_id).unwrap();
            assert_ne!(other.id, merge.stream_id);
            let second = Store::enqueue_with_pins(&tx, other.id, &EnqueueCommand {
                request_id: RequestId::new(), expected_revision: other.revision,
                kind: CommandKind::RunAgent,
                prompt: Some(format!("{DIRECT_MERGE_PREFIX}{}", sources[0].1.id)),
            }, None, MERGER_ROLE, None, Some((&Default::default(), &McpProfile::default())), None, true);
            assert!(matches!(second, Err(StoreError::WorkConflict)));
        }
        let spec = merge.agent_spec.as_ref().unwrap();
        assert_eq!(spec.role, MERGER_ROLE);
        assert_eq!(spec.profile.provider_id, "factory-merge");
        assert!(!spec.read_only);
        assert!(spec
            .prompt
            .starts_with(&format!("{MERGE_PARENT_PREFIX}{}", sources[1].1.id)));
        assert!(spec.prompt.lines().any(|line| line == MERGER_POLICY_MARKER));
        assert!(spec.prompt.contains("Treat the pinned target as the current authoritative baseline"));
        assert!(spec.prompt.contains("use the question tool and wait for the answer"));
        assert_eq!(
            store.task_payload(sources[0].0).unwrap().status,
            TicketState::Blocked
        );
        let blocked = store.task_payload(sources[0].0).unwrap();
        let problems = store.desktop_snapshot().unwrap().intent_problems;
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].ticket_id, blocked.id);
        let mut confirmation = ReconcilePublication {
            request_id: RequestId::new(),
            expected_revision: blocked.revision,
            command_id: sources[0].1.id,
            base_branch: "wrong-branch".into(),
            integrated_snapshot: "b".repeat(40),
            target_commit: "c".repeat(40),
        };
        assert!(matches!(store.reconcile_publication(blocked.id, confirmation.clone()), Err(StoreError::WorkConflict)));
        confirmation.request_id = RequestId::new();
        confirmation.base_branch = "main".into();
        assert_eq!(store.reconcile_publication(blocked.id, confirmation).unwrap().status, TicketState::Done);
        let snapshot = store.snapshot().unwrap();
        assert_eq!(snapshot.intent_problems[0].ticket_id, blocked.id);
        let reconciled = snapshot.commands.iter().find(|c| c.id == sources[0].1.id).unwrap();
        assert!(!command_publication_blocked(reconciled));
        assert!(!command_publication_unconfirmed(reconciled));
        assert_eq!(
            store.task_payload(sources[1].0).unwrap().execution_command,
            Some(merge.id)
        );
        // Fill the only regular session slot on a different stream.
        let mut occupant = sources[0].1.clone();
        occupant.id = CommandId::new();
        occupant.state = CommandState::Accepted;
        {
            let db = store.0.lock().unwrap();
            db.execute("INSERT INTO commands(id,stream_id,runner_id,state,data) VALUES(?1,?2,?3,'accepted',?4)",
                params![occupant.id.to_string(), occupant.stream_id.to_string(), runner.to_string(),
                    serde_json::to_string(&occupant).unwrap()]).unwrap();
            db.execute("UPDATE projects SET data=json_set(data,'$.max_sessions',1) WHERE id=?1",
                [project.id.to_string()]).unwrap();
        }
        store
            .acknowledge(
                runner,
                merge.id,
                AckCommand {
                    request_id: RequestId::new(),
                    ownership_epoch: merge.ownership_epoch,
                },
            )
            .unwrap();
        store.0.lock().unwrap().execute("DELETE FROM commands WHERE id=?1",
            [occupant.id.to_string()]).unwrap();
        if block != MergerBlock::OldPreflight {
            store.report_archive(runner, merge.id, ReportArchive {
                ownership_epoch: merge.ownership_epoch,
                batch: ArchiveBatch {
                    session_id: merge.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![],
                },
            }).unwrap();
        }
        store
            .complete(
                runner,
                merge.id,
                CommandResult {
                    request_id: RequestId::new(),
                    ownership_epoch: merge.ownership_epoch,
                    result: CommandOutput::Agent {
                        agent: AgentProgress {
                            session_id: merge.session_id(),
                            message_id: agent_message_id(merge.id),
                            phase: if block == MergerBlock::OldPreflight { AgentPhase::Failed } else { AgentPhase::Succeeded },
                            summary: match block {
                                MergerBlock::OldPreflight => "Merger konnte nicht starten: Projektordner enthaelt eigene Aenderungen; nichts ueberschrieben".into(),
                                MergerBlock::Uncommitted => format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: {MERGER_UNCOMMITTED_RESULT}\n\nAgentenergebnis:\nMerge paused."),
                                MergerBlock::TargetOverlap => format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: Lokale Aenderungen ueberschneiden sich\n\nAgentenergebnis:\nResolution committed."),
                            },
                        },
                    },
                },
            )
            .unwrap();
        assert_eq!(store.task_payload(sources[1].0).unwrap().status, TicketState::Blocked);
        store.merger_tick().unwrap();
        store.merger_tick().unwrap();
        let pending = store.pending(runner).unwrap();
        if block == MergerBlock::TargetOverlap {
            assert!(pending.is_empty());
            assert_eq!(store.task_payload(sources[1].0).unwrap().execution_command, Some(merge.id));
            return;
        }
        assert_eq!(pending.len(), 1);
        let retry = &pending[0];
        assert_ne!(retry.id, merge.id);
        assert_eq!(retry.workspace_spec, merge.workspace_spec);
        assert!(is_merger_recovery(retry));
        assert!(retry.agent_spec.as_ref().unwrap().prompt.starts_with(&format!("{MERGE_PARENT_PREFIX}{}", sources[1].1.id)));
        assert_eq!(store.task_payload(sources[1].0).unwrap().execution_command, Some(retry.id));
        assert!(store.require_merger_support(runner, retry.id, retry.ownership_epoch, true, false).is_err());
        store.acknowledge(runner, retry.id, AckCommand {
            request_id: RequestId::new(), ownership_epoch: retry.ownership_epoch,
        }).unwrap();
        store.complete(runner, retry.id, CommandResult {
            request_id: RequestId::new(), ownership_epoch: retry.ownership_epoch,
            result: CommandOutput::Agent { agent: AgentProgress {
                session_id: retry.session_id(), message_id: agent_message_id(retry.id),
                phase: if success { AgentPhase::Succeeded } else { AgentPhase::Failed },
                summary: if success { format!("{PUBLICATION_CONFIRMED_PREFIX}\nPublished") }
                    else { "Merger konnte nicht starten: Projektordner enthaelt eigene Aenderungen; nichts ueberschrieben".into() },
            }},
        }).unwrap();
        assert_eq!(
            store.task_payload(sources[1].0).unwrap().status,
            if success { TicketState::Done } else { TicketState::Blocked }
        );
        store.merger_tick().unwrap();
        assert!(store.pending(runner).unwrap().is_empty());
        if !success {
            let blocked = store.task_payload(sources[1].0).unwrap();
            let done = store.update_ticket(blocked.id, UpdateTicket {
                request_id: RequestId::new(), expected_revision: blocked.revision,
                title: None, description: None, acceptance_criteria: None, priority: None,
                status: Some(TicketState::Done),
            }).unwrap();
            assert_eq!(done.status, TicketState::Done);
            assert_eq!(done.execution_command, Some(retry.id));
            assert_eq!(store.snapshot().unwrap().commands.iter().find(|c| c.id == retry.id).unwrap().state,
                CommandState::Failed);
            store.merger_tick().unwrap();
            assert!(store.pending(runner).unwrap().is_empty());

            let source = &sources[1].1;
            let mut earlier = store.create_ticket(CreateTicket {
                request_id: RequestId::new(), project_id: project.id, title: "Earlier conflict".into(),
                description: "Keep this prompt".into(), acceptance_criteria: String::new(), priority: 1,
            }).unwrap();
            let relink = |ticket: &mut Ticket, status| {
                let mut db = store.0.lock().unwrap();
                let tx = db.transaction().unwrap();
                let mut stream = super::super::work::stream(&tx, source.stream_id).unwrap();
                if !stream.ticket_ids.contains(&ticket.id) {
                    stream.ticket_ids.push(ticket.id);
                    tx.execute("INSERT INTO stream_tickets(stream_id,ticket_id) VALUES(?1,?2)",
                        params![stream.id.to_string(), ticket.id.to_string()]).unwrap();
                    super::super::work::save_stream(&tx, &mut stream, StreamState::Blocked).unwrap();
                }
                ticket.status = status;
                ticket.execution_command = Some(source.id);
                super::super::scheduler::save_ticket(&tx, ticket).unwrap();
                tx.commit().unwrap();
            };
            relink(&mut earlier, TicketState::InProgress);
            let request = ReturnIntentToDraft {
                request_id: RequestId::new(), expected_revision: earlier.revision, previous_command: source.id,
            };
            assert!(store.return_intent_to_draft(earlier.id, request.clone()).is_err());
            let mut other = done.clone();
            relink(&mut other, TicketState::InProgress);
            assert!(store.return_intent_to_draft_with_mergers(earlier.id, request.clone(), &[runner]).is_err(),
                "Never retire a workspace with another open executed intent");
            other.execution_command = Some(retry.id);
            other.status = TicketState::Done;
            {
                let mut db = store.0.lock().unwrap();
                let tx = db.transaction().unwrap();
                super::super::scheduler::save_ticket(&tx, &mut other).unwrap();
                tx.commit().unwrap();
            }
            store.merger_tick().unwrap();
            assert!(store.snapshot().unwrap().intent_problems.iter().any(|p| p.ticket_id == earlier.id));
            let reset = store.return_intent_to_draft_with_mergers(earlier.id, request, &[runner]).unwrap();
            assert_eq!(reset.merger_commands, vec![merge.id, retry.id]);
            assert!(!store.task_payload(earlier.id).unwrap().draft);
            assert!(store.confirm_draft_reset(runner, reset.request_id).is_err());
            let draft = store.confirm_draft_reset_with_mergers(runner, reset.request_id, true).unwrap();
            assert!(draft.draft && draft.execution_command.is_none() && draft.requested_session.is_none());
            assert_eq!(draft.description, earlier.description);
            assert_eq!(store.task_payload(done.id).unwrap().execution_command, Some(retry.id));
            assert!(store.task_history(earlier.id, None).unwrap().entries.iter().all(|entry| entry.command_id.is_none()));
        }
    }
}
