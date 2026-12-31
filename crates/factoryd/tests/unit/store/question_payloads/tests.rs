use super::*;
use serde_json::json;

#[test]
fn selected_questions_use_fixed_query_count_and_indexed_bounded_rows() {
    let dir = tempfile::tempdir().unwrap();
    let db = Connection::open_test(&dir.path().join("question-page")).unwrap();
    db.execute_batch(
        "CREATE TABLE questions(id text COLLATE \"C\" PRIMARY KEY,
        external_id text NOT NULL DEFAULT 'form',session_id text NOT NULL DEFAULT 'session')",
    )
    .unwrap();
    db.execute_batch(include_str!(
        "../../../../postgres/076_question_payloads.sql"
    ))
    .unwrap();
    db.execute_batch("INSERT INTO questions(id) SELECT 'q_'||lpad(i::text,6,'0') FROM generate_series(1,10000) i;
        INSERT INTO question_native(question_id,title,fields_present)
            SELECT id,convert_to(repeat('Frage ',10),'UTF8'),true FROM questions;
        INSERT INTO question_form_fields(question_id,field_position,field_key,field_type,title)
            SELECT id,0,convert_to('response','UTF8'),convert_to('string','UTF8'),
                convert_to(repeat('Text ',10),'UTF8') FROM questions;
        ANALYZE questions; ANALYZE question_native; ANALYZE question_form_fields;").unwrap();
    for size in [1, 32] {
        let ids = (1..=size).map(|i| format!("q_{i:06}")).collect::<Vec<_>>();
        for attempt in 0..3 {
            let before = db.test_statement_counts();
            let start = std::time::Instant::now();
            let values = load(&db, ids.clone()).unwrap();
            let elapsed = start.elapsed();
            let after = db.test_statement_counts();
            assert_eq!((after.0 - before.0, after.1 - before.1), (11, 11));
            assert_eq!(values.len(), size);
            assert!(values.keys().all(|id| ids.contains(id)));
            let bytes = serde_json::to_vec(&values).unwrap().len();
            assert!(bytes <= 200_000, "selected question page: {bytes} bytes");
            eprintln!("native_question_page size={size} attempt={attempt} bytes={bytes} query_calls=11 explicit_prepares=11 elapsed_us={}",elapsed.as_micros());
        }
    }
    let ids = (1..=32).map(|i| format!("q_{i:06}")).collect::<Vec<_>>();
    let plan = db
        .prepare(
            "EXPLAIN (ANALYZE,BUFFERS,FORMAT TEXT)
        SELECT n.question_id,n.title FROM question_native n JOIN questions q ON q.id=n.question_id
        WHERE n.question_id=ANY($1::text[]) AND q.id=ANY($1::text[]) ORDER BY n.question_id",
        )
        .unwrap()
        .query_map(params![ids], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<pg::Result<Vec<_>>>()
        .unwrap()
        .join("\n");
    assert!(
        plan.contains("Index") && plan.contains("question_native_pkey"),
        "{plan}"
    );
    assert!(!plan.contains("Seq Scan"), "{plan}");
    eprintln!("{plan}");
}

#[test]
fn typed_questions_preserve_all_collections_scalars_and_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Connection::open_test(&dir.path().join("native-questions")).unwrap();
    db.execute_batch(
        "CREATE TABLE questions(id text COLLATE \"C\" PRIMARY KEY,
        external_id text NOT NULL DEFAULT 'form',session_id text NOT NULL DEFAULT 'session')",
    )
    .unwrap();
    db.execute_batch(include_str!(
        "../../../../postgres/076_question_payloads.sql"
    ))
    .unwrap();
    let id = QuestionId::new();
    db.execute("INSERT INTO questions(id) VALUES($1)", [id.to_string()])
        .unwrap();
    let original = json!({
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
        let tx = db.transaction().unwrap();
        save(&tx, id, &original, "form", "session").unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(
        load(&db, vec![id.to_string()]).unwrap()[&id.to_string()],
        original
    );
    {
        let reopened = Connection::open_test(&dir.path().join("native-questions")).unwrap();
        let restored = load(&reopened, vec![id.to_string()])
            .unwrap()
            .remove(&id.to_string())
            .unwrap();
        assert_eq!(restored.to_string(), original.to_string());
        for pointer in [
            "/fields/3/default",
            "/fields/3/minimum",
            "/fields/3/when/0/value",
            "/state/answer/negative_zero",
        ] {
            assert_eq!(
                restored
                    .pointer(pointer)
                    .unwrap()
                    .as_f64()
                    .unwrap()
                    .to_bits(),
                (-0.0f64).to_bits(),
                "{pointer}"
            );
        }
    }
    {
        let tx = db.transaction().unwrap();
        let mut foreign = original.clone();
        foreign["id"] = json!("foreign");
        assert!(save(&tx, id, &foreign, "form", "session").is_err());
        tx.commit().unwrap();
    }
    assert_eq!(
        load(&db, vec![id.to_string()]).unwrap()[&id.to_string()],
        original
    );
    db.execute_batch("ALTER TABLE question_form_options ADD CONSTRAINT injected_failure CHECK(option_position<0) NOT VALID").unwrap();
    {
        let tx = db.transaction().unwrap();
        assert!(save(&tx, id, &original, "form", "session").is_err());
    }
    assert_eq!(
        load(&db, vec![id.to_string()]).unwrap()[&id.to_string()],
        original
    );
    for empty in [
        json!({}),
        json!({"fields":[],"questions":[],"resources":[],"save":[],"metadata":{}}),
        json!({"state":{"status":"pending"}}),
        json!({"state":{"status":"answered","answer":{}}}),
        json!({"state":{"status":"cancelled","message":""}}),
    ] {
        let tx = db.transaction().unwrap();
        save(&tx, id, &empty, "form", "session").unwrap();
        tx.commit().unwrap();
        assert_eq!(
            load(&db, vec![id.to_string()]).unwrap()[&id.to_string()],
            empty
        );
    }
}
