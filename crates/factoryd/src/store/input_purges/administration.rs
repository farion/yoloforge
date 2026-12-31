use super::*;

impl Store {
    pub(crate) fn input_purge_deadline(
        &self,
        runner: RunnerId,
        before: u64,
    ) -> Result<Option<u64>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        db.query_row(
            "SELECT min(checked_ms+CASE WHEN blocker IS NULL THEN 15000 ELSE 300000 END)
            FROM input_purge_jobs WHERE runner_id=$1 AND complete=0 AND retryable
            AND checked_ms+CASE WHEN blocker IS NULL THEN 15000 ELSE 300000 END>$2",
            params![runner.to_string(), before],
            |row| row.get(0),
        )
        .map_err(Into::into)
    }
    pub fn confirm_input_purge_scope(
        &self,
        ticket: TicketId,
        body: ConfirmInputPurgeScope,
    ) -> Result<bool> {
        if body.commands.is_empty() || body.commands.len() > 100 {
            return Err(StoreError::Invalid(
                "Confirm between one and 100 explicitly inspected command IDs",
            ));
        }
        let result = self.mutate(body.request_id, &format!("input-purge.scope/{ticket}"), &body, |tx| {
            let project: Option<String> = tx.query_row("SELECT t.project_id FROM tickets t JOIN input_purges p ON p.ticket_id=t.id
                JOIN deleted_intents d ON d.ticket_id=t.id WHERE t.id=$1 AND p.prepared=0 AND p.complete=0",
                [ticket.to_string()], |row| row.get(0)).optional()?;
            let project = project.ok_or(StoreError::WorkConflict)?;
            for command in &body.commands {
                let same_project: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                    WHERE c.id=$1 AND s.project_id=$2)", params![command.to_string(), project], |row| row.get(0))?;
                if !same_project { return Err(StoreError::WorkConflict); }
                remember(tx, ticket, *command)?;
            }
            tx.execute("UPDATE input_purges SET checked_ms=0,blocker=NULL,solution=NULL WHERE ticket_id=$1", [ticket.to_string()])?;
            event(tx, "attachments.scope_confirmed", ticket.to_string(),
                &serde_json::json!({"ticket_id":ticket,"commands":body.commands}))?;
            Ok(true)
        });
        result
    }

    pub fn advance_input_purges(&self) -> Result<()> {
        self.advance_input_purges_step().map(|_| ())
    }

    /// True means progress was committed. Shared DB capacity waits in the pool;
    /// changed source revisions remain retryable without applying stale plans.
    pub fn advance_input_purges_step(&self) -> Result<bool> {
        self.advance_input_purges_in(None)
    }

    pub(crate) fn advance_project_input_purges(&self, project: ProjectId) -> Result<bool> {
        self.advance_input_purges_in(Some(project))
    }

    fn advance_input_purges_in(&self, project: Option<ProjectId>) -> Result<bool> {
        // Historical discovery and payload transformations are read-only and
        // use the purge consumer’s dedicated snapshot connection.
        let planned = {
            let mut db = self.0.background("purges")?;
            let tx = db.read_transaction()?;
            let query=NEXT_PURGE_SQL.replacen("WHERE complete=0",&format!("WHERE {} AND complete=0",
                project.map_or_else(||"TRUE".into(),|id|format!("EXISTS(SELECT 1 FROM tickets t WHERE t.id=p.ticket_id AND t.project_id='{id}')"))),1);
            let next: Option<(String, bool, u64)> = tx
                .query_row(&query, [], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })
                .optional()?;
            let Some((id, prepared, revision)) = next else {
                return Ok(false);
            };
            let mut timing = DbTiming::new("input_purge_plan");
            timing.acquired();
            let ticket = id.parse().map_err(|_| StoreError::Internal)?;
            let plan = if prepared {
                let Some(plan) = finish(&tx, ticket)? else {
                    return Ok(false);
                };
                PurgePlan::Cleanup(plan)
            } else {
                PurgePlan::Prepare(prepare(&tx, ticket)?)
            };
            tx.commit()?;
            (ticket, prepared, revision, plan)
        };
        let (ticket, prepared, revision, plan) = planned;
        // Wait using reserved background capacity, not a foreground pool slot.
        let mut timing = DbTiming::new("input_purge_apply");
        let mut db = self.0.background("purges")?;
        timing.acquired();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Defense in depth for the bounded mutation, not a budget for history
        // scans: those have already finished without any workflow lock.
        tx.execute_batch("SET LOCAL statement_timeout='250ms'; SET LOCAL lock_timeout='25ms'")?;
        if let PurgePlan::Prepare(Preparation::Ready { commands, .. }) = &plan {
            // Compete only with mutation of these exact sessions. Check the
            // ticket version AFTER waiting for any concurrent ownership write.
            let ids = commands
                .iter()
                .map(|c| c.id.to_string())
                .collect::<Vec<_>>();
            tx.prepare(
                "SELECT id FROM commands WHERE id=ANY($1::text[]) ORDER BY id FOR NO KEY UPDATE",
            )?
            .query_map([ids], |_| Ok(()))?
            .collect::<pg::Result<Vec<_>>>()?;
        }
        let current = tx
            .query_row(
                "SELECT prepared,complete,input_version FROM input_purges
            WHERE ticket_id=$1 FOR UPDATE",
                [ticket.to_string()],
                |row| {
                    Ok((
                        row.get::<_, bool>(0)?,
                        row.get::<_, bool>(1)?,
                        row.get::<_, u64>(2)?,
                    ))
                },
            )
            .optional()?;
        // A dirty preparation stays runnable. The normal outbox acknowledgement
        // observes it; a superseded cursor never restarts completed work.
        if !plan_is_current(prepared, revision, current) {
            return Ok(false);
        }
        if prepared
            && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM input_purge_jobs
            WHERE ticket_id=$1 AND complete=0)",
                [ticket.to_string()],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Ok(false);
        }
        match plan {
            PurgePlan::Prepare(plan) => apply_preparation(&tx, ticket, plan)?,
            PurgePlan::Cleanup(plan) => plan.apply(&tx, ticket)?,
        }
        tx.commit()?;
        Ok(true)
    }

    pub fn input_purge_status(&self, ticket: TicketId) -> Result<InputPurgeStatus> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let row: Option<(bool, bool, Option<String>, Option<String>)> = db
            .query_row(
                "SELECT complete,prepared,blocker,solution FROM input_purges WHERE ticket_id=$1",
                [ticket.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let (complete, prepared, blocker, solution) = row.ok_or(StoreError::NotFound)?;
        let pending: Option<(Option<String>, bool)> = db
            .query_row(
                "SELECT blocker,retryable FROM input_purge_jobs WHERE ticket_id=$1 AND complete=0
            ORDER BY retryable,rowid LIMIT 1",
                [ticket.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(purge_status(
            ticket, complete, prepared, blocker, solution, pending,
        ))
    }

    pub fn pending_input_purges(&self, runner: RunnerId) -> Result<Vec<InputPurgeJob>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        // Select the job page first, then fetch its relationships in the same
        // query. No per-job lookups, no JSON, and empty jobs remain visible.
        let mut stmt = db.prepare(PENDING_RUNNER_JOBS_SQL)?;
        let now = crate::unix_ms();
        let rows = stmt.query_map(
            params![
                runner.to_string(),
                now.saturating_sub(15_000),
                now.saturating_sub(300_000)
            ],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<u64>>(4)?,
                    r.get::<_, Option<bool>>(5)?,
                ))
            },
        )?;
        let mut jobs: Vec<InputPurgeJob> = Vec::new();
        for row in rows {
            let (request, ticket, command, root, epoch, may_have_session) = row?;
            let request_id = request.parse().map_err(|_| StoreError::Internal)?;
            if jobs.last().is_none_or(|job| job.request_id != request_id) {
                jobs.push(InputPurgeJob {
                    request_id,
                    ticket_id: ticket.parse().map_err(|_| StoreError::Internal)?,
                    runner_id: runner,
                    commands: Vec::new(),
                });
            }
            if let Some(command) = command {
                jobs.last_mut()
                    .ok_or(StoreError::Internal)?
                    .commands
                    .push(InputPurgeCommand {
                        id: command.parse().map_err(|_| StoreError::Internal)?,
                        root: root
                            .ok_or(StoreError::Internal)?
                            .parse()
                            .map_err(|_| StoreError::Internal)?,
                        ownership_epoch: epoch.ok_or(StoreError::Internal)?,
                        may_have_session: may_have_session.ok_or(StoreError::Internal)?,
                    });
            }
        }
        Ok(jobs)
    }

    pub fn report_input_purge(
        &self,
        runner: RunnerId,
        request: RequestId,
        report: InputPurgeReport,
    ) -> Result<InputPurgeStatus> {
        if let Some(reason) = &report.blocker {
            line(reason, 1024)?;
        }
        if !report.complete
            && report
                .blocker
                .as_deref()
                .is_none_or(|value| value.trim().is_empty())
        {
            return Err(StoreError::Invalid(
                "A failed purge needs a concrete blocker and recovery action",
            ));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String, bool)> = tx.query_row("SELECT ticket_id,complete FROM input_purge_jobs WHERE request_id=$1 AND runner_id=$2 FOR UPDATE",
            params![request.to_string(), runner.to_string()], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
        let (id, complete) = row.ok_or(StoreError::WorkConflict)?;
        let ticket = id.parse().map_err(|_| StoreError::Internal)?;
        if !complete {
            tx.execute(
                "UPDATE input_purge_jobs SET complete=$1,blocker=$2,checked_ms=$4,
                retryable=retryable AND $5 WHERE request_id=$3",
                params![
                    report.complete,
                    if report.complete {
                        None
                    } else {
                        report.blocker.as_deref()
                    },
                    request.to_string(),
                    crate::unix_ms(),
                    report.retryable
                ],
            )?;
            if report.complete {
                tx.execute(
                    "UPDATE input_purges SET blocker=NULL,solution=NULL WHERE ticket_id=$1",
                    [id],
                )?;
            } else {
                blocker(
                    &tx,
                    ticket,
                    report
                        .blocker
                        .as_deref()
                        .unwrap_or("Runner-Löschbestätigung fehlt."),
                    if report.retryable {
                        "Die betroffenen Runner verbinden und die genannte Voraussetzung beheben. Der gespeicherte Löschauftrag wird automatisch erneut versucht."
                    } else {
                        "Automatische Löschversuche sind beendet. Der konkrete Löschfehler bleibt gespeichert; mögliche Datenreste wurden nicht als gelöscht bestätigt."
                    },
                )?;
            }
        }
        tx.commit()?;
        drop(db);
        self.input_purge_status(ticket)
    }
}
