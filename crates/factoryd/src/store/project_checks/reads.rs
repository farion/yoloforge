use super::*;

impl Store {
    pub(crate) fn project_check_queue(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        start_protocol: bool,
    ) -> Result<(Option<wire::Job>, Option<u64>)> {
        let result = self.try_project_check_queue(runner, registration, start_protocol);
        if let Err(error) = &result {
            self.report_validation_queue_bug(error);
        }
        result
    }

    fn try_project_check_queue(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        start_protocol: bool,
    ) -> Result<(Option<wire::Job>, Option<u64>)> {
        let (ready, deadline) = {
            let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            if !super::super::runner_identities::accepts_intents(&db, runner)? {
                return Ok((None, None));
            }
            let now = crate::unix_ms();
            let (expired, deadline, project, queued) =
                db.query_row(&check_readiness_sql(), [now], |r| {
                    Ok((
                        r.get::<_, bool>(0)?,
                        r.get(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<u64>>(3)?,
                    ))
                })?;
            match (project, queued) {
                (Some(project), Some(at)) if !expired && now < at.saturating_add(PREFERENCE_MS) => {
                    let (own, best) = db.query_row(
                        VALIDATOR_TIMES,
                        params![
                            project,
                            now.saturating_sub(factory_core::RUNNER_LEASE_MS),
                            runner.to_string()
                        ],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    validation_ready(now, at, deadline, own, best)
                }
                (project, _) => (expired || project.is_some(), deadline),
            }
        };
        // Keep the original transactional claim/epoch fences after the cheap
        // read-only eligibility check. A lost race claims nothing.
        claim_ready_check(ready, deadline, || {
            self.claim_project_check(runner, registration, start_protocol)
        })
    }

    #[doc(hidden)]
    pub fn engineer_repair_commits(
        &self,
        project: ProjectId,
        integration: u64,
    ) -> Result<Vec<String>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(db
            .prepare(
                "SELECT DISTINCT p.commit_oid FROM project_validation_runs v
            JOIN project_integrations i ON i.sequence=v.integration
            JOIN project_engineer_publications p ON p.command_id=v.engineer_command
             WHERE i.project_id=$1 AND i.sequence=$2 AND i.source LIKE 'intent/%'",
            )?
            .query_map(params![project.to_string(), integration], |r| r.get(0))?
            .collect::<pg::Result<Vec<_>>>()?)
    }

    pub(crate) fn project_check_runs(
        &self,
        project: ProjectId,
        run: Option<RequestId>,
        before: Option<RequestId>,
    ) -> Result<Vec<wire::Run>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        super::super::relational::load_project(&db, project)?;
        runs_matching(&db, project, run, run.is_some(), None, before, None)
    }

    pub(crate) fn runner_project_check_runs(
        &self,
        runner: RunnerId,
        id: CommandId,
    ) -> Result<Vec<wire::Run>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let command = super::super::command_storage::load(&db, id)?;
        let owner = super::super::relational::load_stream(&db, command.stream_id)?;
        if !chat_validation_reader(runner, &command, &owner) {
            return Err(StoreError::WorkConflict);
        }
        runs(&db, owner.project_id)
    }
}
