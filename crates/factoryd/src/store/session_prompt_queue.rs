use super::*;

impl Store {
    pub fn queue_session_prompt(
        &self, root: CommandId, body: PromptSession, supported: &[RunnerId],
    ) -> Result<QueuedPromptReceipt> {
        self.mutate(body.request_id, &format!("session.queue_prompt/{root}"), &body, |tx| {
            if (body.prompt.trim().is_empty() && body.images.is_empty() && body.files.is_empty())
                || body.prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            {
                return Err(StoreError::Invalid("Invalid agent prompt"));
            }
            validate_images(&body.images).map_err(StoreError::Invalid)?;
            validate_files(&body.files).map_err(StoreError::Invalid)?;
            let direct: Option<String> = tx.query_row(
                "SELECT data FROM directs WHERE ((data)::jsonb #>> ARRAY['root_command_id'])=$1",
                [root.to_string()], |row| row.get(0),
            ).optional()?;
            let (command, owner) = if let Some(direct) = direct {
                let direct: factory_protocol::directs::Direct = serde_json::from_str(&direct)?;
                if direct.state != factory_protocol::directs::DirectState::Open {
                    return Err(StoreError::WorkConflict);
                }
                let owner = super::work::stream(tx, direct.stream_id.ok_or(StoreError::WorkConflict)?)?;
                let id = direct.current_command_id.ok_or(StoreError::WorkConflict)?;
                let command = super::work::command(tx, id, owner.runner_id, owner.ownership_epoch)?;
                (command, owner)
            } else {
                let (command, owner, _) = super::manual_sessions::context(tx, root)?;
                // A takeover prompt already waiting behind this turn must not
                // be overtaken by prompts sent through the native queue.
                if !super::manual_sessions::held(tx, owner.id)? || super::manual_sessions::has_deferred(tx, root)? {
                    return Err(StoreError::WorkConflict);
                }
                (command, owner)
            };
            let spec = command.agent_spec.as_ref().ok_or(StoreError::WorkConflict)?;
            if !supported.contains(&owner.runner_id) || command.session_root() != root
                || command.state != CommandState::Accepted
                || !command.agent_progress.as_ref().is_some_and(|p| matches!(p.phase, AgentPhase::Running | AgentPhase::WaitingInput))
                || !(implementer_needs_review_snapshot(&command) || spec.manual_turn || spec.discussion
                    || factory_protocol::directs::is_manual_role(&spec.role))
                || super::sessions::closed(tx, root)?
                || super::termination::active(tx, owner.id)?
                || super::tasks::deletion_stop_requested(tx, command.id)?
                || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
                || tx.query_row("SELECT COALESCE((((data)::jsonb #>> ARRAY['paused'])::boolean::integer),0) FROM active_projects WHERE id=$1",
                    [owner.project_id.to_string()], |row| row.get::<_, bool>(0))?
                || sealed(tx, command.id)?
            {
                return Err(StoreError::WorkConflict);
            }
            // A discussion handoff is a distinct Factory action, not chat input
            // to be appended after (or folded into) a different answer.
            if spec.discussion && ((body.images.is_empty() && body.files.is_empty()
                && super::manual_sessions::requests_implementation(&body.prompt))
                || super::manual_sessions::requests_implementation(spec.user_prompt.as_deref().unwrap_or(&spec.prompt)))
            {
                return Err(StoreError::Invalid("Use the discussion handoff after OpenCode finishes the current answer"));
            }
            super::agent_handoff::supersede(tx, root)?;
            tx.execute("INSERT INTO session_prompt_queue(command_id,data) VALUES($1,$2)",
                params![command.id.to_string(), serde_json::to_string(&body)?])?;
            Ok(QueuedPromptReceipt { request_id: body.request_id, command_id: command.id, root })
        })
    }

    pub fn steer_session_prompt(
        &self, root: CommandId, body: SteerSessionPrompt, supported: &[RunnerId],
    ) -> Result<SteerSessionPrompt> {
        self.mutate(body.request_id, &format!("session.steer_prompt/{root}"), &body, |tx| {
            let raw: String = tx.query_row("SELECT data FROM commands WHERE id=$1",
                [body.command_id.to_string()], |row| row.get(0)).optional()?.ok_or(StoreError::WorkConflict)?;
            let command: RunnerCommand = serde_json::from_str(&raw)?;
            let owner = super::work::stream(tx, command.stream_id)?;
            check_poll(tx, command.runner_id, command.id, command.ownership_epoch, 0)?;
            if command.session_root() != root || !supported.contains(&command.runner_id)
                || !command.agent_progress.as_ref().is_some_and(|p| matches!(p.phase, AgentPhase::Running | AgentPhase::WaitingInput))
                || super::sessions::closed(tx, root)? || sealed(tx, command.id)?
                || super::tasks::deletion_stop_requested(tx, command.id)?
                || tx.query_row("SELECT COALESCE((((data)::jsonb #>> ARRAY['paused'])::boolean::integer),0) FROM active_projects WHERE id=$1",
                    [owner.project_id.to_string()], |row| row.get::<_, bool>(0))?
            {
                return Err(StoreError::WorkConflict);
            }
            if tx.execute("UPDATE session_prompt_queue
                SET data=(data::jsonb || '{\"steering\":\"requested\"}'::jsonb)::text
                WHERE command_id=$1 AND data::jsonb->>'request_id'=$2 AND NOT (data::jsonb ? 'steering')",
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
                SET data=(data::jsonb || '{\"steering\":\"settled\"}'::jsonb)::text
                WHERE command_id=$1 AND sequence<=$2 AND data::jsonb->>'request_id'=$3
                AND data::jsonb->>'steering'='requested'",
                params![id.to_string(), poll.after, settled.to_string()])?;
        }
        let next: Option<String> = tx.query_row("SELECT data::jsonb->>'request_id' FROM session_prompt_queue
            WHERE command_id=$1 AND sequence<=$2 AND data::jsonb->>'steering'='requested' ORDER BY sequence LIMIT 1",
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
        let next = tx.query_row(
            "SELECT sequence,(data::jsonb - 'steering')::text FROM session_prompt_queue WHERE command_id=$1 AND sequence>$2 ORDER BY sequence NULLS FIRST LIMIT 1",
            params![id.to_string(), poll.after], |row| Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?)),
        ).optional()?;
        if next.is_none() && poll.seal {
            tx.execute("INSERT INTO session_prompt_queue_seals(command_id) VALUES($1) ON CONFLICT DO NOTHING", [id.to_string()])?;
        }
        tx.commit()?;
        next.map(|(sequence, data)| Ok(QueuedSessionPrompt { sequence, input: serde_json::from_str(&data)? })).transpose()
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
        "SELECT EXISTS(SELECT 1 FROM session_prompt_queue WHERE command_id=$1 AND sequence=$2)",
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
        "SELECT EXISTS(SELECT 1 FROM session_prompt_queue WHERE command_id=$1)",
        [id.to_string()], |row| row.get::<_, bool>(0),
    )? {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}

pub(super) fn directions(tx: &Connection, id: &str) -> Result<Vec<String>> {
    let mut query = tx.prepare("SELECT substr(((data)::jsonb #>> ARRAY['prompt']),1,3000)
        FROM session_prompt_queue WHERE command_id=$1 ORDER BY sequence DESC NULLS LAST LIMIT 6")?;
    let mut prompts = query.query_map([id], |row| row.get(0))?.collect::<pg::Result<Vec<_>>>()?;
    prompts.reverse();
    Ok(prompts)
}
