use super::*;

/// Run under the same writer transaction as prompt admission. Both clients
/// recover through this path; neither has to reset the chat or replay a prompt.
pub(in super::super) fn reconcile_current(tx: &Transaction<'_>, direct: &Direct) -> Result<Option<RunnerCommand>> {
    let Some(id) = direct.current_command_id else { return Ok(None); };
    let mut command = super::super::command_storage::load(tx, id)?;
    if direct.stream_id != Some(command.stream_id) { return Err(StoreError::WorkConflict); }
    reconcile_command(tx, &mut command)?;
    reconcile_terminal_stream(tx, &command)?;
    Ok(Some(command))
}

pub(super) fn reconcile_command(tx: &Transaction<'_>, command: &mut RunnerCommand) -> Result<()> {
    if command.state == CommandState::Pending || command.result.is_none() { return Ok(()); }
    let owner = super::super::work::stream(tx, command.stream_id)?;
    let protected = super::super::termination::active(tx, owner.id)?
        || super::super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
        || super::super::compaction::latest(tx, command.id)?.is_some_and(|c| !c.state.terminal())
        || tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1
                AND id<>$2 AND state IN ('pending','accepted'))
            OR EXISTS(SELECT 1 FROM questions WHERE command_id=$2
                AND state IN ('pending','answer_queued','rejected','unknown'))
            OR ($3 AND NOT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$2 AND final_scan_complete))",
            params![owner.id.to_string(), command.id.to_string(), command.state == CommandState::Accepted],
            |r| r.get::<_, bool>(0))?;
    if let Some(progress) = terminal_agent_progress(command, &owner, protected).cloned() {
        command.agent_progress = Some(progress);
        super::super::command_storage::progress(tx, command)?;
        event(tx, "command.updated", command.id.to_string(), command)?;
        queue_changed(tx, command.id)?;
        return Ok(());
    }
    let Some(state) = terminal_command_state(command, &owner, protected) else { return Ok(()); };
    match super::super::session_prompt_queue::require_drained(tx, command.id) {
        Ok(()) => {}
        Err(StoreError::WorkConflict) => return Ok(()),
        Err(error) => return Err(error),
    }
    command.state = state;
    if let Some(CommandOutput::Agent { agent }) = &command.result {
        command.agent_progress = Some(agent.clone());
    }
    super::super::command_storage::save_result(tx, command)?;
    event(tx, "command.updated", command.id.to_string(), command)?;
    queue_changed(tx, command.id)?;
    Ok(())
}

pub(super) fn reconcile_terminal_stream(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    let mut owner = super::super::work::stream(tx, command.stream_id)?;
    // Historical Engineer receipts can settle their command, but only the last
    // command in a stream owns its terminal projection (even if all are done).
    let active = tx.query_row("SELECT EXISTS(SELECT 1 FROM commands
        WHERE stream_id=$1 AND (state IN ('pending','accepted')
            OR rowid>(SELECT rowid FROM commands WHERE id=$2)))",
        params![owner.id.to_string(), command.id.to_string()], |r| r.get::<_, bool>(0))?;
    let protected = active || super::super::termination::active(tx, owner.id)?
        || super::super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
        || super::super::compaction::latest(tx, command.id)?.is_some_and(|c| !c.state.terminal());
    if let Some(state) = terminal_stream_state(command, &owner, protected) {
        super::super::work::save_stream(tx, &mut owner, state)?;
    }
    Ok(())
}

pub(in super::super) fn advance(tx: &Transaction<'_>, direct: &mut Direct) -> Result<bool> {
    let current=reconcile_current(tx, direct)?;
    advance_reconciled(tx,direct,current.as_ref())
}

pub(super) fn advance_reconciled(tx:&Transaction<'_>,direct:&mut Direct,current:Option<&RunnerCommand>)->Result<bool> {
    use super::super::workflow_storage as storage;
    if direct.state == DirectState::Archived || busy(tx, direct)? { return Ok(false); }
    if tx.query_row("SELECT paused FROM active_projects WHERE id=$1",
        [direct.project_id.to_string()], |r| r.get::<_, bool>(0))? { return Ok(false); }
    let current=current.filter(|c|Some(c.id)==direct.current_command_id).ok_or(StoreError::Internal)?;
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM direct_queue_retries
        WHERE command_id=$1 AND retry_after_ms>$2)",
        params![current.id.to_string(),crate::unix_ms()],|r|r.get::<_,bool>(0))? { return Ok(false); }
    // At most one replacement preparation per batch. A second failed
    // preparation needs a new prompt before trying the same workspace again.
    let retry_preparation = current.kind == CommandKind::PrepareWorkspace && current.state == CommandState::Failed
        && tx.query_row("SELECT EXISTS(SELECT 1 FROM session_prompt_queue WHERE deferred_direct_id=$1 AND command_id=$2)",
            params![direct.id.to_string(), current.id.to_string()], |r| r.get::<_, bool>(0))?;
    // The Runner publishes from the Engineer's live checkout. Keep the
    // finished turn current until its commit has been captured.
    let awaiting_publication = direct.release_agent && current.kind == CommandKind::RunAgent
        && !super::super::factory_engineer::is_factory(current)
        && current.state == CommandState::Succeeded
        && !tx.query_row("SELECT EXISTS(SELECT 1 FROM project_engineer_publications WHERE command_id=$1)",
            [current.id.to_string()], |r| r.get::<_, bool>(0))?;
    let mut next = direct.clone();
    tx.execute_batch("SAVEPOINT direct_admit")?;
    let result: Result<bool> = (|| {
        match logic::next_turn(current.kind, current.state, retry_preparation, awaiting_publication,
            next.release_agent && next.root_command_id.is_none() && super::super::factory_engineer::is_factory(current)) {
            NextPrompt::Wait => return Ok(false),
            NextPrompt::RetryPreparation => {
                prepare_turn(tx, &mut next, current.stream_id, RequestId::new())?;
            }
            NextPrompt::StartFirst => {
                let Some(turn) = storage::load_direct_pending_turn(tx, next.id)? else { return Ok(false); };
                enqueue_turn(tx, &mut next, turn, Some(current))?;
                storage::clear_direct_pending_turn(tx, next.id)?;
            }
            NextPrompt::StartFollowup => {
                if next.release_agent {
                    // Finish reopening the previous prompt before consuming
                    // any follow-ups already queued for the Engineer.
                    if let Some(turn) = storage::load_direct_pending_turn(tx, next.id)? {
                        enqueue_turn(tx, &mut next, turn, Some(current))?;
                        storage::clear_direct_pending_turn(tx, next.id)?;
                        return Ok(true);
                    }
                }
                let Some(QueuedSessionPrompt { sequence, input }) = storage::next_direct_prompt(tx, next.id)? else { return Ok(false); };
                let mut mcps = None;
                if next.release_agent && release_protocol::unsent_agent_turn(current) {
                    if let Some(spec) = current.agent_spec.as_ref().filter(|spec| spec.continuation.is_none()) {
                        mcps = Some(McpProfile::from_agent(spec));
                        next.root_command_id = None;
                    }
                }
                let turn = Turn { request_id: Some(input.request_id), prompt: input.prompt,
                    images: input.images, files: input.files, mcps };
                if next.release_agent && next.root_command_id.is_none() {
                    prepare_turn(tx, &mut next, current.stream_id, RequestId::new())?;
                    storage::save_direct_pending_turn(tx, next.id, &turn)?;
                } else {
                    enqueue_turn(tx, &mut next, turn, Some(current))?;
                }
                storage::remove_direct_prompts(tx, next.id, Some(sequence))?;
            }
        }
        Ok(true)
    })();
    match result {
        Ok(started) => {
            tx.execute_batch("RELEASE direct_admit")?;
            if started {
                tx.execute("DELETE FROM direct_queue_retries WHERE command_id=$1",[current.id.to_string()])?;
                next.queue_wait=None;
                *direct = next;
            }
            Ok(started)
        }
        Err(error) => {
            tx.execute_batch("ROLLBACK TO direct_admit; RELEASE direct_admit")?;
            record_queue_retry(tx,current.id,&format!("{error:?}"))?;
            Ok(false)
        }
    }
}

pub(in super::super) fn record_queue_retry(tx: &Transaction<'_>, command: CommandId, error: &str) -> Result<()> {
    let previous:Option<String>=tx.query_row("SELECT error FROM direct_queue_retries WHERE command_id=$1",
        [command.to_string()],|r|r.get(0)).optional()?;
    tx.execute("INSERT INTO direct_queue_retries(command_id,error,retry_after_ms) VALUES($1,$2,$3)
        ON CONFLICT(command_id) DO UPDATE SET error=EXCLUDED.error,retry_after_ms=EXCLUDED.retry_after_ms",
        params![command.to_string(),error,crate::unix_ms().saturating_add(5_000)])?;
    if previous.as_deref()!=Some(error) {
        queue_changed(tx,command)?;
    }
    Ok(())
}

pub(in super::super) fn queue_changed(tx: &Transaction<'_>, command: CommandId) -> Result<()> {
    let ids=tx.prepare("SELECT id FROM directs WHERE current_command_id=$1 AND NOT deleted")?
        .query_map([command.to_string()],|r|r.get::<_,String>(0))?.collect::<pg::Result<Vec<_>>>()?;
    for id in ids {
        let direct=load(tx,id.parse().map_err(|_|StoreError::Internal)?)?;
        event(tx,"direct.state",id,&direct)?;
    }
    Ok(())
}

pub(in super::super) fn completed(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    let Some(mut direct) = super::super::workflow_storage::direct_by_stream(tx, command.stream_id)? else {
        return Ok(());
    };
    if direct.current_command_id != Some(command.id) {
        return Ok(());
    }
    // Historical Engineer receipts remain readable, but cannot create release
    // requests, reopen sessions or admit another queued turn.
    if direct.release_agent { return Ok(()); }
    if direct.release_agent && command.state==CommandState::Succeeded {
        if let Some(CommandOutput::Agent{agent})=&command.result {
            if factory_protocol::project_checks::release_request(&agent.summary).is_some() {
                tx.execute("INSERT INTO project_engineer_release_requests(command_id) VALUES($1)
                    ON CONFLICT(command_id) DO NOTHING",[command.id.to_string()])?;
            }
        }
    }
    if command.kind == CommandKind::PrepareWorkspace {
        direct.preparation_failed = true;
    }
    if direct.release_agent && matches!(&command.result, Some(CommandOutput::Agent { agent })
        if agent.phase == AgentPhase::Failed
            && matches!(agent.summary.as_str(), release_protocol::AGENT_SESSION_MISSING | release_protocol::AGENT_LOCATION_CHANGED))
        && command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_some())
    {
        let spec = command.agent_spec.as_ref().ok_or(StoreError::Internal)?;
        // Older first turns stored the composed prompt without its original input.
        let prompt = spec.user_prompt.as_deref().unwrap_or_else(|| {
            if spec.continuation.is_none() {
                spec.prompt.strip_prefix(release_protocol::AGENT_INSTRUCTIONS)
                    .and_then(|text| text.strip_prefix("\n\n")).unwrap_or(&spec.prompt)
            } else { &spec.prompt }
        });
        let turn = Turn { request_id: None, prompt: prompt.into(), images: spec.images.clone(), files: spec.files.clone(),
            mcps: Some(McpProfile { local: spec.local_mcps.clone(), remote: spec.remote_mcps.clone() }) };
        let fallback_turn = Turn { request_id: None, prompt: turn.prompt.clone(), images: turn.images.clone(), files: turn.files.clone(), mcps: turn.mcps.clone() };
        direct.root_command_id = None;
        tx.execute_batch("SAVEPOINT release_agent_reopen")?;
        match enqueue_turn(tx, &mut direct, turn, Some(command)) {
            Ok(()) => tx.execute_batch("RELEASE release_agent_reopen")?,
            Err(StoreError::Invalid(_) | StoreError::WorkConflict) => {
                tx.execute_batch("ROLLBACK TO release_agent_reopen; RELEASE release_agent_reopen")?;
                direct.preparation_failed = true;
                super::super::workflow_storage::save_direct_pending_turn(tx, direct.id, &fallback_turn)?;
            }
            Err(e) => return Err(e),
        }
    }
    advance(tx, &mut direct)?;
    save(tx, &direct)?;
    direct.queue_wait=load(tx,direct.id)?.queue_wait;
    event(tx, "direct.state", direct.id.to_string(), &direct)?;
    Ok(())
}

pub(in super::super) fn intent_request(
    tx: &Transaction<'_>, command: &RunnerCommand, question: &Question,
) -> Result<Option<DirectIntent>> {
    if question.external.kind != QuestionKind::Permission || question.external.payload["action"] != INTENT_APPROVAL {
        return Ok(None);
    }
    let valid_direct: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM directs WHERE stream_id=$1 AND current_command_id=$2)",
        params![command.stream_id.to_string(), command.id.to_string()], |row| row.get(0),
    )?;
    if !valid_direct || command.agent_spec.as_ref().is_none_or(|spec| spec.role != ROLE) {
        return Err(StoreError::Invalid("Only an active chat can propose an Intent"));
    }
    let intent = DirectIntent::from_permission(&question.external).ok_or(StoreError::Invalid("Invalid chat Intent"))?;
    validate_intent(&intent)?;
    Ok(Some(intent))
}

pub(in super::super) fn save_approved_intent(
    tx: &Transaction<'_>, command: &RunnerCommand, question: &Question,
    intent: &DirectIntent, request_id: RequestId,
) -> Result<Ticket> {
    // A native answer delivery can be rejected and retried with a new request.
    // Approval has already saved the Intent even if OpenCode missed its receipt.
    let existing: Option<String> = tx.query_row("SELECT ticket_id FROM direct_intents WHERE question_id=$1",
        [question.id.to_string()], |row| row.get(0)).optional()?;
    if let Some(id) = existing {
        return super::super::relational::load_ticket(tx, id.parse().map_err(|_| StoreError::Internal)?);
    }
    let owner = super::super::work::stream(tx, command.stream_id)?;
    let ticket = super::super::tasks::submit_in_transaction(tx, &intent.submission(owner.project_id, request_id),
        None, None, None)?;
    tx.execute("INSERT INTO direct_intents(question_id,ticket_id) VALUES($1,$2)",
        params![question.id.to_string(), ticket.id.to_string()])?;
    Ok(ticket)
}

pub(super) fn validate_intent(intent: &DirectIntent) -> Result<()> {
    line(&intent.title, 80)?;
    if intent.prompt.trim().is_empty() || intent.prompt.len() > 24 * 1024
        || intent.prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    {
        return Err(StoreError::Invalid("Invalid chat Intent text"));
    }
    Ok(())
}
