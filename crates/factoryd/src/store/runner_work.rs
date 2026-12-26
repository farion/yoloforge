//! Compact work metadata for removing or setting up a Runner, never a restart veto.
use super::*;

pub(super) const WORK_STATUS_SQL: &str = "SELECT
    EXISTS(SELECT 1 FROM commands WHERE runner_id=$1 AND state IN ('pending','accepted'))
    OR EXISTS(SELECT 1 FROM streams WHERE runner_id=$1 AND status NOT IN ('idle','completed'))
    OR EXISTS(SELECT 1 FROM integration_main_deliveries WHERE runner_id=$1 AND lease_until_ms>$2)";

impl Store {
    pub fn runner_is_busy(&self, runner: RunnerId) -> Result<bool> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        Ok(db.query_row(WORK_STATUS_SQL,params![runner.to_string(),crate::unix_ms()],|row|row.get(0))?)
    }

}

#[cfg(test)]
#[path = "../../tests/unit/store/runner_work/tests.rs"]
mod tests;
