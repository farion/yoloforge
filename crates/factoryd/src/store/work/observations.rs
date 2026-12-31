use super::*;

impl Store {
    pub(crate) fn require_intent_recovery_support(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        supported: bool,
    ) -> Result<()> {
        if supported {
            return Ok(());
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        if is_intent_recovery(&command(&tx, id, runner, epoch)?) {
            return Err(StoreError::Invalid(
                "Runner does not support intent recovery",
            ));
        }
        Ok(())
    }
    pub(crate) fn require_merger_support(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        supported: bool,
        recovery: bool,
        checkout_repair: bool,
    ) -> Result<()> {
        if supported && recovery && checkout_repair {
            return Ok(());
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let command = command(&tx, id, runner, epoch)?;
        if !checkout_repair && factory_protocol::project_sync::is_checkout_repair(&command) {
            return Err(StoreError::Invalid(
                "Runner unterstützt die Integrator-Checkout-Reparatur nicht; Runner aktualisieren",
            ));
        }
        if (!supported
            && command
                .agent_spec
                .as_ref()
                .is_some_and(|s| s.role == MERGER_ROLE))
            || (!recovery && is_merger_recovery(&command))
        {
            return Err(StoreError::Invalid("Runner does not support the Merger"));
        }
        Ok(())
    }
    pub(crate) fn require_direct_support(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        supported: bool,
    ) -> Result<()> {
        if supported {
            return Ok(());
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let command = command(&tx, id, runner, epoch)?;
        let direct: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM directs WHERE stream_id=$1)",
            [command.stream_id.to_string()],
            |row| row.get(0),
        )?;
        if direct {
            return Err(StoreError::Invalid("Runner does not support chats"));
        }
        Ok(())
    }
    pub fn require_context_planning_support(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        supported: bool,
    ) -> Result<()> {
        if supported {
            return Ok(());
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let c = command(&tx, id, runner, epoch)?;
        if !supported
            && c.agent_spec
                .as_ref()
                .is_some_and(|s| s.profile.context_planning.is_some())
        {
            return Err(StoreError::Invalid(
                "Runner lacks context-planning-v1 capability",
            ));
        }
        Ok(())
    }
    /// Historical archive reads follow the immutable execution assignment, not
    /// a stream's later scheduling owner. The purge fence remains authoritative.
    pub fn update_profile(&self, id: ProjectId, body: UpdateProfile) -> Result<Project> {
        super::super::knowledge::validate_plan(&body.profile)?;
        self.mutate(
            body.request_id,
            &format!("project.profile/{id}"),
            &body,
            |tx| {
                for text in [
                    &body.profile.toolchain,
                    &body.profile.start_command,
                    &body.profile.test_command,
                ] {
                    if text.len() > 2048
                        || text
                            .chars()
                            .any(|c| c.is_control() && c != '\n' && c != '\t')
                    {
                        return Err(StoreError::Invalid("Invalid execution profile text"));
                    }
                }
                if !body.profile.provider_id.is_empty() || !body.profile.model_id.is_empty() {
                    line(&body.profile.provider_id, 120)?;
                    line(&body.profile.model_id, 200)?;
                }
                let mut value = super::super::relational::load_project(tx, id)?;
                if value.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(value.revision));
                }
                value.profile = body.profile.clone();
                value.revision.0 = value
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                super::super::relational::save_project(tx, &value)?;
                event(tx, "project.updated", id.to_string(), &value)?;
                Ok(value)
            },
        )
    }

    pub fn observe_agent(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ObserveAgent,
    ) -> Result<RunnerCommand> {
        self.observe_agent_report(
            runner,
            id,
            ObserveAgentReport {
                ownership_epoch: body.ownership_epoch,
                progress: body.progress,
                recovery: None,
            },
        )
    }

    pub fn observe_agent_report(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ObserveAgentReport,
    ) -> Result<RunnerCommand> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut value = command(&tx, id, runner, body.ownership_epoch)?;
        validate_agent(&value, &body.progress)?;
        if let Some((step, _)) = factory_protocol::directs::startup_step(Some(&body.progress)) {
            if factory_protocol::directs::accepts_startup_step(&value, step)
                && value.agent_progress.as_ref() != Some(&body.progress)
            {
                value.agent_progress = Some(body.progress);
                super::super::command_storage::progress(&tx, &value)?;
                event(&tx, "command.updated", value.id.to_string(), &value)?;
            }
            tx.commit()?;
            return Ok(value);
        }
        if matches!(value.state, CommandState::Succeeded | CommandState::Failed)
            && value.agent_progress.as_ref() == Some(&body.progress)
            && body.recovery.is_none()
        {
            // A response lost after an accepted observation is not new work.
            tx.commit()?;
            return Ok(value);
        }
        require_agent_observation(value.kind, value.state, body.progress.phase)?;
        let recovery = body.recovery.map(|a| {
            serde_json::to_value(a)
                .expect("unit action enum")
                .as_str()
                .expect("action string")
                .to_owned()
        });
        let old: Option<String> = tx
            .query_row(
                "SELECT action FROM command_recovery_actions WHERE command_id=$1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        if old != recovery {
            if let Some(action) = &recovery {
                tx.execute(
                    "INSERT INTO command_recovery_actions(command_id,action) VALUES($1,$2)
                    ON CONFLICT(command_id) DO UPDATE SET action=excluded.action",
                    params![id.to_string(), action],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM command_recovery_actions WHERE command_id=$1",
                    [id.to_string()],
                )?;
            }
        }
        if body.progress.phase == AgentPhase::Starting && body.progress.summary == AGENT_START_GRANT
        {
            if super::super::controls::holds_execution(
                super::super::controls::load(&tx, value.stream_id)?.map(|control| control.state),
            ) {
                return Err(StoreError::WorkBusy("Agent start is held by a stream control; reconcile the pause before requesting a start grant"));
            }
            if !super::super::agent_policy::permitted(&tx, &value)? {
                super::super::agent_policy::stop(&tx, &value)?;
                tx.commit()?;
                return Err(StoreError::Invalid(
                    "Agentenstart ohne freigegebenen auftragsbezogenen Auslöser gesperrt",
                ));
            }
            if super::super::tasks::deletion_stop_requested(&tx, id)? {
                return Err(StoreError::WorkBusy(
                    "Intent deletion is stopping this command; wait for its stop reconciliation",
                ));
            }
            if value.agent_progress.is_none()
                || factory_protocol::directs::startup_step(value.agent_progress.as_ref()).is_some()
            {
                super::super::checkpoints::pin_native_start(&tx, &value)?;
            }
        }
        if value.agent_progress.as_ref() != Some(&body.progress) || old != recovery {
            let status = match body.progress.phase {
                AgentPhase::WaitingInput => StreamState::WaitingInput,
                AgentPhase::Unknown => StreamState::Blocked,
                _ => StreamState::Running,
            };
            let phase_changed =
                value.agent_progress.as_ref().map(|p| p.phase) != Some(body.progress.phase);
            value.agent_progress = Some(body.progress);
            super::super::command_storage::progress(&tx, &value)?;
            if phase_changed || recovery.is_some() || old.is_some() {
                super::super::intent_state::observe_saved(&tx, &value)?;
            }
            super::super::intent_inputs::observe(&tx, &value)?;
            event(&tx, "command.updated", value.id.to_string(), &value)?;
            let mut owner = stream(&tx, value.stream_id)?;
            if owner.status != status {
                save_stream(&tx, &mut owner, status)?;
            }
        }
        tx.commit()?;
        Ok(value)
    }
}
