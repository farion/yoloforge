use super::*;

impl Store {
    pub(super) fn dispatch_policies(&self, project: Option<ProjectId>) -> Result<Vec<ProjectId>> {
        let mut db = self.0.background("scheduler")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        super::controls::release_manual_intent_pauses(&tx, project)?;
        super::controller_lifecycle::retire_superseded(&tx, project)?;
        super::controller_lifecycle::retire_offline(
            &tx,
            crate::unix_ms().saturating_sub(RUNNER_LEASE_MS),
            project,
        )?;
        super::question_orchestrator::expire_checks(&tx, crate::unix_ms(), project)?;
        super::manual_sessions::advance_deferred(&tx, project)?;
        super::directs::advance_queued_in(&tx, project)?;
        super::agent_handoff::advance(&tx, project)?;
        super::manual_sessions::advance_recovered_implementations(&tx, project)?;
        let policies = tx
            .prepare(
                "SELECT p.project_id FROM scheduler_policies p
            WHERE p.enabled AND ($1::text IS NULL OR p.project_id=$1) ORDER BY p.rowid NULLS FIRST",
            )?
            .query_map([project.map(|id| id.to_string())], |row| {
                row.get::<_, String>(0)?
                    .parse::<ProjectId>()
                    .map_err(|_| pg::Error::Conversion)
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        tx.commit()?;
        drop(db);
        Ok(policies)
    }
}
