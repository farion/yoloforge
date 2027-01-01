use super::*;

impl Store {
    /// Git can be expensive. Build the candidate without the database writer
    /// lock, then compare the exact target and queue row before changing either.
    fn process_integration(&self, project: ProjectId, sequence: u64) -> Result<wire::Integration> {
        let token = RequestId::new().to_string();
        let (row, head, tips, reviewed) = {
            let mut conn = self.0.background("orchestration")?;
            let db = conn.transaction()?;
            // Bare-repository merges do not write the agent's shared worktree.
            // A running repair or validation therefore cannot reserve main.
            lock_integration_tickets(&db, project, [sequence])?;
            db.query_row(
                "SELECT sequence FROM project_integrations
                WHERE project_id=$1 AND sequence=$2 FOR UPDATE",
                params![project.to_string(), sequence],
                |r| r.get::<_, u64>(0),
            )?;
            let row = entry(&db, project, sequence)?;
            let now = crate::unix_ms();
            let busy: bool = db.query_row(
                "SELECT processing_until_ms>$2 OR retry_after_ms>$2
                FROM project_integrations WHERE sequence=$1",
                params![sequence, now],
                |r| r.get(0),
            )?;
            if row.status != Status::Queued || busy {
                return Ok(row);
            }
            let head = base(&db, project)?;
            // A reviewed intent must never carry an unrelated submission past validation.
            let reviewed = reviewed_tip(&row.source, row.command, row.resolution.as_deref());
            let tips = if row.source.starts_with("intent/") {
                vec![(sequence, repair_source(&row).to_owned())]
            } else {
                db.prepare(
                    "SELECT sequence,COALESCE(resolution_oid,oid) FROM project_integrations i
                WHERE project_id=$1 AND sequence>=$2 AND status='queued'
                AND source NOT LIKE 'intent/%'
                AND processing_until_ms<=$3 AND retry_after_ms<=$3
                ORDER BY sequence LIMIT 64",
                )?
                .query_map(params![project.to_string(), sequence, now], |r| {
                    Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<pg::Result<Vec<_>>>()?
            };
            db.execute("UPDATE project_integrations SET processing_token=$1,processing_until_ms=$2,processing_failed=false
                WHERE sequence=$3",params![token,now.saturating_add(600_000),sequence])?;
            super::super::intent_state::integration_transition(&db, project, sequence)?;
            super::super::sync_targets::changed(&db, project)?;
            db.commit()?;
            (row, head, tips, reviewed)
        };
        let capture = super::super::git_journal::Capture::start();
        let mut included = Vec::new();
        let candidate = (|| {
            let repo = self.sync_repo(project, &head)?;
            let mut owners = tips.iter();
            let merged = merge_queue(
                &head,
                tips.iter().map(|(_, tip)| tip.clone()).collect::<Vec<_>>(),
                |base, tip| {
                    let (owner, _) = owners.next().expect("one owner per queued tip");
                    let result = super::super::git_journal::for_integration(*owner, || {
                        git::merge_tips(&repo, base, &[tip.to_owned()])
                    });
                    if matches!(&result, Ok(Some(_))) {
                        included.push((*owner, tip.to_owned()));
                    }
                    result
                },
            )?;
            if let Some(commit) = &merged {
                git::keep(&repo, commit)?;
            }
            Ok::<_, StoreError>(merged)
        })();
        let mut conn = self.0.background("orchestration")?;
        let db = conn.transaction()?;
        lock_integration_tickets(&db, project, tips.iter().map(|(id, _)| *id))?;
        capture.save(&db, project, Some(sequence))?;
        if candidate.is_err() {
            db.commit()?;
            return Err(candidate.err().expect("failed candidate"));
        }
        let merged = candidate?;
        let paused: bool = db.query_row(
            "SELECT paused FROM active_projects WHERE id=$1",
            [project.to_string()],
            |r| r.get(0),
        )?;
        let claimed: bool = db.query_row(
            "SELECT processing_token=$1 FROM project_integrations WHERE sequence=$2 FOR UPDATE",
            params![token, sequence],
            |r| r.get::<_, Option<bool>>(0).map(|v| v.unwrap_or(false)),
        )?;
        if !claimed {
            return entry(&db, project, sequence);
        }
        if paused
            || entry(&db, project, sequence)?.status != Status::Queued
            || base(&db, project)? != head
        {
            db.execute("UPDATE project_integrations SET processing_token=NULL,processing_until_ms=0 WHERE sequence=$1",[sequence])?;
            db.commit()?;
            return entry(
                &*self
                    .0
                    .read()
                    .map_err(|_| StoreError::Internal)?
                    .read_transaction()
                    .map_err(|_| StoreError::Internal)?,
                project,
                sequence,
            );
        }
        if let Some(commit) = merged.as_deref().filter(|_| reviewed) {
            let result = publish_reviewed(&db, project, sequence, &head, commit)?;
            db.commit()?;
            self.wake_scheduler();
            return Ok(result);
        }
        if merged.is_none() {
            super::super::git_journal::milestone(
                &db,
                project,
                sequence,
                MergerIntegrationStep::Conflict,
                repair_source(&row),
                None,
                None,
            )?;
        }
        let row = db.query_row(
            &format!(
                "UPDATE project_integrations SET status=$1,base_oid=$2,result_oid=$3,
            resolution_oid=COALESCE($5,resolution_oid),
            processing_token=NULL,processing_until_ms=0,processing_failed=false
            WHERE sequence=$4 RETURNING {FIELDS}"
            ),
            params![
                if merged.is_some() {
                    "proposed"
                } else {
                    "conflict"
                },
                head,
                None::<String>,
                sequence,
                merged
            ],
            decode,
        )?;
        if let Some(commit) = row
            .resolution
            .as_deref()
            .filter(|_| row.status == Status::Proposed)
        {
            // Only Sync submissions can share this candidate. Intent candidates
            // stay separate; Sync never queues or waits for project validation.
            // A conflicting or technically failed tip was never included.
            for (id, tip) in included.into_iter().filter(|(id, _)| *id != sequence) {
                if db.execute("UPDATE project_integrations SET status='proposed',base_oid=$1,resolution_oid=$2,
                    processing_token=NULL,processing_until_ms=0,processing_failed=false,retry_after_ms=0
                    WHERE project_id=$3 AND sequence=$4 AND status='queued' AND COALESCE(resolution_oid,oid)=$5",
                    params![head,commit,project.to_string(),id,tip])?>0 {
                    super::super::intent_state::integration_transition(&db,project,id)?;
                }
            }
            super::super::project_checks::queue(&db, sequence, commit)?;
        }
        super::super::intent_state::integration_transition(&db, project, sequence)?;
        super::super::sync_targets::changed(&db, project)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(row)
    }

    pub fn integration_tick(&self) -> Result<()> {
        self.integration_tick_in(None)
    }

    pub(crate) fn integration_project_tick(&self, project: ProjectId) -> Result<()> {
        self.integration_tick_in(Some(project))
    }

    fn integration_tick_in(&self, project: Option<ProjectId>) -> Result<()> {
        self.finish_proposals(project)?;
        let mut db_lease = self.0.background("orchestration")?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let now = crate::unix_ms();
        let query = READY_INTEGRATIONS.replace(
            "WHERE i.status='queued'",
            &format!(
                "WHERE {} AND i.status='queued'",
                crate::background::project_scope(project, "i.project_id")
            ),
        );
        let rows = db
            .prepare(&query)?
            .query_map([now], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        drop(db);
        drop(db_lease);
        for (project, sequence) in rows {
            let id = project.parse().map_err(|_| StoreError::Internal)?;
            if let Err(error) = self.process_integration(id, sequence) {
                eprintln!("Projektintegration {project}/{sequence}: {error:?}");
                // Retry only this submission. Later independent commits do
                // not depend on its technical failure or backoff.
                let mut connection = self.0.background("orchestration")?;
                let db = connection.transaction()?;
                lock_integration_tickets(&db, id, [sequence])?;
                db.execute(
                    "UPDATE project_integrations SET retry_after_ms=$1,processing_failed=true,
                        processing_token=NULL,processing_until_ms=0 WHERE sequence=$2 AND status='queued'",
                      params![now.saturating_add(PROCESSING_RETRY_MS), sequence])?;
                super::super::intent_state::integration_transition(&db, id, sequence)?;
                super::super::sync_targets::changed(&db, id)?;
                db.commit()?;
            }
        }
        self.checkout_repair_tick(project)?;
        self.integrator_maintenance_tick_in(project)?;
        self.personal_merger_tick(project)?;
        Ok(())
    }

    fn finish_proposals(&self, project: Option<ProjectId>) -> Result<()> {
        let rows = {
            let mut db_lease = self.0.background("orchestration")?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            // Pending Intent checks own no main slot. A missing first check is
            // queued; consumed failures/interruption go to automatic repair.
            let validated = super::super::project_checks::INTEGRATION_READY
                .replace("$1", "i.sequence")
                .replace("$2", "i.resolution_oid");
            let needs_validation = super::super::project_checks::CANDIDATE_NEEDS_VALIDATION
                .replace("$1", "i.sequence")
                .replace("$2", "i.resolution_oid");
            let scope = crate::background::project_scope(project, "i.project_id");
            let rows=db.prepare(&format!("SELECT i.project_id,i.sequence,i.base_oid,i.resolution_oid
                FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
                JOIN project_sync s ON s.project_id=i.project_id
                WHERE {scope} AND i.status='proposed' AND NOT p.paused
                AND i.retry_after_ms<=$1
                AND s.head IS NOT NULL AND (({validated}) OR ({needs_validation}))
                AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=i.project_id)
                ORDER BY i.sequence LIMIT 16"))?
                .query_map([crate::unix_ms()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            rows
        };
        for (project, sequence, base, resolution) in rows {
            if let Err(error) = self.approve_resolution(
                project.parse().map_err(|_| StoreError::Internal)?,
                sequence,
                wire::ApproveResolution {
                    base: base.clone(),
                    resolution: resolution.clone(),
                },
            ) {
                // One broken proposal must not suppress the queue and other
                // projects' validated results on every scheduler tick.
                eprintln!("Projektfreigabe {project}/{sequence}: {error:?}");
                let db = self.0.background("orchestration")?;
                db.execute(
                    "UPDATE project_integrations SET retry_after_ms=$1
                    WHERE sequence=$2 AND status='proposed' AND base_oid=$3 AND resolution_oid=$4",
                    params![
                        crate::unix_ms().saturating_add(PROCESSING_RETRY_MS),
                        sequence,
                        base,
                        resolution
                    ],
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn approve_resolution(
        &self,
        project: ProjectId,
        sequence: u64,
        input: wire::ApproveResolution,
    ) -> Result<wire::Integration> {
        // While validation runs, do not repeatedly walk the entire backlog's
        // Git history on every scheduler tick. Recheck the gate below before
        // advancing main, including when a result arrives concurrently.
        let intent = {
            let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
            let db = connection.transaction()?;
            let row = entry(&db, project, sequence)?;
            let paused: bool = db.query_row(
                "SELECT paused FROM active_projects WHERE id=$1",
                [project.to_string()],
                |r| r.get(0),
            )?;
            if !paused
                && row.status == Status::Proposed
                && row.base.as_deref() == Some(&input.base)
                && row.resolution.as_deref() == Some(&input.resolution)
                && proposal_action(
                    &input.base,
                    &base(&db, project)?,
                    super::super::project_checks::integration_ready(
                        &db,
                        sequence,
                        &input.resolution,
                    )?,
                ) == ProposalAction::Validate
            {
                super::super::project_checks::queue(&db, sequence, &input.resolution)?;
                db.commit()?;
                return Ok(row);
            }
            row.source.starts_with("intent/")
        };
        // Git ancestry determines which Sync submissions the final candidate
        // contains. Never complete another Intent merely through ancestry.
        // Do expensive Git reads outside the writer; recheck rows when applying.
        let queued = {
            let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            let rows = db
                .prepare(
                    "SELECT sequence,COALESCE(resolution_oid,oid) FROM project_integrations
                WHERE project_id=$1 AND source NOT LIKE 'intent/%'
                    AND status IN ('queued','proposed') ORDER BY sequence",
                )?
                .query_map([project.to_string()], |r| {
                    Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<pg::Result<Vec<_>>>()?;
            rows
        };
        let mut covered = Vec::new();
        if !queued.is_empty() {
            let repo = self.sync_repo(project, &input.resolution)?;
            for (id, oid) in queued {
                match git::ancestor(&repo, &oid, &input.resolution) {
                    Ok(true) => covered.push((id, oid)),
                    Ok(false) => {}
                    // This other submission retains its own Git error/retry.
                    // A missing unrelated object cannot block a valid result.
                    Err(error) => eprintln!("Integrationsabdeckung {project}/{id}: {error:?}"),
                }
            }
        }
        // Script repair merges must retain both the original candidate and the
        // Engineer's commit. Run ancestry checks before acquiring a DB writer.
        let repair_commits = if intent {
            self.engineer_repair_commits(project, sequence)?
        } else {
            Vec::new()
        };
        if !repair_commits.is_empty() {
            let repo = self.sync_repo(project, &input.resolution)?;
            for commit in repair_commits {
                if !git::ancestor(&repo, &commit, &input.resolution)? {
                    return Err(StoreError::Invalid(
                        "Merger result must contain the Engineer's script repair commit",
                    ));
                }
            }
        }
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        lock_integration_tickets(
            &db,
            project,
            std::iter::once(sequence).chain(covered.iter().map(|(id, _)| *id)),
        )?;
        let row = entry(&db, project, sequence)?;
        if row.status == Status::Integrated && row.result.as_deref() == Some(&input.resolution) {
            return Ok(row);
        }
        if row.status != Status::Proposed
            || row.base.as_deref() != Some(&input.base)
            || row.resolution.as_deref() != Some(&input.resolution)
        {
            return Err(StoreError::WorkConflict);
        }
        let paused: bool = db.query_row(
            "SELECT paused FROM active_projects WHERE id=$1",
            [project.to_string()],
            |r| r.get(0),
        )?;
        if paused {
            return Err(StoreError::Invalid(
                "Projekt ist pausiert; vor der Freigabe fortsetzen",
            ));
        }
        let action = proposal_action(
            &input.base,
            &base(&db, project)?,
            super::super::project_checks::integration_ready(&db, sequence, &input.resolution)?,
        );
        if action == ProposalAction::Validate {
            super::super::project_checks::queue(&db, sequence, &input.resolution)?;
            db.commit()?;
            return entry(
                &*self
                    .0
                    .read()
                    .map_err(|_| StoreError::Internal)?
                    .read_transaction()
                    .map_err(|_| StoreError::Internal)?,
                project,
                sequence,
            );
        }
        if action == ProposalAction::Advance {
            advance(&db, project, &input.base, &input.resolution)?;
            db.execute("UPDATE project_integrations SET status='integrated',result_oid=resolution_oid,resolution_oid=NULL WHERE sequence=$1", [sequence])?;
            super::super::git_journal::milestone(
                &db,
                project,
                sequence,
                MergerIntegrationStep::FactoryMerged,
                &input.resolution,
                None,
                None,
            )?;
            for (id, oid) in covered {
                if db.execute("UPDATE project_integrations SET status='integrated',base_oid=$1,result_oid=$2,resolution_oid=NULL,
                    processing_token=NULL,processing_until_ms=0,processing_failed=false,retry_after_ms=0
                    WHERE project_id=$3 AND sequence=$4 AND COALESCE(resolution_oid,oid)=$5 AND status IN ('queued','proposed')",
                    params![input.base,input.resolution,project.to_string(),id,oid])?>0 {
                    super::super::git_journal::milestone(&db,project,id,MergerIntegrationStep::FactoryMerged,&input.resolution,None,None)?;
                    super::super::intent_state::integration_transition(&db,project,id)?;
                }
            }
        } else {
            // Main advanced while the check/repair ran. Retain the candidate as
            // the next source and merge again, without renewing its budget.
            db.execute("UPDATE project_integrations SET status='queued',merger_prepare=NULL,merger_command=NULL,retry_after_ms=0
                WHERE sequence=$1", [sequence])?;
        }
        let row = entry(&db, project, sequence)?;
        super::super::intent_state::integration_transition(&db, project, sequence)?;
        if action != ProposalAction::Advance || input.base == input.resolution {
            super::super::sync_targets::changed(&db, project)?;
        }
        db.commit()?;
        if action == ProposalAction::Advance {
            self.wake_scheduler();
        }
        Ok(row)
    }

    pub(crate) fn retry_personal_merger(
        &self,
        project: ProjectId,
        sequence: u64,
    ) -> Result<wire::Integration> {
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        lock_integration_tickets(&db, project, [sequence])?;
        if db.execute(&format!("UPDATE project_integrations i SET
            status=CASE WHEN status='proposed' THEN status ELSE 'queued' END,
            base_oid=CASE WHEN status='proposed' THEN base_oid END,
            merger_prepare=NULL,merger_command=NULL,retry_after_ms=0 WHERE project_id=$1 AND sequence=$2 AND ({PERSONAL_RETRYABLE})"),
            params![project.to_string(), sequence])? != 1 { return Err(StoreError::WorkConflict); }
        super::super::agent_policy::authorize(
            &db,
            super::super::agent_policy::Repair::Integration(sequence),
        )?;
        super::super::intent_state::integration_transition(&db, project, sequence)?;
        let row = entry(&db, project, sequence)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(row)
    }

    fn personal_merger_tick(&self, project: Option<ProjectId>) -> Result<()> {
        let mut connection = self.0.background("orchestration")?;
        let db = connection.transaction()?;
        super::super::project_checks::expire_leases(&db, project)?;
        super::super::project_checks::recover_lease_interruptions(&db, project)?;
        let now = crate::unix_ms();
        let scope = crate::background::project_scope(project, "i.project_id");
        // A failed check is not a Git conflict. Keep its exact candidate,
        // failure and log; repair it below while retaining status='proposed'.
        // Restore legacy validation-derived conflicts only if no agent owns
        // them and no later Git conflict/script-merge superseded the failure.
        let restored=db.prepare(&format!("UPDATE project_integrations i SET status='proposed'
            WHERE {scope} AND i.status='conflict' AND i.merger_command IS NULL AND i.resolution_oid IS NOT NULL
            AND EXISTS(SELECT 1 FROM active_projects p WHERE p.id=i.project_id AND NOT p.paused)
            AND EXISTS(SELECT 1 FROM project_validation_runs v
                WHERE v.id=(SELECT id FROM project_validation_runs
                    WHERE integration=i.sequence AND commit_oid=i.resolution_oid ORDER BY sequence DESC LIMIT 1)
                AND v.state IN ('failed','script_error')
                AND v.engineer_command IS NULL
                AND NOT EXISTS(SELECT 1 FROM project_merger_git_operations g
                    WHERE g.integration_sequence=i.sequence AND g.integration_step='conflict'
                      AND g.started_ms>=v.finished_ms))
            RETURNING i.project_id,i.sequence"))?
            .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project, sequence) in restored {
            let project = project.parse().map_err(|_| StoreError::Internal)?;
            super::super::intent_state::integration_transition(&db, project, sequence)?;
            super::super::sync_targets::changed(&db, project)?;
        }
        // A terminal command is history, not an owner of unfinished work.
        // Recover legacy parked conflicts as well as newly failed turns, while
        // retaining their worktree, journal and command history. Never override
        // a native question, explicit interruption or concrete technical fault.
        let finished=db.prepare(&format!("SELECT i.project_id,i.sequence,c.state,e.blocker,
                EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','rejected')),
                EXISTS(SELECT 1 FROM session_interrupts s WHERE s.command_id=c.id)
                    OR EXISTS(SELECT 1 FROM agent_policy_stops s WHERE s.command_id=c.id)
            FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
            JOIN commands c ON c.id=i.merger_command
            LEFT JOIN factory_merger_executions e ON e.command_id=c.id
            WHERE {scope} AND (i.status='conflict' OR ({FAILED_CANDIDATE})) AND NOT p.paused AND i.retry_after_ms<=$1
                AND c.state IN ('succeeded','failed')
            ORDER BY i.sequence LIMIT 16 FOR UPDATE OF i"))?
            .query_map([now],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?,
                r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,
                r.get::<_,bool>(4)?,r.get::<_,bool>(5)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project, sequence, state, blocker, waiting_input, stopped) in finished {
            // Blocked older conflicts must not monopolize this bounded batch.
            db.execute(
                "UPDATE project_integrations SET retry_after_ms=$1 WHERE sequence=$2",
                params![now.saturating_add(PROCESSING_RETRY_MS), sequence],
            )?;
            if !automatic_merger_retry(&state, blocker.as_deref(), waiting_input, stopped) {
                continue;
            }
            db.execute("UPDATE project_integrations SET merger_command=NULL,merger_prepare=NULL WHERE sequence=$1",
                [sequence])?;
            let project = project.parse().map_err(|_| StoreError::Internal)?;
            super::super::intent_state::integration_transition(&db, project, sequence)?;
            super::super::sync_targets::changed(&db, project)?;
        }
        let rows = db.prepare(&format!("SELECT i.project_id,i.sequence,COALESCE(i.resolution_oid,i.oid),i.base_oid,i.status
            FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
            WHERE {scope} AND (i.status='conflict' OR ({FAILED_CANDIDATE})) AND i.merger_command IS NULL AND NOT p.paused
            AND i.retry_after_ms<=$1
            ORDER BY i.sequence LIMIT 16 FOR UPDATE OF i SKIP LOCKED"))?
            .query_map([now], |r| Ok((r.get::<_, String>(0)?,r.get::<_, u64>(1)?,r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,r.get::<_,String>(4)?)))?.collect::<pg::Result<Vec<_>>>()?;
        for (project, sequence, oid, pinned, status) in rows {
            // Model/runner availability and preparation are asynchronous. Give
            // later conflicts a turn even when the oldest batch cannot start.
            db.execute(
                "UPDATE project_integrations SET retry_after_ms=$1 WHERE sequence=$2",
                params![now.saturating_add(10_000), sequence],
            )?;
            let id: ProjectId = project.parse().map_err(|_| StoreError::Internal)?;
            if base(&db, id).ok().as_deref() != Some(&pinned) {
                db.execute("UPDATE project_integrations SET status='queued',merger_prepare=NULL,retry_after_ms=0 WHERE sequence=$1", [sequence])?;
                super::super::intent_state::integration_transition(&db, id, sequence)?;
                continue;
            }
            let cause = super::super::agent_policy::Repair::Integration(sequence);
            if !super::super::agent_policy::available(&db, cause)? {
                continue;
            }
            let failure = db
                .query_row(
                    "SELECT v.state,v.log_utf8 FROM project_validation_runs v
                 JOIN project_integration_check_runs owned ON owned.id=v.id
                 JOIN project_integrations i ON i.sequence=owned.owner_integration
                 LEFT JOIN commands repair ON repair.id=v.repair_command
                  WHERE i.sequence=$1 AND i.status='proposed'
                      AND v.state IN ('failed','script_error','interrupted')
                      AND NOT (v.repair_applied AND COALESCE(repair.state='succeeded',false))
                ORDER BY v.sequence DESC LIMIT 1",
                    [sequence],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)),
                )
                .optional()?;
            let Some(instruction) = integration_repair_prompt(
                &status,
                &pinned,
                &oid,
                failure
                    .as_ref()
                    .map(|(state, log)| (state.as_str(), log.as_slice())),
            ) else {
                continue;
            };
            let repairs = db
                .prepare(
                    "SELECT DISTINCT p.commit_oid FROM project_validation_runs v
                 JOIN project_engineer_publications p ON p.command_id=v.engineer_command
                 JOIN project_integrations i ON i.sequence=v.integration
                 WHERE v.integration=$1 AND i.source LIKE 'intent/%'",
                )?
                .query_map([sequence], |r| r.get::<_, String>(0))?
                .collect::<pg::Result<Vec<_>>>()?;
            let script_repairs = if repairs.is_empty() {
                String::new()
            } else {
                format!(
                "\nAlso merge these Project Engineer script-repair commits and preserve them as ancestors of \
                your result: {}. Resolve the script integration conflict without weakening validation or tests.",
                repairs.join(", "))
            };
            let previous = db
                .query_row(
                    "SELECT c.id FROM integration_merger_commands h
                JOIN commands c ON c.id=h.command_id WHERE h.integration=$1
                AND c.state IN ('succeeded','failed') ORDER BY c.rowid DESC LIMIT 1",
                    [sequence],
                    |r| r.get::<_, String>(0),
                )
                .optional()?;
            let recovery = if let Some(previous) = previous {
                let command = super::super::command_storage::load(
                    &db,
                    previous.parse().map_err(|_| StoreError::Internal)?,
                )?;
                let summary = match &command.result {
                    Some(CommandOutput::Agent { agent }) => agent.summary.as_str(),
                    _ => command
                        .agent_progress
                        .as_ref()
                        .map_or("", |agent| agent.summary.as_str()),
                };
                format!("\n\nA previous integration-repair attempt ended without an integrated result. \
                    Inspect the existing worktree and diagnose the previous failure before continuing. \
                    Preserve useful existing changes; do not blindly repeat failed steps. \
                    If a concrete technical problem prevents progress, report its exact cause. \
                    Previous command: {previous}\nPrevious result:\n{summary}")
            } else {
                String::new()
            };
            db.execute_batch("SAVEPOINT start_project_merger")?;
            match super::super::project_merger::enqueue_integration(&db,id,sequence,
                format!("{PERSONAL_MERGER_PREFIX}{sequence} {pinned} {oid}\n\n{instruction}{script_repairs}{recovery}")) {
                Ok(command)=>{
                    if let Some(command)=&command {
                        super::super::agent_policy::claim(&db,cause,command.id)?;
                        if failure.is_some() {
                            db.execute("UPDATE project_validation_runs SET repair_command=$1,repair_applied=false
                                 WHERE id=(SELECT v.id FROM project_validation_runs v
                                      JOIN project_integration_check_runs owned ON owned.id=v.id
                                      LEFT JOIN commands repair ON repair.id=v.repair_command
                                      WHERE owned.owner_integration=$2 AND $3::text IS NOT NULL
                                          AND v.state IN ('failed','script_error','interrupted')
                                          AND NOT (v.repair_applied AND COALESCE(repair.state='succeeded',false))
                                    ORDER BY v.sequence DESC LIMIT 1)",
                                 params![command.id.to_string(),sequence,oid])?;
                        }
                    }
                    db.execute(ASSIGN_REPAIR,
                        repair_assignment(id,command.as_ref().map(|c|c.id),sequence))?;
                    super::super::intent_state::integration_transition(&db,id,sequence)?;
                },
                Err(StoreError::Invalid(_)|StoreError::WorkConflict|StoreError::RevisionConflict(_))=>{
                    db.execute_batch("ROLLBACK TO start_project_merger")?;
                },
                Err(error)=>return Err(error),
            }
            db.execute_batch("RELEASE start_project_merger")?;
        }
        db.commit()?;
        Ok(())
    }
}
