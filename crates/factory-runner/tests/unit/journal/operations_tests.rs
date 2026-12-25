use super::legacy_fixtures_tests::{legacy_journal, typed_domain_rows};
use super::*;
use serde_json::{json,Value};

const SERVER: &str="http://operations.invalid";

fn example(journal: &Journal,runner: RunnerId) -> Record {
    let mut record=journal.receive(RunnerCommand {
        id:CommandId::new(),stream_id:StreamId::new(),runner_id:runner,intent_key:None,
        ownership_epoch:1,kind:CommandKind::RunAgent,state:CommandState::Pending,
        result:None,workspace_spec:None,agent_spec:None,agent_progress:None,created_unix_ms:1,
    }).unwrap();
    record.container_actions.insert(RequestId::new(),crate::containment::Attempt {action:ControlAction::Pause});
    let runtime=RuntimeRef {container_id:"container\0original".into(),started_at:"原始".into()};
    record.removals.insert(RequestId::new(),crate::containment::RemovalAttempt {
        runtime:runtime.clone(),proof:Some(RemovalProof {runtime,daemon_id:"daemon\0original".into(),observed_unix_ms:u64::MAX}),
    });
    for state in [CompactionState::Requested,CompactionState::Admitted,CompactionState::Running,
        CompactionState::Succeeded,CompactionState::Failed,CompactionState::Rejected,CompactionState::Unknown,CompactionState::Aborted] {
        let id=RequestId::new();
        record.compactions.insert(id,crate::compaction::Receipt {
            request:Compaction {request_id:id,command_id:record.command.id,session_id:"session\0".into(),
                message_id:compaction_message_id(id),reason:"keep\nall\0bytes".into(),revision:Revision(u64::MAX),
                state:CompactionState::Requested,summary:"Original request summary".into()},
            attempted:true,state,
        });
    }
    record
}

fn example_record(runner: RunnerId) -> Record {
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::open(&dir.path().join("seed.db"), SERVER, runner).unwrap();
    example(&journal, runner)
}

fn legacy(path: &Path,record: &Record,raw: Value) -> Value {
    legacy_journal(path,15,SERVER,record,&raw).unwrap();
    raw
}

#[test]
fn migration_preserves_all_variants_original_scalars_and_recovery_evidence() {
    let temp=tempfile::tempdir().unwrap();
    let path=temp.path().join("runner.db");
    let runner=RunnerId::new();
    let record=example_record(runner);
    let raw=serde_json::to_value(&record).unwrap();
    legacy(&path,&record,raw);
    let journal=Journal::open(&path,SERVER,runner).unwrap();
    let restored=journal.record(record.command.id).unwrap().unwrap();
    assert_eq!(restored.container_actions,record.container_actions);
    assert_eq!(restored.removals,record.removals);
    assert_eq!(restored.compactions,record.compactions);
    let nodes:i64=journal.db.query_row("SELECT count(*) FROM sqlite_master WHERE name='command_nodes'",[],|r|r.get(0)).unwrap();
    assert_eq!(nodes,0);
    journal.save(&restored).unwrap();
    drop(journal);
    let journal=Journal::open(&path,SERVER,runner).unwrap();
    assert_eq!(journal.record(record.command.id).unwrap().unwrap().compactions,record.compactions);
    assert_eq!(journal.db.query_row("SELECT count(*) FROM operation_receipts",[],|r|r.get::<_,u32>(0)).unwrap(),10);
    let detail:String=journal.db.query_row("EXPLAIN QUERY PLAN SELECT request_id FROM operation_receipts WHERE command_id=?1",
        [record.command.id.to_string()],|r|r.get(3)).unwrap();
    assert!(detail.contains("operation_receipts_command"),"{detail}");
}

#[test]
fn unrelated_record_attributes_are_refused_instead_of_dropped_after_operation_migration() {
    let temp=tempfile::tempdir().unwrap();
    let path=temp.path().join("runner.db");
    let runner=RunnerId::new();
    let record=example_record(runner);
    let mut raw=serde_json::to_value(&record).unwrap();
    raw["unrelated_future"]=json!({"ordered":["a",null,"b"]});
    legacy(&path,&record,raw);
    let baseline={
        let db=Connection::open(&path).unwrap();
        (storage::load_record_value(&db,&record.command.id.to_string()).unwrap().unwrap(),typed_domain_rows(&db))
    };
    assert!(Journal::open(&path,SERVER,runner).is_err());
    let db=Connection::open(&path).unwrap();
    assert_eq!(db.query_row("PRAGMA user_version",[],|r|r.get::<_,u32>(0)).unwrap(),15);
    assert_eq!(storage::load_record_value(&db,&record.command.id.to_string()).unwrap().unwrap(),baseline.0);
    assert_eq!(typed_domain_rows(&db),baseline.1);
    assert_eq!(db.query_row("SELECT count(*) FROM sqlite_master WHERE name='operation_receipts'",[],|r|r.get::<_,u32>(0)).unwrap(),0);
}

#[test]
fn unknown_fields_and_conflicting_runtime_or_request_identities_leave_originals_intact() {
    for mode in ["unknown","runtime","command","request","kind_collision"] {
        let temp=tempfile::tempdir().unwrap();
        let path=temp.path().join("runner.db");
        let runner=RunnerId::new();
        let record=example_record(runner);
        let removal=record.removals.keys().next().unwrap().to_string();
        let compaction=record.compactions.keys().next().unwrap().to_string();
        let mut raw=serde_json::to_value(&record).unwrap();
        match mode {
            "unknown"=>raw["compactions"][&compaction]["request"]["unmodeled"]=json!({"retain":true}),
            "runtime"=>raw["removals"][&removal]["proof"]["runtime"]["container_id"]=json!("different"),
            "command"=>raw["compactions"][&compaction]["request"]["command_id"]=json!(CommandId::new()),
            "request"=>raw["compactions"][&compaction]["request"]["request_id"]=json!(RequestId::new()),
            _=>raw["container_actions"][&removal]=json!({"action":"resume"}),
        }
        legacy(&path,&record,raw);
        let baseline={
            let db=Connection::open(&path).unwrap();
            (storage::load_record_value(&db,&record.command.id.to_string()).unwrap().unwrap(),typed_domain_rows(&db))
        };
        assert!(Journal::open(&path,SERVER,runner).is_err(),"{mode}");
        let db=Connection::open(&path).unwrap();
        assert_eq!(db.query_row("PRAGMA user_version",[],|r|r.get::<_,u32>(0)).unwrap(),15);
        assert_eq!(storage::load_record_value(&db,&record.command.id.to_string()).unwrap().unwrap(),baseline.0);
        assert_eq!(typed_domain_rows(&db),baseline.1);
        assert_eq!(db.query_row("SELECT count(*) FROM sqlite_master WHERE name='operation_receipts'",[],|r|r.get::<_,u32>(0)).unwrap(),0);
    }
}

#[test]
fn immutable_evidence_stale_saves_and_cross_command_request_reuse_are_rejected_atomically() {
    let temp=tempfile::tempdir().unwrap();
    let runner=RunnerId::new();
    let journal=Journal::open(&temp.path().join("runner.db"),SERVER,runner).unwrap();
    let original=example(&journal,runner);
    journal.save(&original).unwrap();
    let mut changed=original.clone();
    changed.removals.clear();
    assert!(journal.save(&changed).is_err());
    changed=original.clone();
    changed.compactions.values_mut().next().unwrap().request.reason="changed".into();
    assert!(journal.save(&changed).is_err());
    changed=original.clone();
    changed.compactions.values_mut().find(|r|r.state==CompactionState::Succeeded).unwrap().state=CompactionState::Unknown;
    assert!(journal.save(&changed).is_err());
    changed=original.clone();
    changed.command.id=CommandId::new();
    changed.compactions.clear();
    assert!(journal.save(&changed).is_err());
    assert!(journal.record(changed.command.id).unwrap().is_none());
    for sql in [
        "UPDATE operation_receipts SET kind='unknown'",
        "UPDATE operation_receipts SET control_action=NULL WHERE kind='container_control'",
        "UPDATE operation_receipts SET compaction_attempted=0 WHERE kind='compaction'",
        "UPDATE operation_receipts SET proof_daemon=NULL WHERE kind='runtime_removal'",
        "UPDATE operation_receipts SET compaction_revision='18446744073709551616' WHERE kind='compaction'",
        "UPDATE operation_receipts SET compaction_revision='00' WHERE kind='compaction'",
    ] {assert!(journal.db.execute(sql,[]).is_err(),"{sql}");}
    changed=original.clone();
    changed.container_actions.insert(RequestId::new(),crate::containment::Attempt {action:ControlAction::Resume});
    journal.db.execute_batch("CREATE TEMP TRIGGER fail_operation BEFORE INSERT ON operation_receipts
        BEGIN SELECT RAISE(ABORT,'injected receipt failure'); END").unwrap();
    assert!(journal.save(&changed).is_err());
    assert_eq!(journal.record(original.command.id).unwrap().unwrap().container_actions,original.container_actions);
}
