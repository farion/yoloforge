use super::*;
use serde_json::json;

#[test]
fn selected_questions_use_fixed_query_count_and_indexed_bounded_rows() {
    let dir=tempfile::tempdir().unwrap();
    let db=Connection::open_test(&dir.path().join("question-page")).unwrap();
    db.execute_batch("CREATE TABLE questions(id text COLLATE \"C\" PRIMARY KEY,
        external_id text NOT NULL DEFAULT 'form',session_id text NOT NULL DEFAULT 'session')").unwrap();
    db.execute_batch(include_str!("../../../../postgres/076_question_payloads.sql")).unwrap();
    db.execute_batch("INSERT INTO questions(id) SELECT 'q_'||lpad(i::text,6,'0') FROM generate_series(1,10000) i;
        INSERT INTO question_native(question_id,title,fields_present)
            SELECT id,convert_to(repeat('Frage ',10),'UTF8'),true FROM questions;
        INSERT INTO question_form_fields(question_id,field_position,field_key,field_type,title)
            SELECT id,0,convert_to('response','UTF8'),convert_to('string','UTF8'),
                convert_to(repeat('Text ',10),'UTF8') FROM questions;
        ANALYZE questions; ANALYZE question_native; ANALYZE question_form_fields;").unwrap();
    for size in [1,32] {
        let ids=(1..=size).map(|i|format!("q_{i:06}")).collect::<Vec<_>>();
        for attempt in 0..3 {
            let before=db.test_statement_counts();
            let start=std::time::Instant::now();
            let values=load(&db,ids.clone()).unwrap();
            let elapsed=start.elapsed();
            let after=db.test_statement_counts();
            assert_eq!((after.0-before.0,after.1-before.1),(11,11));
            assert_eq!(values.len(),size);
            assert!(values.keys().all(|id|ids.contains(id)));
            let bytes=serde_json::to_vec(&values).unwrap().len();
            assert!(bytes<=200_000,"selected question page: {bytes} bytes");
            eprintln!("native_question_page size={size} attempt={attempt} bytes={bytes} query_calls=11 explicit_prepares=11 elapsed_us={}",elapsed.as_micros());
        }
    }
    let ids=(1..=32).map(|i|format!("q_{i:06}")).collect::<Vec<_>>();
    let plan=db.prepare("EXPLAIN (ANALYZE,BUFFERS,FORMAT TEXT)
        SELECT n.question_id,n.title FROM question_native n JOIN questions q ON q.id=n.question_id
        WHERE n.question_id=ANY($1::text[]) AND q.id=ANY($1::text[]) ORDER BY n.question_id").unwrap()
        .query_map(params![ids],|r|r.get::<_,String>(0)).unwrap()
        .collect::<pg::Result<Vec<_>>>().unwrap().join("\n");
    assert!(plan.contains("Index") && plan.contains("question_native_pkey"),"{plan}");
    assert!(!plan.contains("Seq Scan"),"{plan}");
    eprintln!("{plan}");
}

#[test]
fn migration_retains_unsupported_originals_and_drops_only_verified_payloads() {
    let dir=tempfile::tempdir().unwrap();
    let mut db=Connection::open_test(&dir.path().join("question-migration")).unwrap();
    db.execute_batch("CREATE TABLE questions(id text COLLATE \"C\" PRIMARY KEY,
        external_id text NOT NULL DEFAULT 'form',session_id text NOT NULL DEFAULT 'session',
        title text,description text,first_field_title text,first_header text,first_question text,
        clarification_ticket_id text,clarification_source_command text,clarification_stage text,
        permission_action text,direct_intent_title text,direct_intent_prompt text,
        direct_intent_enqueue boolean,has_attachment boolean)").unwrap();
    let ddl=include_str!("../../../../postgres/071_relational_structured_values.sql");
    let table=ddl.split("CREATE TABLE question_payload_nodes").nth(1).unwrap()
        .split_once(';').unwrap().0;
    db.execute_batch(&format!("CREATE TABLE question_payload_nodes{table}")).unwrap();
    let id=QuestionId::new().to_string();
    db.execute("INSERT INTO questions(id) VALUES($1)",[&id]).unwrap();
    db.execute("INSERT INTO question_payload_nodes(question_id,node_id,value_kind) VALUES($1,0,'object')",[&id]).unwrap();
    db.execute("INSERT INTO question_payload_nodes(question_id,node_id,parent_id,key_utf8,value_kind,text_utf8)
        VALUES($1,1,0,$2,'text',$3)",params![id,b"title".as_slice(),"original\0\\000原始".as_bytes()]).unwrap();
    db.execute("INSERT INTO question_payload_nodes(question_id,node_id,parent_id,key_utf8,value_kind)
        VALUES($1,2,0,$2,'object')",params![id,b"unsupported_future".as_slice()]).unwrap();
    {
        let tx=db.transaction().unwrap();
        let error=migrate(&tx).unwrap_err().to_string();
        assert!(error.contains(&id) && error.contains("unsupported_future"),"{error}");
    }
    let count:u64=db.query_row("SELECT count(*) FROM question_payload_nodes",[],|r|r.get(0)).unwrap();
    assert_eq!(count,3);
    db.execute_batch("DELETE FROM question_payload_nodes WHERE node_id=2").unwrap();
    db.execute("INSERT INTO question_payload_nodes(question_id,node_id,parent_id,key_utf8,value_kind,text_utf8)
        VALUES($1,2,0,$2,'text',$3)",params![id,b"id".as_slice(),b"foreign-question".as_slice()]).unwrap();
    {
        let tx=db.transaction().unwrap();
        let error=migrate(&tx).unwrap_err().to_string();
        assert!(error.contains(&id) && error.contains("conflicts"),"{error}");
    }
    db.execute_batch("DELETE FROM question_payload_nodes WHERE node_id=2").unwrap();
    db.execute("INSERT INTO question_payload_nodes(question_id,node_id,parent_id,key_utf8,value_kind,text_utf8)
        VALUES($1,2,0,convert_to('metadata','UTF8'),'object',NULL),
              ($1,3,2,convert_to('kind','UTF8'),'text',$2),
              ($1,4,2,convert_to('tool','UTF8'),'object',NULL),
              ($1,5,4,convert_to('id','UTF8'),'text',$3),
              ($1,6,4,convert_to('messageID','UTF8'),'text',$4)",
        params![id,b"native\0kind".as_slice(),b"call\0id".as_slice(),b"".as_slice()]).unwrap();
    {
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(load(&db,vec![id.clone()]).unwrap()[&id],json!({"title":"original\0\\000原始",
        "metadata":{"kind":"native\0kind","tool":{"id":"call\0id","messageID":""}}}));
    let displayed:String=db.query_row("SELECT factory_native_text(title) FROM question_native WHERE question_id=$1",
        [&id],|r|r.get(0)).unwrap();
    assert_eq!(displayed,"original\\000原始");
    let old_table:Option<String>=db.query_row("SELECT to_regclass('question_payload_nodes')::text",[],|r|r.get(0)).unwrap();
    assert!(old_table.is_none());
}

#[test]
fn typed_questions_preserve_all_collections_scalars_and_rollback() {
    let dir=tempfile::tempdir().unwrap();
    let mut db=Connection::open_test(&dir.path().join("native-questions")).unwrap();
    db.execute_batch("CREATE TABLE questions(id text COLLATE \"C\" PRIMARY KEY,
        external_id text NOT NULL DEFAULT 'form',session_id text NOT NULL DEFAULT 'session')").unwrap();
    db.execute_batch(include_str!("../../../../postgres/076_question_payloads.sql")).unwrap();
    let id=QuestionId::new();
    db.execute("INSERT INTO questions(id) VALUES($1)",[id.to_string()]).unwrap();
    let original=json!({
        "id":"form","sessionID":"session","title":"原始\0","description":"",
        "fields":[
            {"key":"t\0","type":"string","title":"","description":"desc","required":false,
             "hidden":false,"when":[{"key":"b","op":"eq","value":false},{"key":"b","op":"neq","value":"x\0"}],
             "format":"email","minLength":0,"maxLength":u64::MAX,"pattern":"a.*","placeholder":"enter",
             "default":"x\0","options":[{"value":"a\0","label":"","description":""},{"value":"a\0"}],"custom":true},
            {"key":"n","type":"integer","minimum":i64::MIN,"maximum":u64::MAX,"default":u64::MAX},
            {"key":"f","type":"number","minimum":"-Infinity","maximum":"Infinity","default":-0.125},
            {"key":"zero","type":"number","minimum":-0.0,"maximum":0.0,"default":-0.0,
             "when":[{"key":"zero","op":"eq","value":-0.0}]},
            {"key":"b","type":"boolean","default":false},
            {"key":"m","type":"multiselect","default":["b","a","b","\0"],"options":[],
             "when":[],"minItems":0,"maxItems":u64::MAX},
            {"key":"e","type":"external","url":"https://example.invalid"}
        ],
        "questions":[{"header":"旧\0","question":"","multiple":false,"custom":true,
            "options":[{"label":"A","description":""},{"label":"A"}]},{"options":[]}],
        "state":{"status":"answered","answer":{"text":"\0","max":u64::MAX,"negative":i64::MIN,
            "boolean":false,"choices":["b","a","b"],"empty":[],"negative_zero":-0.0}},
        "metadata":{"kind":"question\0native","tool":{"id":"call\0","messageID":""},
            "factory_handoff":{},"direct_intent":{"title":"a","prompt":"b","enqueue":false}},
        "action":"execute","resources":["b","\0","b"],"save":[],
        "source":{"type":"tool","id":"call","messageID":"msg"},"message":"\0",
        "ticket_id":"ticket","source_command_id":"command","stage":"review"
    });
    {
        let tx=db.transaction().unwrap();
        save(&tx,id,&original,"form","session").unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(load(&db,vec![id.to_string()]).unwrap()[&id.to_string()],original);
    {
        let reopened=Connection::open_test(&dir.path().join("native-questions")).unwrap();
        let restored=load(&reopened,vec![id.to_string()]).unwrap().remove(&id.to_string()).unwrap();
        assert_eq!(restored.to_string(),original.to_string());
        for pointer in ["/fields/3/default","/fields/3/minimum","/fields/3/when/0/value","/state/answer/negative_zero"] {
            assert_eq!(restored.pointer(pointer).unwrap().as_f64().unwrap().to_bits(),(-0.0f64).to_bits(),"{pointer}");
        }
    }
    {
        let tx=db.transaction().unwrap();
        let mut foreign=original.clone();
        foreign["id"]=json!("foreign");
        assert!(save(&tx,id,&foreign,"form","session").is_err());
        tx.commit().unwrap();
    }
    assert_eq!(load(&db,vec![id.to_string()]).unwrap()[&id.to_string()],original);
    db.execute_batch("ALTER TABLE question_form_options ADD CONSTRAINT injected_failure CHECK(option_position<0) NOT VALID").unwrap();
    {
        let tx=db.transaction().unwrap();
        assert!(save(&tx,id,&original,"form","session").is_err());
    }
    assert_eq!(load(&db,vec![id.to_string()]).unwrap()[&id.to_string()],original);
    for empty in [json!({}),json!({"fields":[],"questions":[],"resources":[],"save":[],"metadata":{}}),
        json!({"state":{"status":"pending"}}),json!({"state":{"status":"answered","answer":{}}}),
        json!({"state":{"status":"cancelled","message":""}})] {
        let tx=db.transaction().unwrap();
        save(&tx,id,&empty,"form","session").unwrap();
        tx.commit().unwrap();
        assert_eq!(load(&db,vec![id.to_string()]).unwrap()[&id.to_string()],empty);
    }
}
