use super::*;
use serde_json::json;

#[test]
fn stateless_usage_headers_cover_the_numeric_slots_written_for_native_floats() {
    let columns=TABLES.iter().find(|table|table.name=="archive_native").unwrap().columns;
    for (name,value) in [("tokens_input",json!(2400.0)),("tokens_output",json!(600.0)),
        ("tokens_reasoning",json!(0.0)),("tokens_cache_read",json!(0.0)),("tokens_cache_write",json!(0.0))] {
        let column=columns.iter().find(|column|column.name==name).unwrap();
        let slots=encode(column,Some(&value));
        assert_eq!(slots[0].as_deref(),Some("2"));
        assert!(slots[1].is_none()&&slots[2].is_none());
        assert!(slots[3].is_some(),"integral JSON floats are stored in the real slot");
        let sql=super::super::archive_header_query("SELECT tokens_input FROM archive_messages a");
        assert!(sql.contains(&format!("n.{name}_real=trunc(n.{name}_real)")));
        assert!(sql.contains(&format!("THEN trunc(n.{name}_real::numeric,0) END")));
    }
}

#[test]
fn generic_upgrade_removes_adapter_relations_and_preserves_original_tool_data() {
    let mut db=legacy_database();
    let tx=db.transaction().unwrap();
    tx.execute_batch(include_str!("../../../postgres/archive_native_legacy.sql")).unwrap();
    let sequence:u64=tx.query_row("INSERT INTO archive_messages(command_id,message_id,fingerprint,
        sample_revision,captured_unix_ms,estimated_bytes)
        VALUES('original','old','old',1,1,100) RETURNING sequence",[],|row|row.get(0)).unwrap();
    tx.execute("INSERT INTO archive_native(sequence,native_id_present,content_state)
        VALUES($1,true,2)",[sequence]).unwrap();
    tx.execute("INSERT INTO archive_native_content(sequence,position_0,type_state,type_utf8,name_state,
        name_utf8,state_state,state_input_state,state_input_mode_state,state_input_mode_utf8)
        VALUES($1,0,2,convert_to('tool','UTF8'),2,convert_to('any_remote_tool','UTF8'),
            2,2,2,convert_to('original-mode','UTF8'))",[sequence]).unwrap();
    remove_legacy_tool_storage(&tx).unwrap();
    remove_legacy_tool_storage(&tx).unwrap();
    let expected=json!({"id":"old","content":[{"type":"tool","name":"any_remote_tool",
        "state":{"input":{"mode":"original-mode"}}}]});
    assert!(native_value_exact_eq(&load(&tx,&[sequence]).unwrap()[&sequence],&expected));
    let obsolete:u64=tx.query_row("SELECT COUNT(*) FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name IN ('archive_native_content','archive_native_parts')
            AND (column_name LIKE 'state_%' OR column_name LIKE 'input_%')",
        [],|row|row.get(0)).unwrap();
    assert_eq!(obsolete,0);
    let obsolete:u64=tx.query_row("SELECT COUNT(*) FROM information_schema.tables
        WHERE table_schema=current_schema() AND (table_name LIKE 'archive_native_content_state_%'
            OR table_name LIKE 'archive_native_parts_state_%')",[],|row|row.get(0)).unwrap();
    assert_eq!(obsolete,0);
    tx.commit().unwrap();
}

#[test]
fn arbitrary_mcp_payloads_persist_once_and_keep_file_access_and_updates() {
    let mut db=legacy_database();
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    let command=CommandId::new();
    let mut message=json!({"id":"msg_unregistered","type":"assistant","content":[{
        "type":"tool","name":"mcp_brand_new_server_and_method",
        "state":{"status":"completed","input":{"new":{"values":[null,{},[],true,u64::MAX,i64::MIN,-0.0,0.0]}},
            "metadata":{"arbitrary":{"provider":["new",null]}},
            "content":[{"type":"resource","uri":"file:///mcp-result","mime":"text/plain",
                "unknown":{"new":true}}],
            "structuredContent":{"media":[{"mime":"image/png","data":"AA=="}]}}
    }]});
    let seq=super::super::insert_archive_message(&tx,command,"msg_unregistered","initial",1,1,&message,1000).unwrap();
    assert!(native_value_exact_eq(&load(&tx,&[seq]).unwrap()[&seq],&message));
    let count:u64=tx.query_row("SELECT COUNT(*) FROM archive_native_content_tool_payload WHERE sequence=$1",
        [seq],|r|r.get(0)).unwrap();
    assert!(count>20);
    let legacy_columns:u64=tx.query_row("SELECT COUNT(*) FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name='archive_native_content'
            AND (column_name LIKE 'state_%' OR column_name LIKE 'input_%')",
        [],|r|r.get(0)).unwrap();
    assert_eq!(legacy_columns,0,"obsolete tool-specific columns must not exist in new schemas");
    let found:bool=tx.query_row(&super::super::archive_file_reference_query(),
        params![seq,b"file:///mcp-result".to_vec()],|r|r.get(0)).unwrap();
    assert!(found);
    let inline:bool=tx.query_row(&super::super::archive_header_query(
        "SELECT has_inline_attachment FROM archive_messages WHERE sequence=$1"),[seq],|r|r.get(0)).unwrap();
    assert!(inline,"inline MIME/data siblings in open tool payloads must remain purgeable");
    message["content"][0]["state"]["new_future_option"]=json!({"not_in_any_schema":[1,2,3]});
    super::super::update_archive_message(&tx,seq,"updated",&message,1100).unwrap();
    assert!(native_value_exact_eq(&load(&tx,&[seq]).unwrap()[&seq],&message));
    tx.commit().unwrap();
}

fn legacy_database()->Connection {
    legacy_database_at(std::path::Path::new(":memory:"))
}
fn legacy_database_at(path:&std::path::Path)->Connection {
    let db=Connection::open_test(path).unwrap();
    db.execute_batch("CREATE TABLE archive_messages(sequence bigserial PRIMARY KEY,
        command_id text NOT NULL,message_id text NOT NULL,fingerprint text NOT NULL,
        sample_revision bigint NOT NULL,captured_unix_ms bigint NOT NULL)").unwrap();
    let ddl=include_str!("../../../postgres/071_relational_structured_values.sql").replace("\r\n","\n");
    let ddl=ddl.split("ALTER TABLE archive_messages\n").nth(1).unwrap()
        .split("DROP INDEX IF EXISTS events_failed_command_activity").next().unwrap();
    db.execute_batch(&format!("ALTER TABLE archive_messages\n{ddl}")).unwrap();
    db
}
fn original(tx:&Transaction<'_>,value:&serde_json::Value)->u64 {
    let seq:u64=tx.query_row("INSERT INTO archive_messages(command_id,message_id,fingerprint,
        sample_revision,captured_unix_ms,estimated_bytes) VALUES('cmd_archive',$1,'old',1,1,$2) RETURNING sequence",
        params![value["id"].as_str().unwrap(),serde_json::to_vec(value).unwrap().len() as i32],|r|r.get(0)).unwrap();
    let nodes=super::super::flatten_value(value).into_iter().map(|n|(seq.to_string(),n)).collect::<Vec<_>>();
    super::super::insert_nodes_batch(tx,"archive_message_nodes","sequence","bigint",&nodes).unwrap();
    seq
}

#[test]
fn migration_preserves_official_variants_and_native_scalar_representations() {
    let mut db=legacy_database();
    let messages=vec![
        json!({"id":"msg_a","type":"assistant","time":{"created":-0.0,"completed":u64::MAX},
            "metadata":{"factory_command":"c","factory_images":"digest","factory_files":"digest"},
            "native":{},"model":{"id":"m\u{0}界","providerID":"p\u{0}","variant":""},
            "tokens":{"input":u64::MAX,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},
            "cost":1.0,"content":[{"type":"reasoning","text":"\u{0}界","native":{}},
                {"type":"tool","id":"t","name":"read","time":{"created":1.5},
                 "state":{"status":"streaming","input":"{\"filePath\":\"\u{0}界"}},
                {"type":"tool","id":"done","name":"read","state":{"status":"completed",
                 "input":{"paths":["b","a"],"offset":-1},"metadata":{},"content":[
                    {"type":"text","text":""},{"type":"file","uri":"file:///a","mime":"text/plain","name":null}]}}],
            "snapshot":{"start":"s","files":["b","a"]},"error":null}),
        json!({"id":"msg_b","type":"user","text":"","files":[{"data":"AA==","mime":"image/png",
            "source":{"type":"inline"},"mention":{"start":0,"end":2,"text":"x"}}],"agents":[],"skills":[]}),
        json!({"id":"msg_c","type":"location-switched","location":{"directory":"b"},
            "previous":{"location":{"directory":"a"},"projectID":"p"}}),
        json!({"id":"msg_d","type":"model-switched","model":{"id":"b","providerID":"p"},"previous":{}}),
        json!({"id":"msg_e","type":"agent-switched","agent":"new","previous":"old"}),
        json!({"id":"msg_f","type":"shell","command":"echo \u{0}界","exit":"NaN",
            "output":{"output":"text","cursor":u64::MAX,"size":0,"truncated":false}}),
        json!({"id":"msg_g","type":"compaction","status":"failed","error":{"type":"api","message":"bad",
            "status":429,"response":{"body":"{\"original\":true}"},"retryAfterMs":1000}}),
        json!({"id":"msg_h","type":"idle","outcome":"interrupted"}),
        json!({"id":"msg_i","type":"system","text":"rules","metadata":{"instruction":{"paths":["AGENTS.md"]}}}),
        json!({"id":"msg_j","type":"skill","skill":"s","name":"n","text":"t"}),
        json!({"id":"msg_k","type":"synthetic","text":"t","description":"","metadata":{
            "agent":"merger","plugin":{"values":[null,{},[],true,u64::MAX,i64::MIN,-0.0,"\0λ"]}}}),
        json!({"id":"msg_l","type":"assistant","tokens":-1,"cost":"unknown","content":[],"native":null}),
        json!({"id":"msg_m"}),
        serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"),
            "/../factory-core/tests/fixtures/native_archive_census.json"))).unwrap(),
    ];
    let tx=db.transaction().unwrap();
    let sequences=messages.iter().map(|v|original(&tx,v)).collect::<Vec<_>>();
    tx.commit().unwrap();
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    assert_eq!(load(&tx,&sequences).unwrap().into_values().collect::<Vec<_>>(),messages);
    let exists:bool=tx.query_row("SELECT to_regclass('archive_message_nodes') IS NOT NULL",[],|r|r.get(0)).unwrap();
    assert!(!exists);
    tx.commit().unwrap();
    let before=db.test_statement_counts();
    let restored=load(&db,&sequences).unwrap();
    let after=db.test_statement_counts();
    assert_eq!(restored.len(),messages.len());
    assert!(after.0-before.0<=TABLES.len() as u64,"at most one bounded SELECT per present domain relation, never per message");
    let many=after.0-before.0;
    load(&db,&sequences[..1]).unwrap();
    assert!(db.test_statement_counts().0-after.0<=many);
    assert_eq!(restored[&sequences[0]]["time"]["created"].as_f64().unwrap().to_bits(),(-0.0f64).to_bits());
}

#[test]
fn missing_adapter_rolls_back_migration_and_preserves_every_original() {
    let mut db=legacy_database();
    let tx=db.transaction().unwrap();
    let valid=json!({"id":"msg_ok","type":"user","text":"keep\u{0}界"});
    let unknown=json!({"id":"msg_unknown","type":"assistant","unregistered_envelope":{"retain":[1,2]}});
    let first=original(&tx,&valid);
    let second=original(&tx,&unknown);
    tx.commit().unwrap();
    {
        let tx=db.transaction().unwrap();
        let error=migrate(&tx).unwrap_err().to_string();
        assert!(error.contains("cmd_archive") && error.contains("msg_unknown")
            && error.contains("missing adapter") && error.contains("message.unregistered_envelope"),"{error}");
    }
    let exists:bool=db.query_row("SELECT to_regclass('archive_native') IS NOT NULL",[],|r|r.get(0)).unwrap();
    assert!(!exists,"DDL and partial migration must roll back together");
    assert_eq!(super::super::legacy_archive_messages_by_sequences(&db,&[first,second]).unwrap(),
        BTreeMap::from([(first,valid),(second,unknown)]));
}

#[test]
fn runtime_update_and_recovery_keep_absent_null_empty_and_order() {
    let mut db=legacy_database();
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    let command=CommandId::new();
    let first=json!({"id":"msg_runtime","text":"\u{0}界","content":[],"metadata":{}});
    let seq=super::super::insert_archive_message(&tx,command,"msg_runtime","a",1,1,&first,100).unwrap();
    let second=json!({"id":"msg_runtime","content":[{"type":"text","text":"second"},{"type":"text","text":"first"}],
        "metadata":null,"native":{},"files":[]});
    super::super::update_archive_message(&tx,seq,"b",&second,200).unwrap();
    tx.commit().unwrap();
    assert_eq!(load(&db,&[seq]).unwrap()[&seq],second);
    let tx=db.transaction().unwrap();
    let unknown=json!({"id":"msg_runtime","unregistered_envelope":"retain"});
    assert!(super::super::update_archive_message(&tx,seq,"bad",&unknown,1).is_err());
    drop(tx);
    assert_eq!(load(&db,&[seq]).unwrap()[&seq],second);
}

#[test]
fn authoritative_headers_file_reference_budget_and_attachment_purges() {
    let mut db=legacy_database();
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    let command=CommandId::new();
    let mut contents=vec![json!({"type":"tool","name":"read","state":{"status":"completed","input":{},
        "content":[{"type":"file","uri":"file:///nested","mime":"text/plain"}]}})];
    contents.extend((0..20).map(|i|json!({"type":"file","uri":format!("file:///{i}"),"mime":"text/plain"})));
    let mut message=json!({"id":"msg_refs","type":"assistant","content":contents,
        "__yoloforge_files_v1":[{"uri":"file:///only-copy","name":"copy","mime":"text/plain",
            "status":"captured","sha256":"old","data":"AA=="}],
        "files":[{"name":"secret","uri":"data:image/png;base64,AA==","mime":"image/png"}],
        "tokens":{"input":10,"output":20,"reasoning":0,"cache":{"read":0,"write":0}},
        "time":{"created":42,"completed":43},"model":{"providerID":"p\u{0}界","id":"m"},"cost":2.5});
    let seq=super::super::insert_archive_message(&tx,command,"msg_refs","x",1,1,&message,1000).unwrap();
    let references=archive_file_references(&message);
    for uri in std::iter::once("file:///nested".to_owned()).chain((0..20).map(|i|format!("file:///{i}")))
        .chain(["file:///only-copy".to_owned(),"data:image/png;base64,AA==".to_owned()]) {
        let found:bool=tx.query_row(&super::super::archive_file_reference_query(),
            params![seq,uri.as_bytes().to_vec()],|r|r.get(0)).unwrap();
        assert_eq!(found,references.iter().any(|(u,_,_)|u==&uri),"{uri}");
    }
    let sql=super::super::archive_header_query("SELECT message_type,created_ms,completed,tokens_present,
        tokens_input::text,cost_usd,provider_id,has_inline_attachment FROM archive_messages WHERE sequence=$1");
    let header=tx.query_row(&sql,[seq],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,
        r.get::<_,bool>(2)?,r.get::<_,bool>(3)?,r.get::<_,String>(4)?,r.get::<_,f64>(5)?,
        r.get::<_,Vec<u8>>(6)?,r.get::<_,bool>(7)?))).unwrap();
    assert_eq!(header,("assistant".into(),42,true,true,"10".into(),2.5,"p\u{0}界".as_bytes().to_vec(),true));
    assert!(redact_input_attachments(&mut message)>0);
    super::super::update_archive_message(&tx,seq,"purged",&message,900).unwrap();
    assert_eq!(load(&tx,&[seq]).unwrap()[&seq],message);
    let attachment:bool=tx.query_row(&super::super::archive_header_query(
        "SELECT has_inline_attachment FROM archive_messages WHERE sequence=$1"),[seq],|r|r.get(0)).unwrap();
    assert!(!attachment);
    tx.commit().unwrap();
}

#[test]
fn selected_native_pages_use_indexes_and_bounded_queries() {
    let mut db=legacy_database();
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    tx.execute_batch("CREATE INDEX archive_command ON archive_messages(command_id,sequence);
        INSERT INTO archive_messages(command_id,message_id,fingerprint,sample_revision,captured_unix_ms,estimated_bytes)
            SELECT 'command-page','msg_'||i,'fixture',1,1,2000 FROM generate_series(1,3000) i;
        INSERT INTO archive_native(sequence,native_id_present,type_state,type_utf8,text_state,text_utf8)
            SELECT sequence,true,2,convert_to('user','UTF8'),2,convert_to(repeat('界',500),'UTF8')
            FROM archive_messages;
        ANALYZE archive_messages; ANALYZE archive_native").unwrap();
    tx.commit().unwrap();
    let page_sql="SELECT sequence FROM archive_messages
        WHERE command_id=$1 AND sequence>$2 ORDER BY sequence LIMIT 16";
    let plan=db.prepare(&format!("EXPLAIN (ANALYZE,BUFFERS) {page_sql}")).unwrap()
        .query_map(params!["command-page",1000u64],|r|r.get::<_,String>(0)).unwrap()
        .collect::<pg::Result<Vec<_>>>().unwrap().join("\n");
    assert!(plan.contains("Index Only Scan") || plan.contains("Index Scan"),"{plan}");
    let mut times=vec![];
    let mut bytes=0;
    for _ in 0..5 {
        let before=db.test_statement_counts();
        let started=std::time::Instant::now();
        let ids=db.prepare(page_sql).unwrap().query_map(params!["command-page",1000u64],
            |r|r.get::<_,u64>(0)).unwrap().collect::<pg::Result<Vec<_>>>().unwrap();
        assert_eq!(ids,(1001..=1016).collect::<Vec<_>>());
        let bodies=load(&db,&ids).unwrap();
        bytes=serde_json::to_vec(&bodies).unwrap().len();
        assert!(bytes<200_000,"selected small message page must stay bounded");
        assert_eq!(db.test_statement_counts().0-before.0,2,"header page plus one native root SELECT");
        assert_eq!(bodies.len(),16);
        times.push(started.elapsed().as_micros());
    }
    eprintln!("native archive: page_bytes={bytes}, repeated_us={times:?}, queries_per_page=2\n{plan}");
}

#[test]
fn factory_plugin_tool_messages_roundtrip_and_streaming_updates() {
    let mut db=legacy_database();
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    let command=CommandId::new();
    for (name,input,text) in [
        (FACTORY_HANDOFF_ACTION,json!({}),
            "The Factory saved the handoff request for this Intent. Report actual changes and tests and end the turn. Review starts only after the Runner confirms the completed review snapshot. Nothing has been merged, released or deployed by this tool."),
        ("factory_save_intent",json!({"title":"Prüfung 界","prompt":"Implementierung\nund Tests","enqueue":false}),
            "The Intent request was acknowledged. The Factory Intent list shows the actual saved or queued result."),
    ] {
        let id=format!("msg_{name}");
        let mut message=json!({"id":id,"type":"assistant","agent":"build",
            "model":{"id":"gpt","providerID":"openai"},"time":{"created":1},
            "content":[{"type":"tool","id":format!("call_{name}"),"name":name,
                "time":{"created":1},"state":{"status":"streaming","input":"{\"title\":\"Prü"}}]});
        let seq=super::super::insert_archive_message(&tx,command,&id,"stream",1,1,&message,1000).unwrap();
        assert_eq!(load(&tx,&[seq]).unwrap()[&seq],message);
        message["content"][0]["state"]=json!({"status":"running","input":input,"metadata":{}});
        super::super::update_archive_message(&tx,seq,"running",&message,1000).unwrap();
        assert_eq!(load(&tx,&[seq]).unwrap()[&seq],message);
        message["content"][0]["state"]=json!({"status":"completed","input":input,
            "content":[{"type":"text","text":text}]});
        message["content"][0]["time"]["completed"]=json!(2);
        super::super::update_archive_message(&tx,seq,"complete",&message,1000).unwrap();
        assert_eq!(load(&tx,&[seq]).unwrap()[&seq],message);
    }
    tx.commit().unwrap();
}

#[test]
fn negative_zero_survives_reopen_in_every_number_kind_with_constrained_markers() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("negative-zero");
    let mut db=legacy_database_at(&path);
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    let command=CommandId::new();
    let mut originals=vec![];
    for (index,number) in [-0.0f64,0.0,-1.5].into_iter().enumerate() {
        let id=format!("msg_zero_{index}");
        let value=json!({"id":id,"time":{"created":number},"cost":number,"tokens":number});
        let seq=super::super::insert_archive_message(&tx,command,&id,"zero",1,1,&value,100).unwrap();
        originals.push((seq,number,value.to_string()));
    }
    tx.commit().unwrap();
    let negative=originals[0].0;
    for assignment in [
        "time_created_negative_zero=false",
        "time_created_real=1.0",
        "time_created_real=NULL,time_created_signed=0",
        "time_created_state=1,time_created_real=NULL",
    ] {
        assert!(db.execute(&format!("UPDATE archive_native SET {assignment} WHERE sequence=$1"),[negative]).is_err(),
            "meaningless marker must be rejected: {assignment}");
    }
    // Deliberately emulate SQLite's real-column normalization. The shared
    // marker must restore the sign even when the numeric engine erases it.
    db.execute("UPDATE archive_native SET time_created_real=0.0,cost_real=0.0,tokens_real=0.0 WHERE sequence=$1",
        [negative]).unwrap();
    drop(db);
    let reopened=Connection::open_test(&path).unwrap();
    for (seq,number,serialized) in originals {
        let restored=load(&reopened,&[seq]).unwrap().remove(&seq).unwrap();
        for field in ["/time/created","/cost","/tokens"] {
            let real=restored.pointer(field).unwrap().as_f64().unwrap();
            assert_eq!(real.to_bits(),number.to_bits(),"{field}");
            assert_eq!(real.is_sign_negative(),number.is_sign_negative(),"{field}");
        }
        assert_eq!(restored.to_string(),serialized,"serialization after real connection reopen");
        if number==0.0 && number.is_sign_negative() {
            assert_eq!(restored["cost"].to_string(),"-0.0");
        }
    }
}

#[test]
fn observed_provider_native_fields_migrate_and_reopen_without_losing_shapes() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("observed-native");
    let mut db=legacy_database_at(&path);
    // Attribute names/types come from the rs9tm read-only census. Values below
    // are entirely synthetic: never capture/log real encrypted reasoning.
    let messages=[
        json!({"id":"msg_fixture_native_full","type":"assistant",
            "model":{"id":"fixture","providerID":"openai"},
            "native":{"responseId":"resp_fixture","serviceTier":"default"},
            "content":[
                {"type":"text","text":"fixture","native":{"itemId":"item_fixture","phase":"final_answer"}},
                {"type":"reasoning","text":"","native":{"itemId":"reasoning_fixture",
                    "reasoningEncryptedContent":"synthetic-only\u{0}界\n"}},
                {"type":"tool","id":"call_fixture","name":"read","native":{"itemId":"tool_fixture"},
                    "state":{"status":"completed","input":{"filePath":"fixture.txt"},
                        "content":[{"type":"text","text":"fixture output"}]}}
            ]}),
        json!({"id":"msg_fixture_native_shapes","native":{"itemId":"","responseId":null,"serviceTier":"",
            "phase":null,"reasoningEncryptedContent":""},
            "content":[{"type":"reasoning","text":"","native":{}},
                {"type":"text","text":"","native":null},{"type":"text","text":""}],
            "parts":[{"type":"reasoning","text":"","native":{"reasoningEncryptedContent":"synthetic-only"}}]}),
        json!({"id":"msg_fixture_native_absent","content":[]}),
        json!({"id":"factory_publication_fixture","type":factory_core::PUBLICATION_ARCHIVE_TYPE,
            "time":{"created":123},"publication":{"unix_ms":123,"outcome":"not_published"}}),
        serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"),
            "/../factory-core/tests/fixtures/native_archive_census.json"))).unwrap(),
    ];
    let tx=db.transaction().unwrap();
    let ids=messages.iter().map(|message|original(&tx,message)).collect::<Vec<_>>();
    tx.commit().unwrap();
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    let restored=load(&tx,&ids).unwrap();
    for (id,message) in ids.iter().zip(&messages) {
        assert!(native_value_exact_eq(&restored[id],message));
    }
    tx.commit().unwrap();
    drop(db);
    let reopened=Connection::open_test(&path).unwrap();
    let restored=load(&reopened,&ids).unwrap();
    for (id,message) in ids.iter().zip(&messages) {
        assert!(native_value_exact_eq(&restored[id],message));
        assert_eq!(restored[id].to_string(),message.to_string());
    }
    assert!(restored[&ids[1]]["content"][2].get("native").is_none());
    assert!(restored[&ids[1]]["native"]["responseId"].is_null());
    assert_eq!(restored[&ids[1]]["native"]["itemId"],"");
}

#[test]
fn migration_writes_one_bounded_native_page_with_constant_statement_count() {
    let mut db=legacy_database();
    let messages=(0..16).map(|i|json!({"id":format!("msg_page_{i}"),"type":"assistant",
        "native":{"responseId":format!("resp_fixture_{i}"),"serviceTier":"default"},
        "content":[{"type":"reasoning","text":"","native":{"itemId":format!("item_fixture_{i}"),
            "reasoningEncryptedContent":"synthetic-only"}}]})).collect::<Vec<_>>();
    let tx=db.transaction().unwrap();
    let ids=messages.iter().map(|message|original(&tx,message)).collect::<Vec<_>>();
    tx.commit().unwrap();
    let tx=db.transaction().unwrap();
    let before=tx.test_statement_counts();
    let start=std::time::Instant::now();
    migrate(&tx).unwrap();
    let statements=tx.test_statement_counts().0-before.0;
    assert!(statements<16,"one page must use batched writes, got {statements} statements");
    eprintln!("native migration: messages=16, statements={statements}, elapsed_us={}",start.elapsed().as_micros());
    let loaded=load(&tx,&ids).unwrap();
    for (id,message) in ids.iter().zip(&messages) {assert!(native_value_exact_eq(&loaded[id],message));}
    tx.commit().unwrap();
}
