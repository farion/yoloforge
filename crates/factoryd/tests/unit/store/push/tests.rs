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
        super::super::structured_storage::insert_event(
            &db,
            "question.created",
            "q",
            &serde_json::json!({
                "id":"q","command_id":"c","session_id":"session","revision":1,
                "external":{"external_id":"f","kind":"form","payload":{}},
                "state":"pending","answer":null,"answer_request":null
            }),
        )
        .unwrap();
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
