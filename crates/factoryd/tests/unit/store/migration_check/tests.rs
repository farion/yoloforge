use super::*;
use serde_json::json;

#[test]
fn migration_preflight_is_read_only_bounded_complete_and_redacts_values() {
    let mut db=Connection::open_test(":memory:").unwrap();
    let (_,command)=super::super::migration_fixture::legacy_project_command(&mut db,72,None);
    super::super::migration_fixture::archive_message(&mut db,command.id,&json!({
        "id":"original","type":"DO_NOT_LOG_SECRET_VALUE",
        "model":{"providerID":"provider","id":"model"}}));
    {
        let tx=db.transaction().unwrap();
        for sequence in 0..35u64 {
            let kind=if sequence<25 {format!("unknown.preflight_{sequence}")}else{"discussion.state".into()};
            tx.execute("INSERT INTO events(sequence,kind,aggregate_id,created_unix_ms,has_attachment)
                VALUES($1,$2,'test-owner',1,false)",params![sequence,kind]).unwrap();
            let rows=flatten_value(&serde_json::Value::Null).into_iter()
                .map(|n|(sequence.to_string(),n)).collect::<Vec<_>>();
            structured_storage::insert_nodes_batch(&tx,"event_nodes","sequence","bigint",&rows).unwrap();
        }
        let id=QuestionId::new().to_string();
        tx.execute("INSERT INTO questions(id,command_id,kind,external_id,session_id,revision,state,has_attachment,orchestration_note)
            VALUES($1,$2,'form','native-id','session',1,'pending',false,'')",params![id,command.id.to_string()]).unwrap();
        let payload=json!({"id":"wrong-native-id","sessionID":"session","fields":[]});
        let rows=flatten_value(&payload).into_iter().map(|n|(id.clone(),n)).collect::<Vec<_>>();
        structured_storage::insert_nodes_batch(&tx,"question_payload_nodes","question_id","text",&rows).unwrap();
        for i in 0..17 {
            let id=format!("request-{i:02}");
            tx.execute("INSERT INTO requests(id,fingerprint,has_attachment) VALUES($1,'original',false)",[&id]).unwrap();
            let rows=flatten_value(&json!(true)).into_iter().map(|n|(id.clone(),n)).collect::<Vec<_>>();
            structured_storage::insert_nodes_batch(&tx,"request_nodes","request_id","text",&rows).unwrap();
        }
        tx.commit().unwrap();
    }
    let before:u64=db.query_row("SELECT count(*) FROM pg_class WHERE relnamespace=current_schema()::regnamespace",
        [],|r|r.get(0)).unwrap();
    let report=check_connection(&mut db).unwrap();
    assert_eq!(report.checked_records,54);
    assert_eq!(report.failed_records,27);
    assert_eq!(report.max_page,16);
    assert_eq!(report.pages,7);
    assert_eq!(report.diagnostics.len(),20);
    assert!(!report.to_string().contains("DO_NOT_LOG_SECRET_VALUE"));
    assert!(report.to_string().contains("message.type"));
    assert!(report.to_string().contains("questions/"));
    assert_eq!(db.query_row("SELECT version FROM factory_schema",[],|r|r.get::<_,u32>(0)).unwrap(),72);
    assert_eq!(db.query_row("SELECT count(*) FROM pg_class WHERE relnamespace=current_schema()::regnamespace",
        [],|r|r.get::<_,u64>(0)).unwrap(),before);
    assert_eq!(db.query_row("SELECT count(*) FROM events",[],|r|r.get::<_,u64>(0)).unwrap(),35);
    // Same full result on retry; no cursor/state is persisted.
    let again=check_connection(&mut db).unwrap();
    assert_eq!(again.checked_records,report.checked_records);
    assert_eq!(again.failed_records,report.failed_records);
    db.execute_batch("UPDATE factory_schema SET version=78").unwrap();
    let error=check_connection(&mut db).unwrap_err().to_string();
    assert!(error.contains("schema 78") && error.contains("72..76"),"{error}");
}
