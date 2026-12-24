use super::*;
mod logic;
use logic::{native_inbox_open, prompt_admission, PromptAdmission};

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

    /// Factory-hosted sessions use the durable outbox as their turn fence.
    /// Settlement follows native delivery, never precedes it.
    pub fn pin_factory_session_interrupt(&self, command: &RunnerCommand, busy: Option<f64>) -> Result<Option<(RequestId, Option<f64>)>> {
        let actor = super::factory_merger::actor();
        if command.runner_id != actor { return Err(StoreError::WorkConflict); }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        super::work::command(&tx, command.id, actor, command.ownership_epoch)?;
        let pending: Option<(String, bool, Option<f64>)> = tx.query_row(
            "SELECT request_id,turn_pinned,turn_busy FROM session_interrupts
             WHERE command_id=$1 AND NOT settled ORDER BY request_id LIMIT 1 FOR UPDATE",
            [command.id.to_string()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).optional()?;
        let pinned = if let Some((request, pinned, turn)) = pending {
            let turn = if pinned { turn } else { busy };
            if !pinned {
                tx.execute("UPDATE session_interrupts SET turn_pinned=TRUE,turn_busy=$2 WHERE request_id=$1",
                    params![request, turn])?;
            }
            Some((request.parse().map_err(|_| StoreError::Internal)?, turn))
        } else { None };
        tx.commit()?;
        Ok(pinned)
    }

    pub fn cancel_factory_initial_prompt(&self, command: CommandId) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        let owner: String = db.query_row("SELECT runner_id FROM commands WHERE id=$1",
            [command.to_string()], |r|r.get(0))?;
        if owner != super::factory_merger::actor().to_string() { return Err(StoreError::WorkConflict); }
        db.execute("INSERT INTO session_cancelled_initial_prompts(command_id) VALUES($1) ON CONFLICT DO NOTHING",
            [command.to_string()])?;
        Ok(())
    }

    pub fn factory_initial_prompt_cancelled(&self, command: CommandId) -> Result<bool> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM session_cancelled_initial_prompts WHERE command_id=$1)",
            [command.to_string()], |r|r.get(0))?)
    }

    pub fn factory_session_interrupt_generation(&self, command: CommandId) -> Result<u64> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        Ok(db.query_row("SELECT COUNT(*) FROM session_interrupts WHERE command_id=$1 AND turn_pinned",
            [command.to_string()], |r|r.get(0))?)
    }

    pub fn interrupt_session(&self, root: CommandId, body: InterruptSession) -> Result<InterruptSession> {
        let result = self.mutate(body.request_id, &format!("session.interrupt/{root}"), &body,
            |tx| Self::interrupt_session_in(tx,root,&body));
        if result.is_ok() { self.wake_scheduler(); }
        result
    }
    pub(super) fn interrupt_session_in(tx: &Transaction<'_>, root: CommandId, body: &InterruptSession) -> Result<InterruptSession> {
            let direct = super::workflow_storage::directs_for_ids(tx, vec![root.to_string()])?.pop();
            let exists = tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE id=$1)",
                [body.command_id.to_string()], |r|r.get::<_,bool>(0))?;
            if let Some(direct) = direct.as_ref().filter(|_| !exists) {
                // A locally durable submission has no server command yet.
                // Do not touch the running command or another queued prompt.
                tx.execute("INSERT INTO direct_prompt_cancellations(direct_id,prompt_request_id)
                    VALUES($1,$2) ON CONFLICT DO NOTHING",
                    params![direct.id.to_string(),body.command_id.to_string()])?;
                tx.execute("DELETE FROM session_prompt_queue WHERE deferred_direct_id=$1 AND request_id=$2",
                    params![direct.id.to_string(),body.command_id.to_string()])?;
                return Ok(body.clone());
            }
            let mut command = super::command_storage::load(tx, body.command_id)?;
            let owner = super::work::stream(tx, command.stream_id)?;
            if command.session_root() != root && direct.as_ref().is_none_or(|d|
                d.stream_id != Some(command.stream_id) || d.current_command_id != Some(command.id))
                || !session_interruptible(&command)
                || owner.runner_id != command.runner_id || owner.ownership_epoch != command.ownership_epoch {
                return Err(StoreError::WorkConflict);
            }
            if cancel_pending_prompt(&mut command) {
                // Fence admission itself. A later Runner ACK sees the terminal
                // command and cannot start its preparation or native prompt.
                super::command_storage::save_result(tx, &command)?;
                tx.execute("INSERT INTO cancelled_prompts_without_session(command_id) VALUES($1) ON CONFLICT DO NOTHING",
                    [command.id.to_string()])?;
                event(tx, "command.updated", command.id.to_string(), &command)?;
                return Ok(body.clone());
            }
            // Hold automatic scheduling just as an explicit user prompt does.
            let session_root = command.session_root();
            if direct.is_none() && super::workflow_storage::direct_by_root(tx, session_root)?.is_none() {
                let (_, owner, mut ticket) = super::manual_sessions::context(tx, session_root)?;
                if !super::manual_sessions::held(tx, owner.id)? {
                    super::manual_sessions::hold_for_followup(tx, &command, &owner, &mut ticket)?;
                }
            }
            super::agent_handoff::supersede(tx, session_root)?;
            // Multiple gestures before the Runner polls mean one interruption.
            tx.execute("INSERT INTO session_interrupts(request_id,command_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
                params![body.request_id.to_string(), command.id.to_string()])?;
            tx.wake_runner_on_commit(command.runner_id);
            Ok(body.clone())
    }

    pub fn poll_session_interrupt(&self, runner: RunnerId, id: CommandId, poll: SessionInterruptPoll) -> Result<Option<RequestId>> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        // A stop is higher priority than queue admission, pause and finalization.
        // Ownership/authentication still apply, but none of those phases veto it.
        let command = super::work::command(&tx, id, runner, poll.ownership_epoch)?;
        if command.state != CommandState::Accepted {
            tx.execute("UPDATE session_interrupts SET settled=TRUE WHERE command_id=$1", [id.to_string()])?;
            tx.commit()?;
            return Ok(None); // A later command/turn must never inherit an old stop.
        }
        if let Some(settled) = poll.settled {
            let changed = tx.execute("UPDATE session_interrupts SET settled=TRUE WHERE command_id=$1 AND request_id=$2 AND NOT settled",
                params![id.to_string(), settled.to_string()])?;
            if changed > 0 && poll.native_session_present == Some(false) {
                tx.execute("INSERT INTO cancelled_prompts_without_session(command_id) VALUES($1) ON CONFLICT DO NOTHING",
                    [id.to_string()])?;
            }
        }
        let next: Option<String> = tx.query_row(
            "SELECT request_id FROM session_interrupts WHERE command_id=$1 AND NOT settled ORDER BY request_id LIMIT 1",
            [id.to_string()], |r| r.get(0)).optional()?;
        tx.commit()?;
        next.map(|id| id.parse().map_err(|_| StoreError::Internal)).transpose()
    }

    pub fn pending_session_interrupts(&self, runner: RunnerId) -> Result<Vec<CommandId>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut query = db.prepare("SELECT i.command_id FROM session_interrupts i
            JOIN commands c ON c.id=i.command_id JOIN streams s ON s.id=c.stream_id
            WHERE NOT i.settled AND c.runner_id=$1 AND c.state='accepted'
                AND s.runner_id=c.runner_id AND s.ownership_epoch=c.ownership_epoch
            ORDER BY i.request_id LIMIT 100")?;
        let ids = query.query_map([runner.to_string()], |r|r.get::<_,String>(0))?
            .collect::<pg::Result<Vec<_>>>()?;
        ids.into_iter().map(|id|id.parse().map_err(|_|StoreError::Internal)).collect()
    }

    pub fn session_interrupt_wakeup(&self, runner: RunnerId) -> std::sync::Arc<tokio::sync::Notify> {
        self.command_wakeup(runner)
    }

    pub fn queue_session_prompt(
        &self, root: CommandId, body: PromptSession, supported: &[RunnerId],
    ) -> Result<QueuedPromptReceipt> {
        self.admit_session_prompt(root, body, supported, false)
    }

    pub(crate) fn admit_session_prompt(
        &self, root: CommandId, body: PromptSession, supported: &[RunnerId], allow_continuation: bool,
    ) -> Result<QueuedPromptReceipt> {
        self.admit_session_prompt_with_delivery(root, body, supported, allow_continuation, PromptDelivery::Queue, &[])
    }

    pub(crate) fn admit_session_prompt_with_delivery(
        &self, root: CommandId, body: PromptSession, supported: &[RunnerId], allow_continuation: bool,
        delivery: PromptDelivery, delivery_runners: &[RunnerId],
    ) -> Result<QueuedPromptReceipt> {
        if delivery == PromptDelivery::Cancel { return Err(StoreError::Invalid("Cannot submit a withdrawn prompt")); }
        let change = |tx: &Transaction<'_>| {
            if (body.prompt.trim().is_empty() && body.images.is_empty() && body.files.is_empty())
                || body.prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            {
                return Err(StoreError::Invalid("Invalid agent prompt"));
            }
            validate_images(&body.images).map_err(StoreError::Invalid)?;
            validate_files(&body.files).map_err(StoreError::Invalid)?;
            let mut direct = super::workflow_storage::direct_by_root(tx, root)?
                .map(|direct| super::workflow_storage::load_direct(tx, direct.id)).transpose()?;
            if let Some(direct) = &direct {
                super::directs::reconcile_current(tx, direct)?;
            }
            let direct_deferred = if let Some(direct) = &direct {
                if direct.state == factory_protocol::directs::DirectState::Archived {
                    return Err(StoreError::WorkConflict);
                }
                tx.query_row("SELECT EXISTS(SELECT 1 FROM session_prompt_queue WHERE deferred_direct_id=$1)",
                    [direct.id.to_string()], |r| r.get::<_, bool>(0))?
            } else { false };
            let (command, owner, ticket) = if let Some(direct) = &direct {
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
            let delivery = logic::effective_delivery(delivery,
                ticket.as_ref().is_some_and(|ticket| !ticket.status.is_discussion()));
            if delivery != PromptDelivery::Queue && !delivery_runners.contains(&command.runner_id) {
                return Err(StoreError::Invalid("Runner does not support prompt delivery actions"));
            }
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
            let native = !direct_deferred && native_inbox_open(command.state,
                command.agent_progress.as_ref().map(|p| p.phase),
                supported.contains(&owner.runner_id), sealed(tx, command.id)?);
            let admission = prompt_admission(native, direct.is_some(), delivery);
            if admission != PromptAdmission::Native {
                // Clients choose the native endpoint from a snapshot. A seal,
                // completion or an older deferred prompt can win that race.
                // Queue behind the current turn instead of rejecting or reopening
                // its sealed inbox. Active commands remain untouched.
                if admission == PromptAdmission::DirectContinuation {
                    let direct = direct.as_mut().expect("Direct continuation");
                    super::directs::queue_followup(tx, direct, &body)?;
                    return Ok(QueuedPromptReceipt { request_id: body.request_id,
                        command_id: direct.current_command_id.ok_or(StoreError::Internal)?,
                        root, continuation: true });
                }
                if delivery != PromptDelivery::Queue || !allow_continuation || !ticket.as_ref().is_some_and(|t| !t.status.is_discussion()) {
                    return Err(StoreError::WorkConflict);
                }
                // Use the same transaction and request receipt as native admission.
                // The continuation only runs after the predecessor's final archive scan.
                let (receipt, _) = Self::prompt_manual_session_in(tx, root, &body, false)?;
                return Ok(QueuedPromptReceipt { request_id: body.request_id, command_id: receipt.command.id,
                    root, continuation: true });
            }
            // Native input belongs to the running automatic implementation.
            // Its durable inbox/seal fences completion; ownership must not be
            // transferred to the user just because another requirement arrived.
            // Text never authorizes a handoff. The explicit typed discussion
            // action remains available after the current turn has settled.
            super::agent_handoff::supersede_for_native_input(tx, root)?;
            super::workflow_storage::insert_queued_prompt(tx, command.id, &body, None)?;
            if delivery_runners.contains(&command.runner_id) {
                tx.execute("INSERT INTO session_prompt_deliveries(sequence,operation_id,requested)
                    SELECT sequence,$3,$4 FROM session_prompt_queue WHERE command_id=$1 AND request_id=$2",
                    params![command.id.to_string(),body.request_id.to_string(),body.request_id.to_string(),delivery_key(delivery)])?;
            }
            append_event(tx,"command.updated",&command.id.to_string(),&command)?;
            Ok(QueuedPromptReceipt { request_id: body.request_id, command_id: command.id, root, continuation: false })
        };
        // Preserve the original wire fingerprint for Queue receipts created by
        // older versions; non-default modes are part of their immutable request.
        let operation=format!("session.queue_prompt/{root}");
        let result=if delivery==PromptDelivery::Queue {
            self.mutate(body.request_id,&operation,&body,change)
        }else{
            self.mutate(body.request_id,&operation,&(&body,delivery),change)
        };
        if result.as_ref().is_ok_and(|receipt| receipt.continuation) { self.wake_scheduler(); }
        result
    }

    pub fn change_prompt_delivery(
        &self, root: CommandId, body: ChangePromptDelivery, supported: &[RunnerId],
    ) -> Result<bool> {
        self.mutate(body.request_id, &format!("session.prompt_delivery/{root}"), &body, |tx| {
            let command = super::command_storage::load(tx, body.command_id)?;
            let intent = tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduler_runs
                WHERE stream_id=$1)", [command.stream_id.to_string()], |r|r.get::<_,bool>(0))?;
            if intent && body.delivery == PromptDelivery::Queue {
                return Err(StoreError::Invalid("Intent prompts are delivered at the next model step"));
            }
            check_poll(tx, command.runner_id, command.id, command.ownership_epoch, 0)?;
            if command.session_root() != root || !supported.contains(&command.runner_id)
                || command.agent_spec.as_ref().is_some_and(|s| factory_agent_name(&s.role).is_some())
                || super::sessions::closed(tx, root)? || sealed(tx, command.id)?
                || super::tasks::deletion_stop_requested(tx, command.id)?
                || tx.query_row("SELECT paused FROM active_projects WHERE id=$1",
                    [super::work::stream(tx, command.stream_id)?.project_id.to_string()], |r|r.get::<_,bool>(0))? {
                return Err(StoreError::WorkConflict);
            }
            // Serialize actions on this prompt. Never rewrite a command already
            // in flight, nor accept an action against consumed/cancelled input.
            if !delivery_states(tx,Some(&[command.id.to_string()]))?.iter().any(|state|
                state.prompt_request_id==body.prompt_request_id && state.can_change()) {
                return Err(StoreError::WorkConflict);
            }
            if tx.execute("UPDATE session_prompt_deliveries d SET operation_id=$3,requested=$4,pending=true,error=NULL,interrupt_dispatched=false
                FROM session_prompt_queue q WHERE q.sequence=d.sequence AND q.command_id=$1 AND q.request_id=$2
                AND q.deferred_direct_id IS NULL AND ((NOT d.pending AND d.actual IN ('queue','steer'))
                    OR (d.actual='preparing' AND d.operation_id=q.request_id))",
                params![command.id.to_string(),body.prompt_request_id.to_string(),
                    body.request_id.to_string(),delivery_key(body.delivery)])? != 1 {
                return Err(StoreError::WorkConflict);
            }
            append_event(tx,"command.updated",&command.id.to_string(),&command)?;
            Ok(true)
        })
    }

    pub fn poll_prompt_delivery(
        &self, runner: RunnerId, id: CommandId, poll: PromptDeliveryPoll,
    ) -> Result<Vec<PromptDeliveryState>> {
        let mut db=self.0.get().map_err(|_|StoreError::Internal)?;
        let tx=db.transaction()?;
        check_poll(&tx,runner,id,poll.ownership_epoch,poll.after)?;
        // A delivery-capable owner takes custody of migrated v3 steering work.
        // Old Runners keep polling the legacy column until they are replaced.
        tx.execute("UPDATE session_prompt_queue q SET steering='settled'
            WHERE q.command_id=$1 AND q.steering='requested'
            AND EXISTS(SELECT 1 FROM session_prompt_deliveries d WHERE d.sequence=q.sequence)",[id.to_string()])?;
        let mut changed=false;
        let mut current=delivery_states(&tx,Some(&[id.to_string()]))?;
        for state in poll.observations {
            if state.command_id != id || !matches!(state.actual.as_str(),"preparing"|"queue"|"steer"|"interrupting"|"delivered"|"cancelled") {
                return Err(StoreError::Invalid("Invalid native prompt observation"));
            }
            let Some(existing)=current.iter_mut().find(|old|old.prompt_request_id==state.prompt_request_id)else{continue};
            if !observation_can_advance(existing,&state,poll.after) {continue;}
            changed |= tx.execute("UPDATE session_prompt_deliveries d SET actual=$4,pending=$5,error=$6,interrupt_dispatched=d.interrupt_dispatched OR $8
                FROM session_prompt_queue q WHERE q.sequence=d.sequence AND q.command_id=$1
                AND q.request_id=$2 AND d.operation_id=$3 AND q.sequence<=$7
                AND (d.actual NOT IN ('delivered','cancelled') OR d.actual=$4)
                AND (d.actual IS DISTINCT FROM $4 OR d.pending IS DISTINCT FROM $5 OR d.error IS DISTINCT FROM $6
                    OR (NOT d.interrupt_dispatched AND $8))",
                params![id.to_string(),state.prompt_request_id.to_string(),state.operation_id.to_string(),
                    state.actual,state.pending,state.error,poll.after,state.interrupt_dispatched])? != 0;
            *existing=state;
        }
        tx.execute("UPDATE intent_inputs i SET delivered_ms=COALESCE(delivered_ms,$2)
            FROM session_prompt_deliveries d JOIN session_prompt_queue q ON q.sequence=d.sequence
            WHERE i.sequence=q.sequence AND q.command_id=$1 AND d.actual='delivered'",
            params![id.to_string(),super::super::unix_ms()])?;
        if changed {append_event(&tx,"command.updated",&id.to_string(),&super::command_storage::load(&tx,id)?)?;}
        let states=delivery_states(&tx,Some(&[id.to_string()]))?;
        tx.commit()?;
        Ok(states)
    }

    pub fn steer_session_prompt(
        &self, root: CommandId, body: SteerSessionPrompt, supported: &[RunnerId],
    ) -> Result<SteerSessionPrompt> {
        self.steer_session_prompt_with_delivery(root,body,supported,&[])
    }

    pub(crate) fn steer_session_prompt_with_delivery(
        &self, root: CommandId, body: SteerSessionPrompt, supported: &[RunnerId], delivery_supported: &[RunnerId],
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
            if delivery_supported.contains(&command.runner_id) {
                if tx.execute("UPDATE session_prompt_deliveries d SET operation_id=$3,requested='steer',pending=true,error=NULL,interrupt_dispatched=false
                    FROM session_prompt_queue q WHERE q.sequence=d.sequence AND q.command_id=$1 AND q.request_id=$2
                    AND ((NOT d.pending AND d.actual IN ('queue','steer'))
                        OR (d.actual='preparing' AND d.operation_id=q.request_id))",
                    params![command.id.to_string(),body.prompt_request_id.to_string(),body.request_id.to_string()])? != 1 {
                    return Err(StoreError::WorkConflict);
                }
                append_event(tx,"command.updated",&command.id.to_string(),&command)?;
            } else if tx.execute("UPDATE session_prompt_queue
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

fn cancel_pending_prompt(command: &mut RunnerCommand) -> bool {
    if command.state != CommandState::Pending || !session_interruptible(command) { return false; }
    let progress = AgentProgress { session_id: command.session_id(), message_id: agent_message_id(command.id),
        phase: AgentPhase::Failed, summary: "Prompt cancelled by user before execution".into() };
    command.state = CommandState::Failed;
    command.agent_progress = Some(progress.clone());
    command.result = Some(CommandOutput::Agent { agent: progress });
    true
}

#[test]
fn stateless_interrupt_fences_pending_prompts_and_accepts_all_preparation_phases() {
    for state in [CommandState::Pending,CommandState::Accepted] {
        for phase in [None,Some(AgentPhase::Starting),Some(AgentPhase::Unknown),Some(AgentPhase::Running),
            Some(AgentPhase::WaitingInput),Some(AgentPhase::Finalizing)] {
            let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
                "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
                "ownership_epoch":1,"kind":"run_agent","state":state,"created_unix_ms":1,
                "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"keep this input",
                    "profile":ExecutionProfile::default()}
            })).unwrap();
            command.agent_progress=phase.map(|phase|AgentProgress {phase,session_id:command.session_id(),
                message_id:agent_message_id(command.id),summary:"preparing".into()});
            let input=serde_json::to_value(&command.agent_spec).unwrap();
            assert!(session_interruptible(&command));
            assert_eq!(cancel_pending_prompt(&mut command),state==CommandState::Pending);
            assert_eq!(serde_json::to_value(&command.agent_spec).unwrap(),input);
            if state==CommandState::Pending {
                assert_eq!(command.state,CommandState::Failed);
                assert!(!session_interruptible(&command));
                assert!(!cancel_pending_prompt(&mut command));
            }
        }
    }
}

fn delivery_key(delivery: PromptDelivery) -> &'static str {
    match delivery {
        PromptDelivery::Queue=>"queue", PromptDelivery::Steer=>"steer",
        PromptDelivery::Interrupt=>"interrupt", PromptDelivery::Cancel=>"cancel",
    }
}

fn observation_can_advance(current: &PromptDeliveryState, next: &PromptDeliveryState, after: u64) -> bool {
    current.command_id==next.command_id && current.prompt_request_id==next.prompt_request_id
        && current.operation_id==next.operation_id && current.requested==next.requested
        && current.sequence==next.sequence && next.sequence<=after
        && (!matches!(current.actual.as_str(),"delivered"|"cancelled") || current.actual==next.actual)
        && (!matches!(next.actual.as_str(),"delivered"|"cancelled") || !next.pending)
}

#[test]
fn stateless_prompt_delivery_actions_and_observations_preserve_custody() {
    let mut state=PromptDeliveryState {
        sequence:7,prompt:"same input".into(),attachments:vec![],command_id:CommandId::new(),
        prompt_request_id:RequestId::new(),operation_id:RequestId::new(),requested:PromptDelivery::Queue,
        actual:"queue".into(),pending:false,error:None,interrupt_dispatched:false,
    };
    assert!(state.can_change());
    state.actual="preparing".into();state.pending=true;state.operation_id=state.prompt_request_id;
    assert!(state.can_change(),"An admitted prompt can be withdrawn before native inbox admission");
    state.operation_id=RequestId::new();assert!(!state.can_change(),"Do not overwrite an in-flight action");
    state.actual="queue".into();state.pending=false;
    state.pending=true;assert!(!state.can_change());state.pending=false;
    for terminal in ["delivered","cancelled"] {
        state.actual=terminal.into();assert!(!state.can_change());
        let mut next=state.clone();next.actual="queue".into();
        assert!(!observation_can_advance(&state,&next,7),"Delayed observations cannot resurrect terminal input");
    }
    state.actual="steer".into();assert!(state.can_change());
    let mut next=state.clone();next.actual="delivered".into();
    assert!(observation_can_advance(&state,&next,7));
    assert!(!observation_can_advance(&state,&next,6),"Cannot act before native admission");
    next.pending=true;assert!(!observation_can_advance(&state,&next,7));next.pending=false;
    next.operation_id=RequestId::new();
    assert!(!observation_can_advance(&state,&next,7),"A stale action acknowledgement cannot settle a newer action");
    assert_eq!(queued_prompt_message_id(state.prompt_request_id),queued_prompt_message_id(state.clone().prompt_request_id));
}

pub(super) fn delivery_states(db: &Connection, commands: Option<&[String]>) -> Result<Vec<PromptDeliveryState>> {
    delivery_projection(db, commands, true)
}

/// List/status callers need action state, not the queued input or terminal history.
/// The explicit session delivery endpoint retains the complete content.
pub(super) fn delivery_metadata(db: &Connection, commands: &[String]) -> Result<Vec<PromptDeliveryState>> {
    delivery_projection(db, Some(commands), false)
}

fn delivery_projection(db: &Connection, commands: Option<&[String]>, detail: bool) -> Result<Vec<PromptDeliveryState>> {
    if commands.is_some_and(|ids| ids.is_empty()) { return Ok(vec![]); }
    let distinct=if detail {""} else {"DISTINCT ON (q.command_id)"};
    let order=if detail {"q.sequence"} else {"q.command_id,q.sequence DESC"};
    let mut statement=db.prepare(&format!("SELECT {distinct} q.sequence,q.command_id,q.request_id,d.operation_id,
        d.requested,d.actual,d.pending,
        CASE WHEN $2 OR char_length(d.error)<=320 THEN d.error ELSE left(d.error,319)||'…' END,
        CASE WHEN $2 THEN q.prompt_utf8 ELSE ''::bytea END,
        d.interrupt_dispatched FROM session_prompt_deliveries d
        JOIN session_prompt_queue q ON q.sequence=d.sequence
        WHERE ($1::text[] IS NULL OR q.command_id=ANY($1::text[]))
            AND ($2 OR d.pending OR d.actual IN ('queue','steer','interrupt'))
        ORDER BY {order}"))?;
    let rows=statement.query_map(params![commands.map(|ids|ids.to_vec()),detail],|r|Ok((
        r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,
        r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,bool>(6)?,r.get::<_,Option<String>>(7)?,r.get::<_,Vec<u8>>(8)?,r.get::<_,bool>(9)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut attachments=std::collections::BTreeMap::<u64,Vec<String>>::new();
    if detail && !rows.is_empty() {
        let sequences=rows.iter().map(|row|row.0.to_string()).collect::<Vec<_>>();
        let mut names=db.prepare("SELECT sequence,name FROM session_prompt_queue_attachments
            WHERE sequence=ANY($1::text[]::bigint[]) ORDER BY sequence,kind,position")?;
        for row in names.query_map([sequences],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))? {
            let (sequence,name)=row?;
            attachments.entry(sequence).or_default().push(name);
        }
    }
    rows.into_iter().map(|row|{
        let(sequence,command,prompt,operation,requested,actual,pending,error,text,interrupt_dispatched)=row;
        Ok(PromptDeliveryState {sequence,
            prompt:String::from_utf8(text).map_err(|_|StoreError::Internal)?,
            attachments:attachments.remove(&sequence).unwrap_or_default(),
            command_id:command.parse().map_err(|_|StoreError::Internal)?,
            prompt_request_id:prompt.parse().map_err(|_|StoreError::Internal)?,
            operation_id:operation.parse().map_err(|_|StoreError::Internal)?,
            requested:match requested.as_str() {
                "queue"=>PromptDelivery::Queue,"steer"=>PromptDelivery::Steer,
                "interrupt"=>PromptDelivery::Interrupt,"cancel"=>PromptDelivery::Cancel,
                _=>return Err(StoreError::Internal),
            },actual,pending,error,interrupt_dispatched})
    }).collect()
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
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM session_interrupts WHERE command_id=$1 AND NOT settled)",
        [id.to_string()], |row|row.get::<_,bool>(0))? {
        return Err(StoreError::WorkConflict);
    }
    if !sealed(tx, id)? && tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_prompt_queue WHERE command_id=$1 AND deferred_direct_id IS NULL)",
        [id.to_string()], |row| row.get::<_, bool>(0),
    )? {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}

pub(super) fn require_delivered(tx: &Connection, id: CommandId) -> Result<()> {
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM intent_inputs i JOIN session_prompt_queue q ON q.sequence=i.sequence
        JOIN session_prompt_deliveries d ON d.sequence=q.sequence WHERE q.command_id=$1
        AND d.actual NOT IN ('delivered','cancelled'))",[id.to_string()],|r|r.get::<_,bool>(0))? {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}

/// Fence admission to an absent native source, retaining every queued input and
/// its delivery boundary for the replacement's reconciliation context. This is
/// not a delivered receipt and does not change any requested delivery action.
pub(super) fn seal_lost_source(tx: &Transaction<'_>, id: CommandId) -> Result<()> {
    tx.execute("INSERT INTO session_prompt_queue_seals(command_id) VALUES($1) ON CONFLICT DO NOTHING",
        [id.to_string()])?;
    Ok(())
}

pub(super) fn directions(tx: &Connection, id: &str) -> Result<Vec<String>> {
    queued_directions(tx, id)
}

pub(super) fn recovery_directions(tx: &Connection, id: &str) -> Result<Vec<String>> {
    queued_directions(tx, id)
}

fn queued_directions(tx: &Connection, id: &str) -> Result<Vec<String>> {
    let sql = "SELECT q.prompt_utf8
        FROM session_prompt_queue q WHERE q.command_id=$1 AND q.deferred_direct_id IS NULL
        AND NOT EXISTS(SELECT 1 FROM session_prompt_deliveries d WHERE d.sequence=q.sequence
            AND d.requested='cancel' AND d.actual<>'delivered')
        ORDER BY q.sequence";
    let mut query = tx.prepare(sql)?;
    let prompts = query
        .query_map([id], |row| {
            let text = String::from_utf8(row.get::<_, Vec<u8>>(0)?).map_err(|_| pg::Error::Conversion)?;
            Ok(text)
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    Ok(prompts)
}

#[test]
fn stateless_native_intent_input_never_takes_manual_ownership() {
    let source = include_str!("session_prompt_queue.rs");
    let admission = source.split("pub(crate) fn admit_session_prompt_with_delivery(").nth(1).unwrap()
        .split("pub fn change_prompt_delivery(").next().unwrap();
    assert!(!admission.contains("take_over("));
    assert!(!admission.contains("hold_for_followup("));
    assert!(!admission.contains("TicketState::ManualHeld"));
    assert!(admission.contains("supersede_for_native_input(tx, root)?"));
    // Keep ownership changes and insertion in the same mutation transaction.
    assert!(admission.contains("insert_queued_prompt(tx, command.id"));
    let directions = source.split("fn queued_directions(").nth(1).unwrap()
        .split("#[test]").next().unwrap();
    assert!(directions.contains("ORDER BY q.sequence"));
    assert!(!directions.contains("LIMIT"));
    assert!(!directions.contains(".take("),
        "Review and rework must receive every accepted requirement, without truncation");
}
