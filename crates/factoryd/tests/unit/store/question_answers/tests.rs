use super::*;
use serde_json::json;

#[test]
fn stateless_yolo720_typed_answer_storage_keeps_original_utf8() {
    let fixture:serde_json::Value=serde_json::from_str(include_str!(
        "../../../../../../shared/question-answer-utf8.json")).unwrap();
    let question:Question=serde_json::from_value(fixture["question"].clone()).unwrap();
    let option=question.external.payload["fields"][0]["options"][0]["value"].clone();
    for original in [json!({"q0":option}),question.answer.clone().unwrap()] {
        let typed=parse(Some(&original)).unwrap().unwrap();
        assert_eq!(serde_json::to_value(&typed).unwrap(),original);
        let NativeFormValue::Text(value)=&typed["q0"] else {panic!("Expected text answer");};
        // save writes value.as_bytes() via PostgreSQL decode(...,'hex');
        // load calls text on the returned bytes. No locale conversion.
        let bytes=value.as_bytes().to_vec();
        assert_eq!(hex(&bytes),hex(original["q0"].as_str().unwrap().as_bytes()));
        assert_eq!(text(bytes).unwrap(),original["q0"].as_str().unwrap());
    }
    assert_eq!(question.answer.unwrap()["q0"],"Standardlizenz bestÃ¤tigen");
}

#[test]
fn migration_preserves_values_and_rolls_back_unsupported_originals() {
    let dir=tempfile::tempdir().unwrap();
    let mut db=Connection::open_test(&dir.path().join("answers")).unwrap();
    db.execute_batch("CREATE TABLE questions(id text COLLATE \"C\" PRIMARY KEY,
        clarification_answer text,answer_decision text)").unwrap();
    let legacy=include_str!("../../../../postgres/071_relational_structured_values.sql");
    let ddl=legacy.split("CREATE TABLE question_answer_nodes").nth(1).unwrap()
        .split_once(';').unwrap().0;
    db.execute_batch(&format!("CREATE TABLE question_answer_nodes{ddl}")).unwrap();
    let id=QuestionId::new();
    db.execute("INSERT INTO questions(id) VALUES($1)",[id.to_string()]).unwrap();
    db.execute("INSERT INTO question_answer_nodes(question_id,node_id,value_kind)
        VALUES($1,0,'null')",[id.to_string()]).unwrap();
    {
        let tx=db.transaction().unwrap();
        assert!(migrate(&tx).unwrap_err().to_string().contains("typed adapter"));
    }
    let kind:String=db.query_row("SELECT value_kind FROM question_answer_nodes",[],
        |r|r.get(0)).unwrap();
    assert_eq!(kind,"null");
    db.execute_batch("UPDATE question_answer_nodes SET value_kind='object'").unwrap();
    db.execute("INSERT INTO question_answer_nodes(question_id,node_id,parent_id,key_utf8,value_kind,text_utf8)
        VALUES($1,1,0,$2,'text',$3)",
        params![id.to_string(),b"text".as_slice(),"原始\u{0}".as_bytes()]).unwrap();
    db.execute("INSERT INTO question_answer_nodes(question_id,node_id,parent_id,key_utf8,value_kind,uint_value)
        VALUES($1,2,0,$2,'uint',18446744073709551615)",
        params![id.to_string(),b"max".as_slice()]).unwrap();
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    tx.commit().unwrap();
    assert_eq!(serde_json::to_value(&load(&db,vec![id.to_string()]).unwrap()[&id.to_string()]).unwrap(),
        json!({"text":"原始\u{0}","max":u64::MAX}));
    let raw=json!({"nul\u{0}":"原始\u{0}","max":u64::MAX,"min":i64::MIN,
        "real":-0.125,"negative_zero":-0.0,"boolean":false,"empty":[],
        "choices":["b","a","b","\u{0}"]});
    let answer=parse(Some(&raw)).unwrap();
    {
        let tx=db.transaction().unwrap();
        save(&tx,id,answer.as_ref()).unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(serde_json::to_value(&load(&db,vec![id.to_string()]).unwrap()[&id.to_string()]).unwrap(),raw);
    {
        let reopened=Connection::open_test(&dir.path().join("answers")).unwrap();
        let restored=serde_json::to_value(&load(&reopened,vec![id.to_string()]).unwrap()[&id.to_string()]).unwrap();
        assert_eq!(restored["negative_zero"].as_f64().unwrap().to_bits(),(-0.0f64).to_bits());
        assert_eq!(restored.to_string(),raw.to_string());
    }
    db.execute_batch("ALTER TABLE question_answer_selections ADD CONSTRAINT injected_failure
        CHECK(position<0) NOT VALID").unwrap();
    {
        let tx=db.transaction().unwrap();
        assert!(save(&tx,id,answer.as_ref()).is_err());
    }
    assert_eq!(serde_json::to_value(&load(&db,vec![id.to_string()]).unwrap()[&id.to_string()]).unwrap(),raw);
    {
        let tx=db.transaction().unwrap();
        save(&tx,id,None).unwrap();
        tx.commit().unwrap();
    }
    assert!(!load(&db,vec![id.to_string()]).unwrap().contains_key(&id.to_string()));
    {
        let tx=db.transaction().unwrap();
        save(&tx,id,Some(&BTreeMap::new())).unwrap();
        tx.commit().unwrap();
    }
    assert!(load(&db,vec![id.to_string()]).unwrap()[&id.to_string()].is_empty());
}
