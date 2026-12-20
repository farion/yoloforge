//! Compact work metadata for removing or setting up a Runner, never a restart veto.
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
