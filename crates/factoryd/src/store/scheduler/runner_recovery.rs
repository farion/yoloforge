// Registration/input-driven runner binding and retained workspace recovery.
impl Store {
    pub(crate) fn set_runner_presence(
        &self,
        runner: RunnerId,
        generation: u64,
        online: bool,
    ) -> Result<()> {
        let mut connection = self.0.observation().map_err(|_| StoreError::Internal)?;
        let db = connection.observation_transaction()?;
        // A transport closing cannot erase another request's life sign.
        // Generation fencing still prevents an old stream affecting its replacement.
        db.execute("INSERT INTO automatic_runner_contacts(runner_id,seen_ms,presence_generation,presence_online)
            VALUES($1,$2,$3,$4) ON CONFLICT(runner_id) DO UPDATE
            SET seen_ms=CASE WHEN excluded.presence_online THEN GREATEST(automatic_runner_contacts.seen_ms,excluded.seen_ms)
                    ELSE automatic_runner_contacts.seen_ms END,
                presence_generation=excluded.presence_generation,presence_online=excluded.presence_online
            WHERE automatic_runner_contacts.presence_generation<excluded.presence_generation
                OR (automatic_runner_contacts.presence_generation=excluded.presence_generation
                    AND NOT excluded.presence_online)",
            params![runner.to_string(),if online {crate::unix_ms()} else {0},generation,online])?;
        db.commit()?;
        Ok(())
    }

    pub(crate) fn depart_runner(&self, runner: RunnerId, generation: u64) -> Result<()> {
        let mut connection = self.0.observation().map_err(|_| StoreError::Internal)?;
        let db = connection.observation_transaction()?;
        let changed = db.execute(DEPART_RUNNER, params![runner.to_string(), generation])?;
        let Some((kind, aggregate, online)) = departure_event(runner, changed) else {
            db.commit()?;
            return Ok(());
        };
        db.execute(
            "DELETE FROM live_automatic_runners WHERE runner_id=$1",
            [runner.to_string()],
        )?;
        db.execute(
            "DELETE FROM factory_merger_workers WHERE runner_id=$1",
            [runner.to_string()],
        )?;
        runner_inputs_changed(&db, runner)?;
        event(&db, kind, aggregate, &online)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub(crate) fn reconcile_project_runner(&self, project: ProjectId) -> Result<()> {
        let runners = {
            let mut db_lease = self.0.background("scheduler")?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            db.prepare("SELECT r.runner_id,r.server_runner,i.no_intents FROM live_automatic_runners r
                JOIN runner_identities i ON i.id=r.runner_id
                WHERE NOT i.removed AND r.seen_ms>=$2 AND (
                    EXISTS(SELECT 1 FROM local_project_recovery recovery
                        JOIN commands c ON c.id=recovery.command_id JOIN streams s ON s.id=c.stream_id
                        WHERE c.runner_id=r.runner_id AND s.project_id=$1 AND recovery.replacement_id IS NULL)
                    OR (NOT i.no_intents AND EXISTS(SELECT 1 FROM active_projects p
                        WHERE p.id=$1 AND (NOT EXISTS(SELECT 1 FROM scheduler_policies policy WHERE policy.project_id=p.id)
                          OR EXISTS(SELECT 1 FROM scheduler_policies policy WHERE policy.project_id=p.id
                            AND NOT EXISTS(SELECT 1 FROM scheduler_policy_runners selected WHERE selected.project_id=p.id))))))
                ORDER BY r.local_source DESC,r.runner_id")?
                .query_map(params![project.to_string(),crate::unix_ms().saturating_sub(RUNNER_LEASE_MS)],
                    |row|Ok((row.get::<_,String>(0)?,row.get::<_,bool>(1)?,row.get::<_,bool>(2)?)))?
                .collect::<pg::Result<Vec<_>>>()?
        };
        for (runner, server, no_intents) in runners {
            let runner = runner.parse().map_err(|_| StoreError::Internal)?;
            if !no_intents {
                self.autostart_runner_project_at(runner, server, Some(project))?;
            }
            self.recover_local_project_in(runner, Some(project))?;
        }
        Ok(())
    }

    pub fn recover_local_projects(&self, runner: RunnerId) -> Result<()> {
        self.recover_local_project_in(runner, None)
    }

    fn recover_local_project_in(&self, runner: RunnerId, project: Option<ProjectId>) -> Result<()> {
        let mut db = self.0.background("scheduler")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let commands = super::command_storage::select(
            &tx,
            "SELECT c.id FROM local_project_recovery r JOIN commands c ON c.id=r.command_id
             JOIN streams s ON s.id=c.stream_id WHERE r.replacement_id IS NULL AND c.runner_id=$1
                AND ($2::text IS NULL OR s.project_id=$2)",
            params![
                runner.to_string(),
                project.map(|project| project.to_string())
            ],
        )?;
        for old in commands {
            let owner = super::work::stream(&tx, old.stream_id)?;
            let latest: String = tx.query_row(
                "SELECT id FROM commands WHERE stream_id=$1 ORDER BY rowid DESC NULLS LAST LIMIT 1",
                [owner.id.to_string()],
                |r| r.get(0),
            )?;
            if latest != old.id.to_string()
                || owner.runner_id != runner
                || owner.ownership_epoch != old.ownership_epoch
            {
                continue;
            }
            tx.execute_batch("SAVEPOINT local_project_retry")?;
            match Self::enqueue_in(
                &tx,
                owner.id,
                &EnqueueCommand {
                    request_id: RequestId::new(),
                    expected_revision: owner.revision,
                    kind: CommandKind::PrepareWorkspace,
                    prompt: None,
                },
                None,
                false,
            ) {
                Ok(new) => {
                    // Never replay a previous attempt against changed project configuration.
                    if new.workspace_spec != old.workspace_spec {
                        tx.execute_batch("ROLLBACK TO local_project_retry")?;
                    } else {
                        tx.execute("UPDATE local_project_recovery SET replacement_id=$1 WHERE command_id=$2",params![new.id.to_string(),old.id.to_string()])?;
                        tx.execute("UPDATE scheduler_runs SET prepare_id=$1 WHERE prepare_id=$2 AND agent_id IS NULL",params![new.id.to_string(),old.id.to_string()])?;
                        let rows=tx.prepare("SELECT t.id,r.discussion FROM scheduler_runs r
                            JOIN tickets t ON t.id=r.ticket_id WHERE r.prepare_id=$1
                            AND r.agent_id IS NULL AND t.execution_command=$2
                            AND NOT t.draft AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
                            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)")?
                            .query_map(params![new.id.to_string(),old.id.to_string()],
                                |r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?)))?
                            .collect::<pg::Result<Vec<_>>>()?;
                        let ids = rows
                            .iter()
                            .map(|(id, _)| id.parse().map_err(|_| StoreError::Internal))
                            .collect::<Result<Vec<TicketId>>>()?;
                        for (mut ticket, (_, discussion)) in
                            super::relational::tickets_for_ids(&tx, &ids)?
                                .into_iter()
                                .zip(rows)
                        {
                            ticket.execution_command = Some(new.id);
                            ticket.status = if discussion {
                                TicketState::DiscussionPreparing
                            } else {
                                TicketState::ImplementationPreparing
                            };
                            ticket.routing_note="Neuer Arbeitsbereich wird auf dem ursprünglichen Runner vorbereitet. Originalauftrag und Verlauf bleiben erhalten.".into();
                            save_ticket(&tx, &mut ticket)?;
                        }
                        event(
                            &tx,
                            "project.folder_retry",
                            owner.id.to_string(),
                            &serde_json::json!({"previous_command":old.id,"replacement_command":new.id}),
                        )?;
                    }
                }
                Err(
                    StoreError::WorkConflict
                    | StoreError::Invalid(_)
                    | StoreError::RevisionConflict(_),
                ) => {
                    tx.execute_batch("ROLLBACK TO local_project_retry")?;
                }
                Err(e) => return Err(e),
            }
            tx.execute_batch("RELEASE local_project_retry")?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn autostart_runner(&self, runner: RunnerId) -> Result<()> {
        self.autostart_runner_at(runner, false)
    }

    pub(crate) fn autostart_runner_at(&self, runner: RunnerId, server_runner: bool) -> Result<()> {
        self.autostart_runner_project_at(runner, server_runner, None)
    }

    fn autostart_runner_project_at(
        &self,
        runner: RunnerId,
        server_runner: bool,
        project: Option<ProjectId>,
    ) -> Result<()> {
        let mut db = self.0.background("scheduler")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if super::runner_identities::is_removed(&tx, runner)? {
            return Ok(());
        }
        let projects=super::relational::query_projects(&tx,"WHERE NOT p.deleted AND ($1::text IS NULL OR p.id=$1) AND (
            NOT EXISTS(SELECT 1 FROM scheduler_policies policy WHERE policy.project_id=p.id)
            OR (EXISTS(SELECT 1 FROM scheduler_policies policy
                WHERE policy.project_id=p.id AND NOT EXISTS(
                    SELECT 1 FROM scheduler_policy_runners r WHERE r.project_id=policy.project_id))))
            ORDER BY p.rowid",[project.map(|project|project.to_string())])?;
        for mut p in projects {
            {
                // A server registration cannot claim an unbound desktop path.
                if server_runner && super::work::absolute_runner_path(&p.repository) {
                    continue;
                }
                let tasks: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM tickets WHERE project_id=$1)",
                    [p.id.to_string()],
                    |r| r.get(0),
                )?;
                let used: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM streams WHERE project_id=$1)",
                    [p.id.to_string()],
                    |r| r.get(0),
                )?;
                if p.setup.is_none() && (!tasks || used) {
                    continue;
                }
                if !p.repository.contains("://")
                    && !is_local_repository(&p.repository)
                    && !p.repository.contains('@')
                {
                    p.repository = "factory:managed".into();
                }
                bind_project_runner(&mut p, runner);
                p.revision.0 += 1;
                super::relational::save_project(&tx, &p)?;
                event(&tx, "project.automatic_setup", p.id.to_string(), &p)?;
            }
            if let Some(mut existing) = policy(&tx, p.id)? {
                existing.runner_ids = vec![runner];
                existing.revision.0 += 1;
                save_policy(&tx, &existing)?;
            } else {
                save_policy(
                    &tx,
                    &SchedulerPolicy {
                        project_id: p.id,
                        revision: Revision(1),
                        enabled: true,
                        runner_ids: vec![runner],
                        max_parallel: p.max_sessions,
                        intent_order: Vec::new(),
                    },
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

const DEPART_RUNNER: &str =
    "UPDATE automatic_runner_contacts SET seen_ms=0,presence_generation=$2,presence_online=false
            WHERE runner_id=$1 AND presence_generation<$2";
fn departure_event(runner: RunnerId, changed: usize) -> Option<(&'static str, String, bool)> {
    (changed != 0).then(|| ("runner.connection", runner.to_string(), false))
}
