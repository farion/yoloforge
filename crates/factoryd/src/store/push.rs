use super::*;

impl Store {
    /// Coalesce pending human questions into one wakeup. Lease/retry state is durable
    /// before any HTTP dispatch, including crashes and uncertain provider responses.
    pub fn claim_push(&self, destination: &str, now: u64) -> Result<Option<u64>> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO push_delivery(id,destination) VALUES(1,$1) ON CONFLICT(id) DO NOTHING",
            [destination],
        )?;
        let (bound, cursor, pending, attempts, next): (String, u64, u64, u32, u64) = tx.query_row(
            "SELECT destination,cursor,pending,attempts,next_attempt FROM push_delivery WHERE id=1 FOR UPDATE",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        // A new operator-configured destination starts a fresh delivery scope. No secrets in DB/events.
        if bound != destination {
            tx.execute("UPDATE push_delivery SET destination=$1,cursor=0,pending=0,attempts=0,next_attempt=0 WHERE id=1",[destination])?;
            tx.commit()?;
            return Ok(None);
        }
        if now < next {
            return Ok(None);
        }
        let latest:u64=tx.query_row("SELECT COALESCE(MAX(e.sequence),0) FROM factory_event_feed e JOIN questions q ON q.id=e.aggregate_id WHERE e.kind IN ('question.created','question.updated') AND e.sequence>$1 AND q.state IN ('pending','rejected') AND q.orchestration_note<>$2 AND NOT EXISTS(SELECT 1 FROM question_native n WHERE n.question_id=q.id AND n.permission_action=convert_to($3,'UTF8')) AND NOT EXISTS(SELECT 1 FROM commands c JOIN directs d ON d.stream_id=c.stream_id WHERE c.id=q.command_id)",params![cursor,QUESTION_AUTOMATION_PENDING,FACTORY_HANDOFF_ACTION],|r|r.get(0))?;
        if latest == 0 {
            // An answered question no longer needs a notification, even after an uncertain POST.
            tx.execute("UPDATE push_delivery SET cursor=GREATEST(cursor,pending),pending=0,attempts=0,next_attempt=0 WHERE id=1",[])?;
            tx.commit()?;
            return Ok(None);
        }
        let sequence = pending.max(latest);
        let delay = 30_000u64
            .saturating_mul(1u64 << attempts.min(5))
            .min(900_000);
        tx.execute("UPDATE push_delivery SET pending=$1,attempts=LEAST(attempts+1,32),next_attempt=$2 WHERE id=1",params![sequence,now.saturating_add(delay)])?;
        tx.commit()?;
        Ok(Some(sequence))
    }
    pub fn confirm_push(&self, destination: &str, sequence: u64, now: u64) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        db.execute("UPDATE push_delivery SET cursor=$1,pending=0,attempts=0,next_attempt=$2 WHERE id=1 AND destination=$3 AND pending=$1",params![sequence,now.saturating_add(30_000),destination])?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/push/tests.rs"]
mod tests;
