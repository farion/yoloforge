use super::*;

impl Store {
    /// Release a completed conversational turn only when an accepted continuation
    /// is waiting behind it. Native questions are never answered by this path.
    pub fn settle_waiting_turn(
        &self, runner: RunnerId, id: CommandId, poll: SessionPromptQueuePoll,
    ) -> Result<bool> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        check_poll(&tx, runner, id, poll.ownership_epoch, poll.after)?;
        let command = super::command_storage::load(&tx, id)?;
        let deferred = super::manual_sessions::has_deferred(&tx, command.session_root())?;
        let native_pending = super::workflow_storage::poll_queued_prompt(&tx, id, poll.after)?.is_some();
        let question_open = tx.query_row("SELECT EXISTS(SELECT 1 FROM questions
            WHERE command_id=$1 AND state IN ('pending','answer_queued','rejected','unknown'))",
            [id.to_string()], |row| row.get::<_, bool>(0))?;
        let settle = waiting_turn_can_settle(deferred, native_pending, question_open);
        if settle {
            // Same lock as prompt admission: a new native prompt cannot slip
            // between this decision and the Runner's final archive scan.
            tx.execute("INSERT INTO session_prompt_queue_seals(command_id) VALUES($1) ON CONFLICT DO NOTHING",
                [id.to_string()])?;
        }
        tx.commit()?;
        Ok(settle)
    }

    /// Factory-hosted sessions have no remote Runner journal. Consume the same
    /// durable request locally before making the non-idempotent native call.
    pub fn take_factory_session_interrupt(&self, command: &RunnerCommand) -> Result<bool> {
        let actor = super::factory_merger::actor();
        if command.runner_id != actor { return Err(StoreError::WorkConflict); }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        check_poll(&tx, actor, command.id, command.ownership_epoch, 0)?;
        let taken = tx.execute("UPDATE session_interrupts SET settled=TRUE WHERE request_id=(
            SELECT request_id FROM session_interrupts WHERE command_id=$1 AND NOT settled ORDER BY request_id LIMIT 1)",
            [command.id.to_string()])? != 0;
        tx.commit()?;
        Ok(taken)
    }

    pub fn interrupt_session(&self, root: CommandId, body: InterruptSession, supported: &[RunnerId]) -> Result<InterruptSession> {
        self.mutate(body.request_id, &format!("session.interrupt/{root}"), &body, |tx| {
            let command = super::command_storage::load(tx, body.command_id)?;
            check_poll(tx, command.runner_id, command.id, command.ownership_epoch, 0)?;
            if command.session_root() != root || !supported.contains(&command.runner_id)
                || !session_interruptible(&command) || sealed(tx, command.id)?
                || super::sessions::closed(tx, root)?
                || super::tasks::deletion_stop_requested(tx, command.id)?
            {
                return Err(StoreError::WorkConflict);
            }
            // Hold automatic scheduling just as an explicit user prompt does.
            if super::workflow_storage::direct_by_root(tx, root)?.is_none() {
                let (_, owner, mut ticket) = super::manual_sessions::context(tx, root)?;
                if !super::manual_sessions::held(tx, owner.id)? {
                    super::manual_sessions::take_over(tx, &command, &owner, &mut ticket)?;
                }
            }
            super::agent_handoff::supersede(tx, root)?;
            // Multiple gestures before the Runner polls mean one interruption.
            tx.execute("INSERT INTO session_interrupts(request_id,command_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
                params![body.request_id.to_string(), command.id.to_string()])?;
            Ok(body.clone())
        })
    }

    pub fn poll_session_interrupt(&self, runner: RunnerId, id: CommandId, poll: SessionInterruptPoll) -> Result<Option<RequestId>> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        check_poll(&tx, runner, id, poll.ownership_epoch, 0)?;
        if let Some(settled) = poll.settled {
            tx.execute("UPDATE session_interrupts SET settled=TRUE WHERE command_id=$1 AND request_id=$2",
                params![id.to_string(), settled.to_string()])?;
        }
        let next: Option<String> = tx.query_row(
            "SELECT request_id FROM session_interrupts WHERE command_id=$1 AND NOT settled ORDER BY request_id LIMIT 1",
            [id.to_string()], |r| r.get(0)).optional()?;
        tx.commit()?;
        next.map(|id| id.parse().map_err(|_| StoreError::Internal)).transpose()
    }

    pub fn queue_session_prompt(
        &self, root: CommandId, body: PromptSession, supported: &[RunnerId],
    ) -> Result<QueuedPromptReceipt> {
        self.admit_session_prompt(root, body, supported, false)
    }

    pub(crate) fn admit_session_prompt(
        &self, root: CommandId, body: PromptSession, supported: &[RunnerId], allow_continuation: bool,
    ) -> Result<QueuedPromptReceipt> {
        let result = self.mutate(body.request_id, &format!("session.queue_prompt/{root}"), &body, |tx| {
            if (body.prompt.trim().is_empty() && body.images.is_empty() && body.files.is_empty())
                || body.prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            {
                return Err(StoreError::Invalid("Invalid agent prompt"));
            }
            validate_images(&body.images).map_err(StoreError::Invalid)?;
            validate_files(&body.files).map_err(StoreError::Invalid)?;
            let (command, owner, ticket) = if let Some(direct) = super::workflow_storage::direct_by_root(tx, root)? {
                super::workflow_storage::load_direct(tx, direct.id)?;
                if direct.state == factory_protocol::directs::DirectState::Archived
                    || tx.query_row("SELECT EXISTS(SELECT 1 FROM session_prompt_queue WHERE deferred_direct_id=$1)",
                        [direct.id.to_string()], |r| r.get::<_, bool>(0))? {
                    return Err(StoreError::WorkConflict);
                }
                let owner = super::work::stream(tx, direct.stream_id.ok_or(StoreError::WorkConflict)?)?;
                let id = direct.current_command_id.ok_or(StoreError::WorkConflict)?;
                let command = super::work::command(tx, id, owner.runner_id, owner.ownership_epoch)?;
                (command, owner, None)
            } else {
                let (command, owner, ticket) = super::manual_sessions::context(tx, root)?;
                // A takeover prompt already waiting behind this turn must not
                // be overtaken by prompts sent through the native queue.
                if ticket.status.blocks_implementation_prompt() {
                    return Err(if allow_continuation { StoreError::Invalid("The implementation cannot accept prompts during review or integration") }
                        else { StoreError::WorkConflict });
                }
                if super::manual_sessions::has_deferred(tx, root)? {
                    return Err(if allow_continuation { StoreError::Invalid("A prompt is already waiting for the current turn to finish") }
                        else { StoreError::WorkConflict });
                }
                (command, owner, Some(ticket))
            };
            let spec = command.agent_spec.as_ref().ok_or(StoreError::WorkConflict)?;
            if factory_agent_name(&spec.role).is_some() {
                return Err(StoreError::Invalid("Factory agents do not accept direct prompts"));
            }
            if command.session_root() != root
                || !(implementer_needs_review_snapshot(&command) || spec.manual_turn || spec.discussion
                    || factory_protocol::directs::is_manual_role(&spec.role))
                || super::sessions::closed(tx, root)?
                || super::termination::active(tx, owner.id)?
                || super::tasks::deletion_stop_requested(tx, command.id)?
                || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
                || tx.query_row("SELECT paused FROM active_projects WHERE id=$1",
                    [owner.project_id.to_string()], |row| row.get::<_, bool>(0))?
            {
                return Err(StoreError::WorkConflict);
            }
            let native = native_inbox_open(command.state, command.agent_progress.as_ref().map(|p| p.phase),
                supported.contains(&owner.runner_id), sealed(tx, command.id)?);
            if !native {
                if !allow_continuation || !ticket.as_ref().is_some_and(|t| !t.status.is_discussion()) {
                    return Err(StoreError::WorkConflict);
                }
                // Use the same transaction and request receipt as native admission.
                // The continuation only runs after the predecessor's final archive scan.
                let (receipt, _) = Self::prompt_manual_session_in(tx, root, &body, false)?;
                return Ok(QueuedPromptReceipt { request_id: body.request_id, command_id: receipt.command.id,
                    root, continuation: true });
            }
            if let Some(mut ticket) = ticket {
                if !super::manual_sessions::held(tx,owner.id)? {
                    super::manual_sessions::take_over(tx,&command,&owner,&mut ticket)?;
                }
            }
            // Text never authorizes a handoff. The explicit typed discussion
            // action remains available after the current turn has settled.
            super::agent_handoff::supersede(tx, root)?;
            super::workflow_storage::insert_queued_prompt(tx, command.id, &body, None)?;
            Ok(QueuedPromptReceipt { request_id: body.request_id, command_id: command.id, root, continuation: false })
        });
        if result.as_ref().is_ok_and(|receipt| receipt.continuation) { self.wake_scheduler(); }
        result
    }

    pub fn steer_session_prompt(
        &self, root: CommandId, body: SteerSessionPrompt, supported: &[RunnerId],
    ) -> Result<SteerSessionPrompt> {
        self.mutate(body.request_id, &format!("session.steer_prompt/{root}"), &body, |tx| {
            let command=super::command_storage::load(tx,body.command_id)
                .map_err(|error|match error {StoreError::NotFound=>StoreError::WorkConflict,other=>other})?;
            if command.agent_spec.as_ref().is_some_and(|s|factory_agent_name(&s.role).is_some()) {
                return Err(StoreError::Invalid("Factory agents do not accept direct prompts"));
            }
            let owner = super::work::stream(tx, command.stream_id)?;
            check_poll(tx, command.runner_id, command.id, command.ownership_epoch, 0)?;
            if let Some(direct) = super::workflow_storage::direct_by_root(tx, root)? {
                super::workflow_storage::load_direct(tx, direct.id)?;
                if direct.state == factory_protocol::directs::DirectState::Archived {
                    return Err(StoreError::WorkConflict);
                }
            }
            if command.session_root() != root || !supported.contains(&command.runner_id)
                || !command.agent_progress.as_ref().is_some_and(|p| matches!(p.phase, AgentPhase::Running | AgentPhase::WaitingInput))
                || super::sessions::closed(tx, root)? || sealed(tx, command.id)?
                || super::tasks::deletion_stop_requested(tx, command.id)?
                || tx.query_row("SELECT paused FROM active_projects WHERE id=$1",
                    [owner.project_id.to_string()], |row| row.get::<_, bool>(0))?
            {
                return Err(StoreError::WorkConflict);
            }
            if tx.execute("UPDATE session_prompt_queue
                SET steering='requested'
                WHERE command_id=$1 AND request_id=$2 AND steering IS NULL AND deferred_direct_id IS NULL",
                params![command.id.to_string(), body.prompt_request_id.to_string()])? != 1 {
                return Err(StoreError::WorkConflict);
            }
            Ok(body.clone())
        })
    }

    pub fn poll_session_prompt_steering(
        &self, runner: RunnerId, id: CommandId, poll: SessionPromptSteeringPoll,
    ) -> Result<Option<RequestId>> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        check_poll(&tx, runner, id, poll.ownership_epoch, poll.after)?;
        if let Some(settled) = poll.settled {
            tx.execute("UPDATE session_prompt_queue
                SET steering='settled'
                WHERE command_id=$1 AND sequence<=$2 AND request_id=$3
                AND steering='requested'",
                params![id.to_string(), poll.after, settled.to_string()])?;
        }
        let next: Option<String> = tx.query_row("SELECT request_id FROM session_prompt_queue
            WHERE command_id=$1 AND sequence<=$2 AND steering='requested' ORDER BY sequence LIMIT 1",
            params![id.to_string(), poll.after], |row| row.get(0)).optional()?;
        tx.commit()?;
        next.map(|id| id.parse().map_err(|_| StoreError::Internal)).transpose()
    }

    pub fn poll_session_prompt_queue(
        &self, runner: RunnerId, id: CommandId, poll: SessionPromptQueuePoll,
    ) -> Result<Option<QueuedSessionPrompt>> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        check_poll(&tx, runner, id, poll.ownership_epoch, poll.after)?;
        let next = super::workflow_storage::poll_queued_prompt(&tx, id, poll.after)?;
        if next.is_none() && poll.seal {
            tx.execute("INSERT INTO session_prompt_queue_seals(command_id) VALUES($1) ON CONFLICT DO NOTHING", [id.to_string()])?;
        }
        tx.commit()?;
        Ok(next)
    }
}

fn native_inbox_open(state: CommandState, phase: Option<AgentPhase>, supported: bool, sealed: bool) -> bool {
    state == CommandState::Accepted && matches!(phase, Some(AgentPhase::Running | AgentPhase::WaitingInput))
        && supported && !sealed
}

fn waiting_turn_can_settle(deferred: bool, native_pending: bool, question_open: bool) -> bool {
    deferred && !native_pending && !question_open
}

#[test]
fn stateless_waiting_turn_releases_only_an_accepted_continuation() {
    for deferred in [false, true] {
        for native_pending in [false, true] {
            for question_open in [false, true] {
                assert_eq!(waiting_turn_can_settle(deferred, native_pending, question_open),
                    deferred && !native_pending && !question_open);
            }
        }
    }
}

#[test]
fn stateless_native_prompt_admission_respects_the_turn_boundary() {
    assert!(native_inbox_open(CommandState::Accepted, Some(AgentPhase::Running), true, false));
    assert!(native_inbox_open(CommandState::Accepted, Some(AgentPhase::WaitingInput), true, false));
    assert!(!native_inbox_open(CommandState::Accepted, Some(AgentPhase::Running), true, true));
    assert!(!native_inbox_open(CommandState::Accepted, Some(AgentPhase::Finalizing), true, false));
    assert!(!native_inbox_open(CommandState::Succeeded, Some(AgentPhase::Running), true, false));
    assert!(!native_inbox_open(CommandState::Accepted, Some(AgentPhase::Running), false, false));
}

fn check_poll(tx: &Transaction<'_>, runner: RunnerId, id: CommandId, epoch: u64, after: u64) -> Result<()> {
    let command = super::work::command(tx, id, runner, epoch)?;
    if command.state != CommandState::Accepted || command.kind != CommandKind::RunAgent
        || super::termination::active(tx, command.stream_id)?
        || super::controls::load(tx, command.stream_id)?.is_some_and(|c| c.state != PauseState::Released)
    {
        return Err(StoreError::WorkConflict);
    }
    if after != 0 && !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_prompt_queue WHERE command_id=$1 AND sequence=$2 AND deferred_direct_id IS NULL)",
        params![id.to_string(), i64::try_from(after).map_err(|_| StoreError::WorkConflict)?],
        |row| row.get::<_, bool>(0),
    )? {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}

fn sealed(tx: &Connection, id: CommandId) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM session_prompt_queue_seals WHERE command_id=$1)",
        [id.to_string()], |row| row.get(0))?)
}

pub(super) fn require_drained(tx: &Connection, id: CommandId) -> Result<()> {
    if !sealed(tx, id)? && tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_prompt_queue WHERE command_id=$1 AND deferred_direct_id IS NULL)",
        [id.to_string()], |row| row.get::<_, bool>(0),
    )? {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}

pub(super) fn directions(tx: &Connection, id: &str) -> Result<Vec<String>> {
    let mut query = tx.prepare("SELECT prompt_utf8
        FROM session_prompt_queue WHERE command_id=$1 AND deferred_direct_id IS NULL ORDER BY sequence DESC NULLS LAST LIMIT 6")?;
    let mut prompts = query
        .query_map([id], |row| {
            let text = String::from_utf8(row.get::<_, Vec<u8>>(0)?).map_err(|_| pg::Error::Conversion)?;
            Ok(text.chars().take(3000).collect::<String>())
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    prompts.reverse();
    Ok(prompts)
}
