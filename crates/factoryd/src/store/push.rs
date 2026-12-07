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
            "SELECT destination,cursor,pending,attempts,next_attempt FROM push_delivery WHERE id=1",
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
        let latest:u64=tx.query_row("SELECT COALESCE(MAX(e.sequence),0) FROM events e JOIN questions q ON q.id=e.aggregate_id WHERE e.kind IN ('question.created','question.updated') AND e.sequence>$1 AND q.state IN ('pending','rejected') AND q.orchestration_note<>$2 AND NOT EXISTS(SELECT 1 FROM question_native n WHERE n.question_id=q.id AND n.permission_action=convert_to($3,'UTF8')) AND NOT EXISTS(SELECT 1 FROM commands c JOIN directs d ON d.stream_id=c.stream_id WHERE c.id=q.command_id)",params![cursor,QUESTION_AUTOMATION_PENDING,FACTORY_HANDOFF_ACTION],|r|r.get(0))?;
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
mod tests {
    use super::*;
    #[test]
    fn wakeups_coalesce_survive_restart_back_off_and_fence_old_destinations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let store = Store::open_test(&path).unwrap();
        // Minimal foreign-key parents; delivery only inspects the durable question state.
        {
            let db = store.0.get().unwrap();
            db.execute_batch("INSERT INTO projects(id,revision,key,name,repository,base_branch,created_ms,
                    deleted,paused,max_sessions,profile_toolchain,profile_start_command,profile_test_command,
                    profile_provider_id,profile_model_id) VALUES('p',1,'P','Push','/repo','main',1,
                    false,false,2,'','','','','');
                INSERT INTO streams(id,project_id,revision,goal,runner_id,ownership_epoch,branch,status,created_ms)
                    VALUES('s','p',1,'Push','r',1,'factory/s','completed',1);
                INSERT INTO commands(id,stream_id,runner_id,state,ownership_epoch,kind,created_ms)
                    VALUES('c','s','r','succeeded',1,'run_agent',1);
                INSERT INTO questions(id,command_id,kind,external_id,session_id,revision,state,orchestration_note)
                    VALUES('q','c','form','f','session',1,'pending','');
                INSERT INTO question_native(question_id) VALUES('q');").unwrap();
            super::super::structured_storage::insert_event(&db,"question.created","q",&serde_json::json!({
                "id":"q","command_id":"c","session_id":"session","revision":1,
                "external":{"external_id":"f","kind":"form","payload":{}},
                "state":"pending","answer":null,"answer_request":null
            })).unwrap();
        }
        let sequence = store.claim_push("first", 1000).unwrap().unwrap();
        assert!(store.claim_push("first", 1001).unwrap().is_none());
        drop(store);
        let store = Store::open_test(&path).unwrap();
        assert!(store.claim_push("first", 30_999).unwrap().is_none());
        assert_eq!(store.claim_push("first", 31_000).unwrap(), Some(sequence));
        assert!(store.claim_push("first", 60_999).unwrap().is_none());
        store.confirm_push("first", sequence, 32_000).unwrap();
        assert!(store.claim_push("first", 100_000).unwrap().is_none());
        assert!(store.claim_push("second", 100_001).unwrap().is_none());
        let second = store.claim_push("second", 100_002).unwrap().unwrap();
        store.confirm_push("first", second, 100_003).unwrap();
        assert!(store.claim_push("second", 100_004).unwrap().is_none());
        {
            let db = store.0.get().unwrap();
            db.execute("UPDATE questions SET state='answered'", [])
                .unwrap();
        }
        assert!(store.claim_push("second", 999_999).unwrap().is_none());
    }
}
