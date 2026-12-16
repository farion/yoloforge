//! Fence new acknowledgements while a desktop replaces an idle local runner.
use super::*;

pub(super) const WORK_STATUS_SQL: &str = "SELECT
    EXISTS(SELECT 1 FROM commands WHERE runner_id=$1 AND state IN ('pending','accepted'))
    OR EXISTS(SELECT 1 FROM streams WHERE runner_id=$1 AND status NOT IN ('idle','completed'))
    OR EXISTS(SELECT 1 FROM integration_main_deliveries WHERE runner_id=$1 AND lease_until_ms>$2)";

impl Store {
    pub fn runner_is_busy(&self, runner: RunnerId) -> Result<bool> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        Ok(db.query_row(WORK_STATUS_SQL,params![runner.to_string(),crate::unix_ms()],|row|row.get(0))?)
    }

    pub fn hold_runner_restart(&self, runner: RunnerId, request: RequestId) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = super::super::unix_ms();
        let held: Option<String> = tx
            .query_row(
                "SELECT request_id FROM runner_restart_holds WHERE runner_id=$1 AND expires_ms>$2",
                params![runner.to_string(), now],
                |r| r.get(0),
            )
            .optional()?;
        if held.is_some_and(|owner| owner != request.to_string()) {
            return Err(StoreError::WorkConflict);
        }
        // An accepted agent in finalization has already left active execution.
        // Keep the same command and let the replacement resume its journal.
        let blocked: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands c
                LEFT JOIN command_progress p ON p.command_id=c.id
                LEFT JOIN command_results r ON r.command_id=c.id WHERE c.runner_id=$1 AND
                ((c.state='accepted' AND NOT (c.kind='run_agent'
                    AND COALESCE(p.phase,'')='finalizing'))
                 OR COALESCE(r.agent_phase,p.phase)='unknown'))
             OR EXISTS(SELECT 1 FROM streams s WHERE s.runner_id=$1 AND
                (s.status IN ('waiting_input','pausing','paused')
                 OR (s.status='running' AND NOT EXISTS(
                     SELECT 1 FROM commands c JOIN command_progress p ON p.command_id=c.id
                     WHERE c.stream_id=s.id AND c.runner_id=$1
                       AND c.state='accepted' AND c.kind='run_agent'
                       AND p.phase='finalizing'))))
             OR EXISTS(SELECT 1 FROM controls c JOIN streams s ON s.id=c.stream_id
                 WHERE s.runner_id=$1 AND c.state<>'released')
             OR EXISTS(SELECT 1 FROM runtime_terminations r JOIN commands c ON c.id=r.command_id
                 WHERE c.runner_id=$1 AND r.state<>'stopped')
              OR EXISTS(SELECT 1 FROM publication_recovery_holds WHERE runner_id=$1 AND expires_ms>$2)
               OR EXISTS(SELECT 1 FROM project_releases WHERE active=1 AND runner_id=$1)
               OR EXISTS(SELECT 1 FROM integration_main_deliveries WHERE runner_id=$1 AND lease_until_ms>$2)",
            params![runner.to_string(), now], |r| r.get(0),
        )?;
        if blocked {
            return Err(StoreError::Invalid(
                "Runner führt Aufträge aus, wartet auf Eingaben oder beendet eine Runtime; Neustart ist derzeit gesperrt",
            ));
        }
        tx.execute("INSERT INTO runner_restart_holds(runner_id,request_id,expires_ms) VALUES($1,$2,$3)
            ON CONFLICT(runner_id) DO UPDATE SET request_id=excluded.request_id,expires_ms=excluded.expires_ms",
            params![runner.to_string(), request.to_string(), now.saturating_add(180_000)])?;
        tx.commit()?;
        Ok(())
    }

    pub fn release_runner_restart(&self, runner: RunnerId, request: RequestId) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let held: Option<String> = tx
            .query_row(
                "SELECT request_id FROM runner_restart_holds WHERE runner_id=$1",
                [runner.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        if held.is_some_and(|owner| owner != request.to_string()) {
            return Err(StoreError::WorkConflict);
        }
        tx.execute(
            "DELETE FROM runner_restart_holds WHERE runner_id=$1 AND request_id=$2",
            params![runner.to_string(), request.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_runner_work_status_selects_only_scoped_existence_checks() {
        for forbidden in ["json","data","SELECT *","JOIN","ORDER BY"] {
            assert!(!WORK_STATUS_SQL.contains(forbidden));
        }
        assert_eq!(WORK_STATUS_SQL.matches("runner_id=$1").count(),3);
        assert!(WORK_STATUS_SQL.contains("lease_until_ms>$2"));
        assert!(WORK_STATUS_SQL.contains("state IN ('pending','accepted')"));
        assert!(WORK_STATUS_SQL.contains("status NOT IN ('idle','completed')"));
        let response=RunnerWorkStatus { runner_id: RunnerId::new(), busy: true, ready: false };
        assert!(serde_json::to_vec(&response).unwrap().len()<128);
    }

    // Compile-only without explicit database test permission.
    #[test]
    fn runner_work_status_preserves_pending_accepted_and_unresolved_stream_safety() {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        let sql=format!("WITH commands(runner_id,state) AS (VALUES
            ('pending','pending'),('accepted','accepted'),('finished','succeeded'),('failed','failed')),
            streams(runner_id,status) AS (VALUES
            ('idle','idle'),('complete','completed'),('unknown','blocked'),('waiting','waiting_input'),
            ('paused','paused'),('pausing','pausing'),('running','running')),
            integration_main_deliveries(runner_id,lease_until_ms) AS (VALUES ('main-active',2000),('main-expired',1))
            {WORK_STATUS_SQL}");
        for (runner,expected) in [("pending",true),("accepted",true),("finished",false),("failed",false),
            ("idle",false),("complete",false),("unknown",true),("waiting",true),("paused",true),
            ("pausing",true),("running",true),("missing",false),("main-active",true),("main-expired",false)] {
            let actual:bool=db.query_row(&sql,params![runner,1000],|r|r.get(0)).unwrap();
            assert_eq!(actual,expected,"runner={runner}");
        }
    }
}
