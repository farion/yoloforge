use super::*;

fn claim_check_values(
    runner: RunnerId,
    registration: RegistrationId,
    job: &wire::Job,
    integration: u64,
    start_protocol: bool,
    now: u64,
) -> Vec<pg::Value> {
    // Let each timestamp's target column determine its PostgreSQL type. A
    // CASE with NULL and a reused untyped parameter can infer text instead.
    params![
        runner.to_string(),
        registration.to_string(),
        now + LEASE,
        now,
        job.id.to_string(),
        integration,
        job.commit,
        job.lease_token.map(|id| id.to_string()),
        start_protocol,
        (!start_protocol).then_some(now)
    ]
}

impl Store {
    pub(crate) fn claim_project_check(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        start_protocol: bool,
    ) -> Result<Option<wire::Job>> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        if !super::super::runner_identities::accepts_intents(&db, runner)? {
            return Ok(None);
        }
        // Reconcile leases before allocation. Only delivery interrupted before
        // script admission can reuse the same durable Intent budget.
        expire_leases(&db, None)?;
        let row = db
            .query_row(CLAIM_CHECK, [], |r| {
                Ok((
                    wire::Job {
                        id: r
                            .get::<_, String>(0)?
                            .parse()
                            .map_err(|_| pg::Error::Conversion)?,
                        project: r
                            .get::<_, String>(1)?
                            .parse()
                            .map_err(|_| pg::Error::Conversion)?,
                        commit: r.get(2)?,
                        branch: r.get(3)?,
                        lease_token: start_protocol.then(RequestId::new),
                    },
                    r.get::<_, u64>(4)?,
                ))
            })
            .optional()?;
        if let Some((job, integration)) = &row {
            db.execute(
                "UPDATE project_validation_runs SET state='running',runner_id=$1,registration=$2,
                 lease_until=$3,queued_ms=COALESCE(queued_ms,started_ms),started_ms=$4,
                 integration=$6,commit_oid=$7,lease_token=$8,start_protocol=$9,
                 script_started_ms=$10 WHERE id=$5",
                claim_check_values(
                    runner,
                    registration,
                    job,
                    *integration,
                    start_protocol,
                    crate::unix_ms(),
                ),
            )?;
            super::super::intent_state::integration_transition(&db, job.project, *integration)?;
            super::super::sync_targets::changed(&db, job.project)?;
        }
        db.commit()?;
        Ok(row.map(|(job, _)| job))
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/store/project_checks/claim_tests.rs"]
mod tests;
