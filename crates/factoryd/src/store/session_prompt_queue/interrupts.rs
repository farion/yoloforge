use super::*;

impl Store {
    /// Factory-hosted sessions use the durable outbox as their turn fence.
    /// Settlement follows native delivery, never precedes it.
    pub fn pin_factory_session_interrupt(
        &self,
        command: &RunnerCommand,
        busy: Option<f64>,
    ) -> Result<Option<(RequestId, Option<f64>)>> {
        let actor = super::super::factory_merger::actor();
        if command.runner_id != actor {
            return Err(StoreError::WorkConflict);
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        super::super::work::command_access(&tx, command.id, actor, command.ownership_epoch, true)?;
        let pending: Option<(String, bool, Option<f64>)> = tx
            .query_row(
                "SELECT request_id,turn_pinned,turn_busy FROM session_interrupts
             WHERE command_id=$1 AND NOT settled ORDER BY request_id LIMIT 1 FOR UPDATE",
                [command.id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let pinned = if let Some((request, pinned, turn)) = pending {
            let turn = if pinned { turn } else { busy };
            if !pinned {
                tx.execute("UPDATE session_interrupts SET turn_pinned=TRUE,turn_busy=$2 WHERE request_id=$1",
                    params![request, turn])?;
            }
            Some((request.parse().map_err(|_| StoreError::Internal)?, turn))
        } else {
            None
        };
        tx.commit()?;
        Ok(pinned)
    }

    pub fn cancel_factory_initial_prompt(&self, command: CommandId) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        let owner: String = db.query_row(
            "SELECT runner_id FROM commands WHERE id=$1",
            [command.to_string()],
            |r| r.get(0),
        )?;
        if owner != super::super::factory_merger::actor().to_string() {
            return Err(StoreError::WorkConflict);
        }
        db.execute("INSERT INTO session_cancelled_initial_prompts(command_id) VALUES($1) ON CONFLICT DO NOTHING",
            [command.to_string()])?;
        Ok(())
    }

    pub fn factory_initial_prompt_cancelled(&self, command: CommandId) -> Result<bool> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM session_cancelled_initial_prompts WHERE command_id=$1)",
            [command.to_string()],
            |r| r.get(0),
        )?)
    }

    pub fn factory_session_interrupt_generation(&self, command: CommandId) -> Result<u64> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(db.query_row(
            "SELECT COUNT(*) FROM session_interrupts WHERE command_id=$1 AND turn_pinned",
            [command.to_string()],
            |r| r.get(0),
        )?)
    }

    pub fn interrupt_session(
        &self,
        root: CommandId,
        body: InterruptSession,
    ) -> Result<InterruptSession> {
        let result = self.mutate(
            body.request_id,
            &format!("session.interrupt/{root}"),
            &body,
            |tx| Self::interrupt_session_in(tx, root, &body),
        );
        result
    }
    pub(in crate::store) fn interrupt_session_in(
        tx: &Transaction<'_>,
        root: CommandId,
        body: &InterruptSession,
    ) -> Result<InterruptSession> {
        let direct =
            super::super::workflow_storage::directs_for_ids(tx, vec![root.to_string()])?.pop();
        let exists = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE id=$1)",
            [body.command_id.to_string()],
            |r| r.get::<_, bool>(0),
        )?;
        if let Some(direct) = direct.as_ref().filter(|_| !exists) {
            // A locally durable submission has no server command yet.
            // Do not touch the running command or another queued prompt.
            tx.execute(
                "INSERT INTO direct_prompt_cancellations(direct_id,prompt_request_id)
                    VALUES($1,$2) ON CONFLICT DO NOTHING",
                params![direct.id.to_string(), body.command_id.to_string()],
            )?;
            tx.execute(
                "DELETE FROM session_prompt_queue WHERE deferred_direct_id=$1 AND request_id=$2",
                params![direct.id.to_string(), body.command_id.to_string()],
            )?;
            return Ok(body.clone());
        }
        let mut command = super::super::command_storage::load(tx, body.command_id)?;
        let owner = super::super::work::stream(tx, command.stream_id)?;
        if command.session_root() != root
            && direct.as_ref().is_none_or(|d| {
                d.stream_id != Some(command.stream_id) || d.current_command_id != Some(command.id)
            })
            || !session_interruptible(&command)
            || owner.runner_id != command.runner_id
            || owner.ownership_epoch != command.ownership_epoch
        {
            return Err(StoreError::WorkConflict);
        }
        if cancel_pending_prompt(&mut command) {
            // Fence admission itself. A later Runner ACK sees the terminal
            // command and cannot start its preparation or native prompt.
            super::super::command_storage::save_result(tx, &command)?;
            tx.execute("INSERT INTO cancelled_prompts_without_session(command_id) VALUES($1) ON CONFLICT DO NOTHING",
                    [command.id.to_string()])?;
            event(tx, "command.updated", command.id.to_string(), &command)?;
            return Ok(body.clone());
        }
        // Hold automatic scheduling just as an explicit user prompt does.
        let session_root = command.session_root();
        if direct.is_none()
            && super::super::workflow_storage::direct_by_root(tx, session_root)?.is_none()
        {
            let (_, owner, mut ticket) = super::super::manual_sessions::context(tx, session_root)?;
            if !super::super::manual_sessions::held(tx, owner.id)? {
                super::super::manual_sessions::hold_for_followup(
                    tx,
                    &command,
                    &owner,
                    &mut ticket,
                )?;
            }
        }
        super::super::agent_handoff::supersede(tx, session_root)?;
        // Multiple gestures before the Runner polls mean one interruption.
        if tx.execute("INSERT INTO session_interrupts(request_id,command_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
                params![body.request_id.to_string(), command.id.to_string()])?>0 {
                notify_interrupt(tx,command.runner_id)?;
            }
        tx.wake_command_on_commit(command.runner_id, command.id);
        Ok(body.clone())
    }

    pub fn poll_session_interrupt(
        &self,
        runner: RunnerId,
        id: CommandId,
        poll: SessionInterruptPoll,
    ) -> Result<Option<RequestId>> {
        if poll.settled.is_none() {
            let db = self.0.read().map_err(|_| StoreError::Internal)?;
            let (_, pending) = super::super::work::inventory_access(
                &db,
                id,
                runner,
                poll.ownership_epoch,
                super::super::work::Inventory::Interrupt,
            )?;
            if !pending {
                return Ok(None);
            }
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        // A stop is higher priority than queue admission, pause and finalization.
        // Ownership/authentication still apply, but none of those phases veto it.
        let command =
            super::super::work::command_access(&tx, id, runner, poll.ownership_epoch, true)?;
        if command.state != CommandState::Accepted {
            tx.execute(
                "UPDATE session_interrupts SET settled=TRUE WHERE command_id=$1",
                [id.to_string()],
            )?;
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
        next.map(|id| id.parse().map_err(|_| StoreError::Internal))
            .transpose()
    }

    pub fn pending_session_interrupts(&self, runner: RunnerId) -> Result<Vec<CommandId>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let mut query = db.prepare(
            "SELECT i.command_id FROM session_interrupts i
            JOIN commands c ON c.id=i.command_id JOIN streams s ON s.id=c.stream_id
            WHERE NOT i.settled AND c.runner_id=$1 AND c.state='accepted'
                AND s.runner_id=c.runner_id AND s.ownership_epoch=c.ownership_epoch
            ORDER BY i.request_id LIMIT 100",
        )?;
        let ids = query
            .query_map([runner.to_string()], |r| r.get::<_, String>(0))?
            .collect::<pg::Result<Vec<_>>>()?;
        ids.into_iter()
            .map(|id| id.parse().map_err(|_| StoreError::Internal))
            .collect()
    }

    pub fn session_interrupt_wakeup(
        &self,
        runner: RunnerId,
    ) -> std::sync::Arc<tokio::sync::Notify> {
        self.0.work_wakeups.interrupts.channel(runner)
    }

    pub(crate) fn session_interrupt_revision(&self, runner: RunnerId) -> u64 {
        self.0.work_wakeups.interrupts.revision(runner)
    }
}
