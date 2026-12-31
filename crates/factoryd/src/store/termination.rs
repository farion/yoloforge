use super::*;
pub(super) fn binding(tx: &Transaction<'_>, id: CommandId) -> Result<Option<RuntimeBinding>> {
    Ok(tx
        .query_row(
            "SELECT command_id,stream_id,runner_id,ownership_epoch,container_id,
            started_at,daemon_id,endpoint,workspace FROM runtime_bindings WHERE command_id=$1",
            [id.to_string()],
            |r| {
                Ok(RuntimeBinding {
                    command_id: r
                        .get::<_, String>(0)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    stream_id: r
                        .get::<_, String>(1)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    runner_id: r
                        .get::<_, String>(2)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    ownership_epoch: r.get(3)?,
                    runtime: RuntimeRef {
                        container_id: r.get(4)?,
                        started_at: r.get(5)?,
                    },
                    daemon_id: r.get(6)?,
                    endpoint: r.get(7)?,
                    workspace: r.get(8)?,
                })
            },
        )
        .optional()?)
}
pub(super) fn load(tx: &Transaction<'_>, id: CommandId) -> Result<Option<RuntimeTermination>> {
    super::termination_storage::load(tx, id)
}
pub(super) fn active(tx: &Transaction<'_>, id: StreamId) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM runtime_terminations WHERE stream_id=$1 AND state!='stopped')",
        [id.to_string()],
        |r| r.get(0),
    )?)
}
fn save(tx: &Transaction<'_>, value: &RuntimeTermination) -> Result<()> {
    super::termination_storage::save(tx, value)?;
    if value.state == TerminationState::Requested {
        tx.wake_command_on_commit(value.runner_id, value.command_id);
    }
    event(
        tx,
        "runtime.termination",
        value.command_id.to_string(),
        value,
    )
}
impl Store {
    /// Runner discovery also finds historical worktrees whose local journal is
    /// gone. Absence locally is never authority to remove a live Factory stream.
    pub fn worktree_cleanup_allowed(
        &self,
        runner: RunnerId,
        candidate: &factory_protocol::worktree_cleanup::Candidate,
    ) -> Result<bool> {
        Ok(self.worktree_cleanups_allowed(runner, std::slice::from_ref(candidate))?[0])
    }

    pub fn worktree_cleanups_allowed(
        &self,
        runner: RunnerId,
        candidates: &[factory_protocol::worktree_cleanup::Candidate],
    ) -> Result<Vec<bool>> {
        use factory_protocol::worktree_cleanup::Lifecycle;
        if candidates.len() > 256 || candidates.iter().any(|candidate| candidate.epoch == 0) {
            return Err(StoreError::Invalid("Invalid worktree cleanup candidates"));
        }
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let projects = candidates
            .iter()
            .map(|candidate| candidate.project.to_string())
            .collect::<Vec<_>>();
        let streams = candidates
            .iter()
            .map(|candidate| candidate.stream.to_string())
            .collect::<Vec<_>>();
        let epochs = candidates
            .iter()
            .map(|candidate| candidate.epoch.to_string())
            .collect::<Vec<_>>();
        let mut query=tx.prepare(
            "WITH candidates AS (
                SELECT * FROM unnest($1::text[],$2::text[],$3::text[]) WITH ORDINALITY AS input(project,stream,epoch,position)
             ) SELECT
              EXISTS(SELECT 1 FROM streams WHERE id=candidate.stream AND project_id<>candidate.project),
              EXISTS(SELECT 1 FROM directs WHERE stream_id=candidate.stream)
                OR EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
                    WHERE c.stream_id=candidate.stream AND a.role='direct'),
              EXISTS(SELECT 1 FROM commands WHERE stream_id=candidate.stream AND state IN ('pending','accepted'))
                OR EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
                    JOIN commands source ON source.id IN (a.review_source,a.merge_source,a.merge_parent,a.approved_publication_source)
                    WHERE source.stream_id=candidate.stream AND c.state IN ('pending','accepted')),
              EXISTS(SELECT 1 FROM stream_memberships m JOIN tickets t ON t.id=m.ticket_id
                  WHERE m.stream_id=candidate.stream AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))
                OR EXISTS(SELECT 1 FROM stream_tickets m JOIN tickets t ON t.id=m.ticket_id
                  WHERE m.stream_id=candidate.stream AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')),
              EXISTS(SELECT 1 FROM runtime_bindings b LEFT JOIN runtime_terminations t ON t.command_id=b.command_id
                  WHERE b.stream_id=candidate.stream AND b.runner_id=$4 AND b.ownership_epoch=candidate.epoch::numeric AND COALESCE(t.state,'')<>'stopped'),
              EXISTS(SELECT 1 FROM project_integrations i JOIN commands c ON c.id=i.command_id
                  WHERE c.stream_id=candidate.stream AND i.status<>'integrated'),
              EXISTS(SELECT 1 FROM streams WHERE id=candidate.stream),
              EXISTS(SELECT 1 FROM streams s WHERE s.id=candidate.stream AND s.ownership_epoch>=candidate.epoch::numeric
                  AND (s.status IN ('completed','failed')
                      OR EXISTS(SELECT 1 FROM stream_memberships m WHERE m.stream_id=s.id)
                      OR EXISTS(SELECT 1 FROM stream_tickets m WHERE m.stream_id=s.id)))
              FROM candidates candidate ORDER BY candidate.position")?;
        Ok(query
            .query_map(
                params![projects, streams, epochs, runner.to_string()],
                |r| {
                    Ok(Lifecycle {
                        wrong_project: r.get(0)?,
                        chat: r.get(1)?,
                        active_command: r.get(2)?,
                        unfinished_intent: r.get(3)?,
                        unfinished_runtime: r.get(4)?,
                        pending_publication: r.get(5)?,
                        stream_exists: r.get(6)?,
                        terminal_stream: r.get(7)?,
                    }
                    .can_retire())
                },
            )?
            .collect::<pg::Result<Vec<_>>>()?)
    }

    /// Retain inputs through questions/review. Only terminal intents without an active
    /// command on the same stream may release their runner-local cache.
    pub fn input_cleanup_allowed(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
    ) -> Result<bool> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let (command_runner,command_epoch,state,stream,owner_runner,owner_epoch):(String,u64,String,String,String,u64)=tx.query_row(
            "SELECT c.runner_id,c.ownership_epoch::text,c.state,c.stream_id,s.runner_id,s.ownership_epoch
             FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=$1",[id.to_string()],|row|Ok((
                row.get(0)?,row.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
                row.get(2)?,row.get(3)?,row.get(4)?,row.get(5)?,
             ))).optional()?.ok_or(StoreError::NotFound)?;
        if command_runner != runner.to_string() || command_epoch != epoch {
            return Err(StoreError::WorkConflict);
        }
        if !matches!(state.as_str(), "succeeded" | "failed") {
            return Ok(false);
        }
        if owner_runner != runner.to_string() || owner_epoch != epoch {
            return Ok(true); // Old, terminal execution: the new owner has its own transferred originals.
        }
        Ok(tx.query_row(
            "SELECT
             EXISTS(SELECT 1 FROM stream_tickets WHERE stream_id=$1)
             AND NOT EXISTS(SELECT 1 FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
                 WHERE st.stream_id=$1 AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))
             AND NOT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",
            [stream], |row| row.get(0))?)
    }

    pub fn runtime_binding(&self, id: CommandId) -> Result<Option<RuntimeBinding>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        binding(&tx, id)
    }
    pub fn terminal_cleanup_commands(&self, runner: RunnerId) -> Result<Vec<RunnerCommand>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let latest = super::agent_handoff::latest_grant_sql("candidate.command_id");
        super::command_storage::select(&tx,&format!("SELECT c.id FROM commands c
            LEFT JOIN runtime_terminations t ON t.command_id=c.id JOIN streams s ON s.id=c.stream_id
            WHERE c.runner_id=$1 AND c.state IN ('succeeded','failed')
            AND (t.state!='stopped' OR c.id IN (SELECT candidate.command_id FROM questions candidate
                WHERE candidate.answer_request IS NOT NULL AND candidate.state IN ('answer_queued','unknown')
                  AND candidate.id=({latest})))
            AND s.runner_id=c.runner_id AND s.ownership_epoch=c.ownership_epoch
            ORDER BY t.rowid NULLS FIRST,c.id LIMIT 100"),
            params![runner.to_string(),FACTORY_HANDOFF_ACTION])
    }
    pub fn report_runtime_binding(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: RuntimeBinding,
    ) -> Result<RuntimeBinding> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let cmd = super::work::command(&tx, id, runner, body.ownership_epoch)?;
        if body.command_id != id
            || body.stream_id != cmd.stream_id
            || body.runner_id != runner
            || cmd.kind != CommandKind::RunAgent
        {
            return Err(StoreError::WorkConflict);
        }
        if let Some(old) = binding(&tx, id)? {
            return if old == body {
                Ok(old)
            } else {
                Err(StoreError::WorkConflict)
            };
        }
        if cmd.state != CommandState::Accepted || load(&tx, id)?.is_some() {
            return Err(StoreError::WorkConflict);
        }
        line(&body.runtime.started_at, 128)?;
        line(&body.daemon_id, 200)?;
        line(&body.workspace, 4096)?;
        if body.runtime.container_id.len() != 64
            || !body
                .runtime
                .container_id
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
            || !body.workspace.starts_with('/')
        {
            return Err(StoreError::Invalid("Invalid runtime identity"));
        }
        let url = url::Url::parse(&body.endpoint)
            .map_err(|_| StoreError::Invalid("Invalid runtime endpoint"))?;
        if url.scheme() != "http"
            || !matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(StoreError::Invalid(
                "Local credential-free endpoint required",
            ));
        }
        tx.execute(
            "INSERT INTO runtime_bindings(command_id,stream_id,runner_id,ownership_epoch,
                container_id,started_at,daemon_id,endpoint,workspace) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            params![id.to_string(),body.stream_id.to_string(),body.runner_id.to_string(),
                body.ownership_epoch,body.runtime.container_id,body.runtime.started_at,
                body.daemon_id,body.endpoint,body.workspace],
        )?;
        event(&tx, "runtime.bound", id.to_string(), &body)?;
        if super::tasks::deletion_stop_requested(&tx, id)? {
            Self::terminate_deleted_runtime(&tx, &cmd)?;
        }
        tx.commit()?;
        Ok(body)
    }
    pub fn termination(&self, id: CommandId) -> Result<Option<RuntimeTermination>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        load(&tx, id)
    }
    pub fn runner_termination(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<RuntimeTermination>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        if !super::work::inventory_access(
            &db,
            id,
            runner,
            epoch,
            super::work::Inventory::Termination,
        )?
        .1
        {
            return Ok(None);
        }
        let tx = db.read_transaction()?;
        super::work::command_access(&tx, id, runner, epoch, true)?;
        load(&tx, id)
    }
    pub fn request_termination(
        &self,
        id: CommandId,
        body: RequestTermination,
    ) -> Result<RuntimeTermination> {
        self.mutate(
            body.request_id,
            &format!("runtime.terminate/{id}"),
            &body,
            |tx| Self::request_termination_in(tx, id, &body),
        )
    }
    pub(super) fn request_termination_in(
        tx: &Transaction<'_>,
        id: CommandId,
        body: &RequestTermination,
    ) -> Result<RuntimeTermination> {
        Self::request_termination_with_failover(tx, id, body, false)
    }

    pub(super) fn terminate_deleted_runtime(
        tx: &Transaction<'_>,
        cmd: &RunnerCommand,
    ) -> Result<bool> {
        if load(tx, cmd.id)?.is_some() {
            return Ok(true);
        }
        let runtime = if let Some(bound) = binding(tx, cmd.id)? {
            bound.runtime
        } else if let Some(proof) = super::controls::load(tx, cmd.stream_id)?
            .filter(|control| control.command_id == Some(cmd.id))
            .and_then(|control| control.proof)
        {
            RuntimeRef {
                container_id: proof.container_id,
                started_at: proof.started_at,
            }
        } else {
            return Ok(false);
        };
        let owner = super::work::stream(tx, cmd.stream_id)?;
        match Self::request_termination_in(
            tx,
            cmd.id,
            &RequestTermination {
                request_id: RequestId::new(),
                expected_stream_revision: owner.revision,
                previous_request: None,
                runtime,
                reason: "Intent deleted".into(),
            },
        ) {
            Ok(_) => Ok(true),
            Err(StoreError::WorkConflict) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(super) fn request_termination_with_failover(
        tx: &Transaction<'_>,
        id: CommandId,
        body: &RequestTermination,
        automatic_failover: bool,
    ) -> Result<RuntimeTermination> {
        line(&body.reason, 512)?;
        let cmd = super::command_storage::outcome(tx, id)?;
        let mut owner = super::work::stream(tx, cmd.stream_id)?;
        if owner.revision != body.expected_stream_revision {
            return Err(StoreError::RevisionConflict(owner.revision));
        }
        if cmd.kind != CommandKind::RunAgent
            || cmd.state == CommandState::Pending
            || cmd.runner_id != owner.runner_id
            || cmd.ownership_epoch != owner.ownership_epoch
        {
            return Err(StoreError::WorkConflict);
        }
        let latest: String = tx.query_row(
            "SELECT id FROM commands WHERE stream_id=$1 ORDER BY rowid DESC NULLS LAST LIMIT 1",
            [cmd.stream_id.to_string()],
            |r| r.get(0),
        )?;
        if latest != id.to_string() {
            return Err(StoreError::WorkConflict);
        }
        let bound = binding(tx, id)?;
        if let Some(bound) = &bound {
            if bound.runtime != body.runtime {
                return Err(StoreError::WorkConflict);
            }
        } else {
            let c = super::controls::load(tx, cmd.stream_id)?.ok_or(StoreError::WorkConflict)?;
            let p = c.proof.ok_or(StoreError::WorkConflict)?;
            if c.command_id != Some(id)
                || body.runtime.container_id != p.container_id
                || body.runtime.started_at != p.started_at
            {
                return Err(StoreError::WorkConflict);
            }
        }
        match (load(tx, id)?, body.previous_request) {
            (None, None) => {}
            (Some(old), Some(previous))
                if old.request_id == previous
                    && old.state == TerminationState::Unknown
                    && old.runtime == body.runtime => {}
            _ => return Err(StoreError::WorkConflict),
        }
        let v = RuntimeTermination {
            binding: bound,
            request_id: body.request_id,
            command_id: id,
            stream_id: cmd.stream_id,
            runner_id: cmd.runner_id,
            ownership_epoch: cmd.ownership_epoch,
            runtime: body.runtime.clone(),
            previous_request: body.previous_request,
            reason: body.reason.clone(),
            automatic_failover,
            state: TerminationState::Requested,
            summary: "Removal requested; process quiescence not yet confirmed".into(),
            proof: None,
            result: None,
            archive_may_be_incomplete: cmd.state==CommandState::Accepted || !tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$1 AND final_scan_complete)",[id.to_string()],|r|r.get::<_,bool>(0))?,
        };
        save(tx, &v)?;
        super::controls::termination(tx, cmd.stream_id, false)?;
        super::work::save_stream(tx, &mut owner, StreamState::Blocked)?;
        Ok(v)
    }
    pub fn report_termination(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ReportTermination,
    ) -> Result<RuntimeTermination> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut cmd = super::work::command(&tx, id, runner, body.ownership_epoch)?;
        let mut v = load(&tx, id)?.ok_or(StoreError::WorkConflict)?;
        if v.request_id != body.request_id {
            return Err(StoreError::WorkConflict);
        }
        if v.state == TerminationState::Stopped {
            if body.state == v.state && body.proof == v.proof {
                return Ok(v);
            }
            return Err(StoreError::WorkConflict);
        }
        if cmd.state == CommandState::Pending {
            return Err(StoreError::WorkConflict);
        }
        match body.state {
            TerminationState::Unknown if body.proof.is_none() => {
                v.state = TerminationState::Unknown;
                v.summary = "Runtime identity/removal unverified; command remains reserved".into();
            }
            TerminationState::Stopped => {
                let p = body
                    .proof
                    .ok_or(StoreError::Invalid("Removal evidence required"))?;
                line(&p.daemon_id, 200)?;
                if p.runtime != v.runtime
                    || p.observed_unix_ms == 0
                    || v.binding
                        .as_ref()
                        .is_some_and(|b| b.daemon_id != p.daemon_id)
                {
                    return Err(StoreError::WorkConflict);
                }
                v.proof = Some(p);
                v.state = TerminationState::Stopped;
                v.summary="Pinned runtime removed; processes stopped. Archive may be incomplete; volumes and worktree retained.".into();
                if cmd.state == CommandState::Accepted {
                    let progress = AgentProgress {
                        session_id: cmd.session_id(),
                        message_id: agent_message_id(id),
                        phase: AgentPhase::Failed,
                        summary: v.summary.clone(),
                    };
                    cmd.state = CommandState::Failed;
                    cmd.agent_progress = Some(progress.clone());
                    cmd.result = Some(CommandOutput::Agent { agent: progress });
                    super::work::save_command(&tx, &cmd, "failed")?;
                } else {
                    v.summary="Pinned runtime removed after completed execution; original result and archive retained.".into();
                }
                v.result = cmd.result.clone();
                super::questions::close(&tx, id)?;
                super::compaction::terminate(&tx, id)?;
                super::controls::termination(&tx, cmd.stream_id, true)?;
                let mut owner = super::work::stream(&tx, cmd.stream_id)?;
                super::work::save_stream(
                    &tx,
                    &mut owner,
                    if cmd.state == CommandState::Succeeded {
                        StreamState::Review
                    } else {
                        StreamState::Blocked
                    },
                )?;
            }
            _ => return Err(StoreError::WorkConflict),
        }
        if load(&tx, id)?.as_ref() != Some(&v) {
            save(&tx, &v)?;
        }
        tx.commit()?;
        if v.automatic_failover && v.state == TerminationState::Stopped {
            self.wake_scheduler();
        }
        Ok(v)
    }
}
