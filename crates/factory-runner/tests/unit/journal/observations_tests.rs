use super::legacy_fixtures_tests::{legacy_journal, typed_domain_rows};
use super::*;
use serde_json::json;

const SERVER:&str="http://observations.invalid";

fn example(journal:&Journal,runner:RunnerId)->Record {
    let mut record=journal.receive(RunnerCommand {
        id:CommandId::new(),stream_id:StreamId::new(),runner_id:runner,intent_key:None,
        ownership_epoch:1,kind:CommandKind::RunAgent,state:CommandState::Pending,
        result:None,workspace_spec:None,agent_spec:None,agent_progress:None,created_unix_ms:1,
    }).unwrap();
    record.excerpt=Some(SessionExcerpt {
        session_id:record.command.session_id(),session_title:Some("原始\u{0}title".into()),activity:Some("".into()),
        revision:Revision(u64::MAX),captured_unix_ms:u64::MAX,older_omitted:true,
        messages:vec![
            ExcerptMessage {id:"duplicate".into(),kind:"tool".into(),text:"first\u{0}message".into(),truncated:false},
            ExcerptMessage {id:"duplicate".into(),kind:"assistant".into(),text:"原始".into(),truncated:true},
        ],
    });
    record
}

fn example_record(runner: RunnerId) -> Record {
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::open(&dir.path().join("seed.db"), SERVER, runner).unwrap();
    example(&journal, runner)
}

fn legacy(path:&Path,record:&Record,unknown:bool)->serde_json::Value {
    let mut raw=serde_json::to_value(record).unwrap();
    if unknown {raw["excerpt"]["messages"][1]["future_native"]=json!({"retain":true});}
    legacy_journal(path,16,SERVER,record,&raw).unwrap();
    raw
}

#[test]
fn migration_retains_order_duplicates_empty_shapes_and_full_range_scalars() {
    for empty in [false,true] {
        let temp=tempfile::tempdir().unwrap();
        let path=temp.path().join("journal");
        let runner=RunnerId::new();
        let mut record=example_record(runner);
        if empty {
            let excerpt=record.excerpt.as_mut().unwrap();
            excerpt.messages.clear();
            excerpt.session_title=None;
            excerpt.activity=None;
        }
        legacy(&path,&record,false);
        let journal=Journal::open(&path,SERVER,runner).unwrap();
        assert_eq!(journal.record(record.command.id).unwrap().unwrap().excerpt,record.excerpt);
        let nodes:i64=journal.db.query_row("SELECT count(*) FROM sqlite_master WHERE name='command_nodes'",[],|r|r.get(0)).unwrap();
        assert_eq!(nodes,0);
        let messages:u32=journal.db.query_row("SELECT count(*) FROM session_observation_messages WHERE command_id=?1",
            [record.command.id.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(messages as usize,record.excerpt.as_ref().unwrap().messages.len());
        journal.save(&journal.record(record.command.id).unwrap().unwrap()).unwrap();
        drop(journal);
        let journal=Journal::open(&path,SERVER,runner).unwrap();
        assert_eq!(journal.record(record.command.id).unwrap().unwrap().excerpt,record.excerpt);
    }
}

#[test]
fn unknown_message_attributes_roll_back_schema_version_and_original_tree() {
    let temp=tempfile::tempdir().unwrap();
    let path=temp.path().join("journal");
    let runner=RunnerId::new();
    let record=example_record(runner);
    legacy(&path,&record,true);
    let baseline={
        let db=Connection::open(&path).unwrap();
        (storage::load_record_value(&db,&record.command.id.to_string()).unwrap().unwrap(),typed_domain_rows(&db))
    };
    assert!(Journal::open(&path,SERVER,runner).is_err());
    let db=Connection::open(path).unwrap();
    assert_eq!(db.query_row("PRAGMA user_version",[],|r|r.get::<_,u32>(0)).unwrap(),16);
    assert_eq!(storage::load_record_value(&db,&record.command.id.to_string()).unwrap().unwrap(),baseline.0);
    assert_eq!(typed_domain_rows(&db),baseline.1);
    assert_eq!(db.query_row("SELECT count(*) FROM sqlite_master WHERE name='session_observations'",[],
        |r|r.get::<_,u32>(0)).unwrap(),0);
}

#[test]
fn stale_revisions_and_partial_message_writes_cannot_replace_a_committed_observation() {
    let temp=tempfile::tempdir().unwrap();
    let path=temp.path().join("journal");
    let runner=RunnerId::new();
    let journal=Journal::open(&path,SERVER,runner).unwrap();
    let mut original=example(&journal,runner);
    original.excerpt.as_mut().unwrap().revision=Revision(1);
    journal.save(&original).unwrap();
    for mode in ["missing","same_revision","older","session"] {
        let mut changed=original.clone();
        match mode {
            "missing"=>changed.excerpt=None,
            "same_revision"=>changed.excerpt.as_mut().unwrap().messages.reverse(),
            "older"=>changed.excerpt.as_mut().unwrap().revision=Revision(0),
            _=>changed.excerpt.as_mut().unwrap().session_id="different".into(),
        }
        assert!(journal.save(&changed).is_err(),"{mode}");
    }
    let mut changed=original.clone();
    changed.excerpt.as_mut().unwrap().revision=Revision(2);
    changed.excerpt.as_mut().unwrap().messages.reverse();
    journal.db.execute_batch("CREATE TEMP TRIGGER fail_message BEFORE INSERT ON session_observation_messages
        WHEN NEW.position=1 BEGIN SELECT RAISE(ABORT,'injected message failure'); END").unwrap();
    assert!(journal.save(&changed).is_err());
    assert_eq!(journal.record(original.command.id).unwrap().unwrap().excerpt,original.excerpt);
    journal.db.execute_batch("DROP TRIGGER fail_message").unwrap();
    journal.save(&changed).unwrap();
    drop(journal);
    let journal=Journal::open(&path,SERVER,runner).unwrap();
    assert_eq!(journal.record(original.command.id).unwrap().unwrap().excerpt,changed.excerpt);
}
