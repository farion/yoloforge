use super::*;

impl Store {
    pub fn claim_publication_recovery(
        &self,
        runner: RunnerId,
        id: CommandId,
        grant: RequestId,
    ) -> Result<bool> {
        self.claim_result_recovery(runner, id, grant, false)
    }

    pub fn claim_review_snapshot_recovery(
        &self,
        runner: RunnerId,
        id: CommandId,
        grant: RequestId,
    ) -> Result<bool> {
        self.claim_result_recovery(runner, id, grant, true)
    }

    pub fn pending_review_snapshot_recoveries(&self, runner: RunnerId) -> Result<Vec<CommandId>> {
        self.pending_result_recoveries(runner, true)
    }

    pub fn pending_publication_recoveries(&self, runner: RunnerId) -> Result<Vec<CommandId>> {
        self.pending_result_recoveries(runner, false)
    }

    pub(super) fn pending_result_recoveries(
        &self,
        runner: RunnerId,
        review_snapshot: bool,
    ) -> Result<Vec<CommandId>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let ids = {
            let mut query = tx.prepare(
                "SELECT c.id FROM tickets t
                 JOIN commands c ON c.id=t.execution_command
                 WHERE c.runner_id=$1 AND c.state='succeeded'
                   AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued') AND NOT t.draft
                   AND ($2=0 OR EXISTS(SELECT 1 FROM scheduler_runs r WHERE r.ticket_id=t.id AND r.agent_id=c.id))
                 GROUP BY c.id ORDER BY MIN(c.rowid) NULLS FIRST",
            )?;
            let rows = query.query_map(params![runner.to_string(), review_snapshot], |row| {
                row.get::<_, String>(0)
            })?;
            rows.collect::<pg::Result<Vec<_>>>()?
        };
        let mut pending = Vec::new();
        for id in ids {
            let id = id.parse().map_err(|_| StoreError::Internal)?;
            if recoverable_publication(&tx, runner, id, review_snapshot)?.is_some() {
                pending.push(id);
            }
        }
        Ok(pending)
    }

    pub(super) fn claim_result_recovery(
        &self,
        runner: RunnerId,
        id: CommandId,
        grant: RequestId,
        review_snapshot: bool,
    ) -> Result<bool> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some((_, owner)) = recoverable_publication(&tx, runner, id, review_snapshot)? else {
            return Ok(false);
        };
        let now = super::super::super::unix_ms();
        tx.execute(
            "DELETE FROM publication_recovery_holds WHERE expires_ms<=$1",
            [now],
        )?;
        let acquired = tx.execute("INSERT INTO publication_recovery_holds
            (project_id,command_id,runner_id,grant_id,expires_ms) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING",
            params![owner.project_id.to_string(), id.to_string(), runner.to_string(), grant.to_string(),
                now.saturating_add(if review_snapshot { SNAPSHOT_RECOVERY_CLAIM_MS } else { 120_000 })])? == 1;
        tx.commit()?;
        Ok(acquired)
    }

    pub fn release_publication_recovery(
        &self,
        runner: RunnerId,
        id: CommandId,
        grant: RequestId,
    ) -> Result<()> {
        self.release_failed_publication_recovery(runner, id, grant, None)
    }

    pub fn release_failed_publication_recovery(
        &self,
        runner: RunnerId,
        id: CommandId,
        grant: RequestId,
        error: Option<&str>,
    ) -> Result<()> {
        if error.is_some_and(|reason| reason.is_empty() || reason.chars().count() > 2048) {
            return Err(StoreError::Invalid("Invalid recovery error"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Retain a durable cooldown after failure, including across Runner
        // restarts. Repeated releases cannot extend the original cooldown.
        let released = if error.is_some() {
            tx.execute(
                "UPDATE publication_recovery_holds SET expires_ms=LEAST(expires_ms,$4)
                WHERE command_id=$1 AND runner_id=$2 AND grant_id=$3",
                params![
                    id.to_string(),
                    runner.to_string(),
                    grant.to_string(),
                    super::super::super::unix_ms().saturating_add(SNAPSHOT_RETRY_INTERVAL_MS)
                ],
            )?
        } else {
            tx.execute("DELETE FROM publication_recovery_holds WHERE command_id=$1 AND runner_id=$2 AND grant_id=$3",
                params![id.to_string(), runner.to_string(), grant.to_string()])?
        };
        if let Some(reason) = error.filter(|_| released == 1) {
            let command = super::super::command_storage::load(&tx, id)?;
            if review_snapshot_retry_pending(&command)
                && recoverable_publication(&tx, runner, id, true)?.is_some()
            {
                let owner = super::super::work::stream(&tx, command.stream_id)?;
                set_publication_state(&tx, &owner, id, TicketState::SnapshotRetry,
                    &format!("{SNAPSHOT_RETRY_NOTE} Nächster Versuch frühestens in 30 Sekunden. {reason}"))?;
            }
            // Persist each distinct failure, but do not flood both clients'
            // intent history with the same error every thirty seconds.
            let previous: Option<Vec<u8>> = tx.query_row(
                "SELECT reason FROM events WHERE aggregate_id=$1 AND kind='publication.recovery_failed'
                 ORDER BY sequence DESC LIMIT 1", [id.to_string()], |row| row.get(0),
            ).optional()?.flatten();
            if previous.as_deref() != Some(reason.as_bytes()) {
                event(&tx, "publication.recovery_failed", id.to_string(), &reason)?;
            }
        }
        tx.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub fn report_recovered_publication(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ReportRecoveredPublication,
    ) -> Result<()> {
        let oid = |value: &str| {
            matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit())
        };
        if !oid(&body.snapshot_commit)
            || !oid(&body.target_commit)
            || body.snapshot_commit.len() != body.target_commit.len()
        {
            return Err(StoreError::Invalid("Invalid Git commit IDs"));
        }
        self.mutate(body.request_id, &format!("publication.recover/{runner}/{id}"), &body, |tx| {
            let (mut command, mut owner) = recoverable_publication(tx, runner, id, false)?
                .ok_or(StoreError::WorkConflict)?;
            if command.ownership_epoch != body.ownership_epoch
                || command.workspace_spec.as_ref().is_none_or(|s| s.base_branch != body.base_branch)
                || tx.execute("DELETE FROM publication_recovery_holds
                      WHERE command_id=$1 AND runner_id=$2 AND grant_id=$3 AND expires_ms>$4",
                    params![id.to_string(), runner.to_string(), body.grant_id.to_string(), super::super::super::unix_ms()])? != 1
            {
                return Err(StoreError::WorkConflict);
            }
            let Some(CommandOutput::Agent { agent }) = &mut command.result else {
                return Err(StoreError::WorkConflict);
            };
            let previous = agent.summary.lines().filter(|line|
                !line.starts_with("Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:")
            ).collect::<Vec<_>>().join("\n");
            agent.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}\nGit: {} @ {} (Snapshot {})\n\nVorheriger Bericht:\n{}",
                body.base_branch, body.target_commit, body.snapshot_commit, previous);
            let mut end = agent.summary.len().min(32768);
            while !agent.summary.is_char_boundary(end) { end -= 1; }
            agent.summary.truncate(end);
            command.agent_progress = Some(agent.clone());
            super::super::work::save_command(tx, &command, "succeeded")?;
            set_publication_state(tx, &owner, id, TicketState::Done,
                "Factory hat das gesicherte Ergebnis auf dem Zielbranch bestätigt.")?;
            super::super::work::save_stream(tx, &mut owner, StreamState::Review)?;
            event(tx, "publication.recovered", id.to_string(), &body)?;
            Ok(())
        })
    }

    pub fn report_recovered_review_snapshot(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ReportRecoveredReviewSnapshot,
    ) -> Result<()> {
        if !matches!(body.snapshot_commit.len(), 40 | 64)
            || !body.snapshot_commit.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(StoreError::Invalid("Invalid Git snapshot ID"));
        }
        self.mutate(body.request_id, &format!("review-snapshot.recover/{runner}/{id}"), &body, |tx| {
            let (mut command, mut owner) = recoverable_publication(tx, runner, id, true)?
                .ok_or(StoreError::WorkConflict)?;
            if command.ownership_epoch != body.ownership_epoch
                || tx.execute("DELETE FROM publication_recovery_holds
                      WHERE command_id=$1 AND runner_id=$2 AND grant_id=$3 AND expires_ms>$4",
                    params![id.to_string(), runner.to_string(), body.grant_id.to_string(), super::super::super::unix_ms()])? != 1
            {
                return Err(StoreError::WorkConflict);
            }
            let Some(CommandOutput::Agent { agent }) = &mut command.result else {
                return Err(StoreError::WorkConflict);
            };
            let report = agent.summary.split_once("\n\nAgentenergebnis:\n")
                .map_or(agent.summary.as_str(), |(_, report)| report);
            let evidence = if body.unchanged_tree { format!("\n{NO_GIT_CHANGES_MARKER}") } else { String::new() };
            agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}{evidence}\nReview-Snapshot {} nachträglich gesichert.\n\nAgentenergebnis:\n{report}", body.snapshot_commit);
            let mut end = agent.summary.len().min(32768);
            while !agent.summary.is_char_boundary(end) { end -= 1; }
            agent.summary.truncate(end);
            command.agent_progress = Some(agent.clone());
            command.agent_spec.as_mut().ok_or(StoreError::Internal)?.defer_publication = true;
            super::super::work::save_command(tx, &command, "succeeded")?;
            set_publication_state(tx, &owner, id, TicketState::Validating, "")?;
            super::super::work::save_stream(tx, &mut owner, StreamState::Review)?;
            event(tx, "validation.snapshot_recovered", id.to_string(), &body)?;
            Ok(())
        })?;
        self.wake_scheduler();
        Ok(())
    }

    pub fn reconcile_publication(
        &self,
        id: TicketId,
        body: ReconcilePublication,
    ) -> Result<Ticket> {
        let oid = |value: &str| {
            matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit())
        };
        if !oid(&body.target_commit)
            || !oid(&body.integrated_snapshot)
            || body.target_commit.len() != body.integrated_snapshot.len()
        {
            return Err(StoreError::Invalid("Invalid Git commit IDs"));
        }
        self.mutate(body.request_id, &format!("task.reconcile_publication/{id}"), &body, |tx| {
            let mut ticket=super::super::relational::select_tickets(tx,
                "SELECT t.id FROM tickets t JOIN active_projects p ON p.id=t.project_id
                 WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
                [id.to_string()])?.pop().ok_or(StoreError::NotFound)?;
            super::super::draft_resets::require_not_resetting(tx, ticket.id)?;
            require_no_publication_recovery(tx, ticket.project_id)?;
            if ticket.revision != body.expected_revision {
                return Err(StoreError::RevisionConflict(ticket.revision));
            }
            if ticket.draft || ticket.status == TicketState::Cancelled
                || ticket.execution_command != Some(body.command_id)
            {
                return Err(StoreError::WorkConflict);
            }
            let mut command=super::super::command_storage::load(tx,body.command_id)?;
            let mut owner = super::super::work::stream(tx, command.stream_id)?;
            let project=super::super::relational::load_project(tx,ticket.project_id)?;
            let confirmed: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM project_sync
                WHERE project_id=$1 AND head IS NOT NULL)", [ticket.project_id.to_string()], |r| r.get(0))?;
            if project.repository == "factory:managed" || confirmed {
                return Err(StoreError::Invalid("Factory-Projekte nur über die Projektintegration in Sync bestätigen"));
            }
            if owner.project_id != ticket.project_id || !owner.ticket_ids.contains(&id)
                || project.base_branch != body.base_branch
                || command.workspace_spec.as_ref().is_none_or(|w| w.base_branch != body.base_branch)
                || command.kind != CommandKind::RunAgent || command.state != CommandState::Succeeded
                || !command_publication_blocked(&command)
                || command.agent_spec.as_ref().is_none_or(|s| s.read_only)
            {
                return Err(StoreError::WorkConflict);
            }
            // Legacy successful runs already hold their original archive. Keep
            // the historical result in the record and prepend the later proof.
            let Some(CommandOutput::Agent { agent }) = &mut command.result else {
                return Err(StoreError::WorkConflict);
            };
            let old = std::mem::take(&mut agent.summary);
            let historical = old.lines().filter(|line|
                !line.starts_with("Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:")
            ).collect::<Vec<_>>().join("\n");
            agent.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}\nGit: {} @ {} (Snapshot {})\n\nAgentenergebnis:\n{}",
                body.base_branch, body.target_commit, body.integrated_snapshot, historical.trim());
            let mut end = agent.summary.len().min(32768);
            while !agent.summary.is_char_boundary(end) { end -= 1; }
            agent.summary.truncate(end);
            command.agent_progress = Some(agent.clone());
            super::super::work::save_command(tx, &command, "succeeded")?;
            ticket.status = TicketState::TargetMainPending;
            ticket.routing_note = "Nachträgliche Übernahme auf dem Zielbranch bestätigt.".into();
            super::super::scheduler::save_ticket(tx, &mut ticket)?;
            let latest: bool = tx.query_row("SELECT id=$1 FROM commands WHERE stream_id=$2 ORDER BY rowid DESC NULLS LAST LIMIT 1",
                params![command.id.to_string(), owner.id.to_string()], |row| row.get(0))?;
            if latest && owner.status == StreamState::Blocked {
                super::super::work::save_stream(tx, &mut owner, StreamState::Review)?;
            }
            event(tx, "publication.reconciled", id.to_string(), &body)?;
            Ok(ticket)
        })
    }
}
