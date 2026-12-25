use super::*;
use serde_json::json;
use std::path::PathBuf;

fn database() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);")
        .unwrap();
    db.execute_batch(DDL).unwrap();
    db
}

fn record(id: CommandId) -> Record {
    serde_json::from_value(json!({
        "command": {"id": id, "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
            "ownership_epoch": 1, "kind": "run_agent", "state": "accepted",
            "created_unix_ms": 1},
        "ack_request": RequestId::new(), "result_request": RequestId::new(),
        "result": null, "reported": false
    }))
    .unwrap()
}

fn insert_command(db: &Connection, id: CommandId) {
    db.execute("INSERT INTO commands(id) VALUES(?1)", [id.to_string()])
        .unwrap();
}

fn native_message(id: &str) -> Value {
    json!({
        "id": id,
        "sessionID": "ses\u{0}id",
        "type": "assistant",
        "time": {"created": -0.0, "completed": u64::MAX, "streamed": 1.5},
        "text": "nul\u{0}text",
        "metadata": {},
        "previous": "legacy scalar",
        "model": {"id": "model\u{0}id", "providerID": "provider"},
        "content": [
            {"type": "text", "text": "hello\u{0}world"},
            {"type": "tool", "name": "read", "state": {
                "status": "streaming",
                "input": {"filePath": "a\u{0}b", "offset": u64::MAX, "limit": -1}
            }},
            {"type": "tool", "name": "question", "state": {"input": {"questions": [
                {"header": "h", "question": "q", "multiple": true, "custom": false,
                 "options": [{"label": "l", "description": "d"}]}
            ]}}},
            {"type": "tool", "name": "read", "state": {"input": "{\"raw\":true}"}}
        ],
        "files": [],
        "exit": "Infinity"
    })
}

#[test]
fn metadata_payload_upgrade_preserves_legacy_columns_and_open_metadata_after_reopen() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("metadata.db");
    let mut db=Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
    // A genuine pre-extension schema, without later columns or relations.
    let mut old_lines=vec![];
    let mut skipping=false;
    for line in DDL.lines() {
        if line.starts_with("CREATE TABLE archive_native_metadata_payload ") {skipping=true;}
        if skipping {
            if line==");" {skipping=false;}
        } else if !line.contains("metadata_payload") {old_lines.push(line);}
    }
    db.execute_batch(&old_lines.join("\n")).unwrap();
    let id=CommandId::new();
    insert_command(&db,id);
    let tx=db.transaction().unwrap();
    save(&tx,&record(id)).unwrap();
    tx.commit().unwrap();
    db.execute("INSERT INTO archive_native(command_id,message_ordinal,native_id_present,message_id,
        metadata_state,metadata_factory_command_state,metadata_factory_command_utf8)
        VALUES(?1,0,1,'legacy',2,2,?2)",params![id.to_string(),b"old".as_slice()]).unwrap();
    db.execute("UPDATE archive_outbox SET batch_present=1,session_id='ses_legacy',revision='1',
        captured_ms='1',final_scan_complete=1 WHERE command_id=?1",[id.to_string()]).unwrap();
    let tx=db.transaction().unwrap();
    migrate_metadata_payload(&tx).unwrap();
    migrate_metadata_payload(&tx).unwrap();
    tx.commit().unwrap();
    assert_eq!(load_native(&db,id).unwrap()[0].value,
        json!({"id":"legacy","metadata":{"factory_command":"old"}}));
    let legacy=id;
    let id=CommandId::new();
    insert_command(&db,id);
    let mut original=record(id);
    let messages=vec![
        json!({"id":"msg_merger","type":"synthetic","text":"prompt","metadata":{
            "agent":"merger","plugin":{"nested":[null,{},[],false,u64::MAX,i64::MIN,-0.0,"\0λ"]}}}),
        json!({"id":"empty","type":"user","metadata":{}}),
        json!({"id":"null","type":"user","metadata":null}),
        json!({"id":"absent","type":"user"})];
    original.archive.pending=Some(ArchiveBatch {session_id:"ses_metadata".into(),revision:1,captured_unix_ms:1,
        final_scan_complete:true,messages:messages.clone()});
    let tx=db.transaction().unwrap();
    save(&tx,&original).unwrap();
    tx.commit().unwrap();
    assert_eq!(db.query_row("SELECT metadata_state FROM archive_native WHERE command_id=?1 AND message_ordinal=0",
        [id.to_string()],|r|r.get::<_,i64>(0)).unwrap(),0,"metadata must not be duplicated");
    assert!(db.execute("UPDATE archive_native SET metadata_state=2
        WHERE command_id=?1 AND message_ordinal=0",[id.to_string()]).is_err(),
        "the schema must reject simultaneous legacy and open metadata authorities");
    drop(db);
    let db=Connection::open(&path).unwrap();
    assert_eq!(load(&db,legacy).unwrap().pending.unwrap().messages,
        vec![json!({"id":"legacy","metadata":{"factory_command":"old"}})]);
    let restored=load(&db,id).unwrap().pending.unwrap().messages;
    assert!(factory_core::native_value_exact_eq(&json!(restored),&json!(messages)));
    assert_eq!(db.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check",[],|r|r.get::<_,i64>(0)).unwrap(),0);
}

#[test]
fn native_payload_upgrade_stores_claude_agent_native_attributes() {
    let mut db=Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
    let mut old_lines=vec![];
    let mut skipping=false;
    for line in DDL.lines() {
        if line.starts_with("CREATE TABLE archive_native_native_payload ") {skipping=true;}
        if skipping {
            if line==");" {skipping=false;}
        } else if !line.contains("native_payload") {old_lines.push(line);}
    }
    db.execute_batch(&old_lines.join("\n")).unwrap();
    let tx=db.transaction().unwrap();
    migrate_native_payload(&tx).unwrap();
    migrate_native_payload(&tx).unwrap();
    tx.commit().unwrap();
    let id=CommandId::new();
    insert_command(&db,id);
    let mut original=record(id);
    let message=json!({"id":"msg_claude","type":"assistant",
        "native":{"rateLimit":{"status":"allowed","resetsAt":1,"isUsingOverage":false,
            "unifiedWindows":{"five_hour":{"utilization":0.31,"status":"allowed"}}}},
        "content":[{"type":"text","text":"ok","native":{"messageID":"msg_1"}}]});
    original.archive.pending=Some(ArchiveBatch {session_id:"ses_claude".into(),revision:1,captured_unix_ms:1,
        final_scan_complete:true,messages:vec![message.clone()]});
    let tx=db.transaction().unwrap();
    save(&tx,&original).unwrap();
    tx.commit().unwrap();
    let rows:i64=db.query_row("SELECT COUNT(*) FROM archive_native_native_payload WHERE command_id=?1",
        [id.to_string()],|r|r.get(0)).unwrap();
    assert!(rows>5);
    assert!(factory_core::native_value_exact_eq(&load(&db,id).unwrap().pending.unwrap().messages[0],&message));
}

#[test]
fn generic_tool_payload_upgrade_keeps_legacy_rows_and_persists_unregistered_tools() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("archive.db");
    let mut db=Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
    let mut old_lines=vec![];
    let mut skipping=false;
    db.execute_batch(include_str!("../../../../src/journal/archive_outbox.sql")).unwrap();
    for line in include_str!("../../../../src/journal/archive_native_legacy.sql").lines() {
        if line.starts_with("CREATE TABLE archive_native_content_tool_payload ")
            || line.starts_with("CREATE TABLE archive_native_parts_tool_payload ") {skipping=true;}
        if skipping {
            if line==");" {skipping=false;}
        } else if !line.contains("tool_payload") {old_lines.push(line);}
    }
    db.execute_batch(&old_lines.join("\n")).unwrap();
    let legacy=CommandId::new();
    insert_command(&db,legacy);
    let tx=db.transaction().unwrap();
    save(&tx,&record(legacy)).unwrap();
    tx.commit().unwrap();
    db.execute("INSERT INTO archive_native(command_id,message_ordinal,native_id_present,message_id,content_state)
        VALUES(?1,0,1,'legacy',2)",[legacy.to_string()]).unwrap();
    db.execute("INSERT INTO archive_native_content(command_id,message_ordinal,position_0,
        type_state,type_utf8,name_state,name_utf8,state_state,state_input_state,state_input_path_state,state_input_path_utf8)
        VALUES(?1,0,0,2,?2,2,?3,2,2,2,?4)",
        params![legacy.to_string(),b"tool".as_slice(),b"read".as_slice(),b"legacy".as_slice()]).unwrap();
    db.execute("INSERT INTO archive_native_attachments(command_id,message_ordinal,item_count)
        VALUES(?1,0,1)",[legacy.to_string()]).unwrap();
    db.execute("INSERT INTO archive_native_attachment_entries(command_id,message_ordinal,position,
        uri,name,mime,status,sha256_state,data_state,data)
        VALUES(?1,0,0,'file:///original','original.txt','text/plain','captured',0,2,'YQ==')",
        [legacy.to_string()]).unwrap();
    let tx=db.transaction().unwrap();
    migrate_generic_storage(&tx).unwrap();
    migrate_generic_storage(&tx).unwrap();
    tx.commit().unwrap();
    assert_eq!(db.query_row("SELECT data FROM archive_native_attachment_entries WHERE command_id=?1",
        [legacy.to_string()],|r|r.get::<_,String>(0)).unwrap(),"YQ==");
    let old_expected=json!({"id":"legacy","content":[{"type":"tool","name":"read",
        "state":{"input":{"path":"legacy"}}}]});
    assert!(factory_core::native_value_exact_eq(&load_native(&db,legacy).unwrap()[0].value,&old_expected));

    let id=CommandId::new();
    insert_command(&db,id);
    let mut original=record(id);
    let message=json!({"id":"new_mcp","type":"assistant","content":[{
        "type":"tool","name":"mcp_never_registered_before",
        "state":{"status":"completed","input":{"unseen":[null,{},[],false,
            {"nested":["\u{0}界",u64::MAX,i64::MIN,-0.0,0.0]}]},
            "structuredContent":{"new":{"fields":[{"anything":true}]}},
            "metadata":{"arbitrary":["provider-specific",null]}}
    }]});
    original.archive.pending=Some(ArchiveBatch {session_id:"ses_generic".into(),revision:1,captured_unix_ms:1,
        final_scan_complete:true,messages:vec![message.clone()]});
    let tx=db.transaction().unwrap();
    save(&tx,&original).unwrap();
    tx.commit().unwrap();
    let count:i64=db.query_row("SELECT COUNT(*) FROM archive_native_content_tool_payload
        WHERE command_id=?1",[id.to_string()],|r|r.get(0)).unwrap();
    assert!(count>20);
    let legacy_columns:i64=db.query_row("SELECT COUNT(*) FROM pragma_table_info('archive_native_content')
        WHERE name LIKE 'state_%' OR name LIKE 'input_%'",[],|r|r.get(0)).unwrap();
    assert_eq!(legacy_columns,0,"obsolete adapter columns must be removed, not retained empty");
    let legacy_tables:i64=db.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table'
        AND (name LIKE 'archive_native_content_state_%' OR name LIKE 'archive_native_parts_state_%')",
        [],|r|r.get(0)).unwrap();
    assert_eq!(legacy_tables,0);
    assert!(db.execute("UPDATE archive_native_content_tool_payload SET parent_signed=position_1
        WHERE command_id=?1 AND parent_state=2",[id.to_string()]).is_err());
    drop(db);
    let db=Connection::open(&path).unwrap();
    assert!(factory_core::native_value_exact_eq(&load(&db,id).unwrap().pending.unwrap().messages[0],&message));
    assert!(factory_core::native_value_exact_eq(&load_native(&db,legacy).unwrap()[0].value,&old_expected));
}

#[test]
fn child_ids_survive_disk_reopen_and_root_identity_conflicts_remain_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archive.db");
    let mut db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
    db.execute_batch(DDL).unwrap();
    let id = CommandId::new();
    insert_command(&db, id);
    let mut original = record(id);
    let mut message = native_message("root");
    message["content"][0]["id"] = json!("child\0text");
    message["content"][1]["id"] = json!("child-tool");
    original.archive.pending = Some(ArchiveBatch {
        session_id: "ses".into(), revision: 1, captured_unix_ms: 1,
        final_scan_complete: false, messages: vec![message],
    });
    let tx = db.transaction().unwrap();
    save(&tx, &original).unwrap();
    tx.commit().unwrap();
    drop(db);
    let db = Connection::open(&path).unwrap();
    let restored = load(&db, id).unwrap();
    assert_eq!(serde_json::to_vec(&restored.pending).unwrap(),
        serde_json::to_vec(&original.archive.pending).unwrap());
    let mut conflicting = json!({"id":"different-root"});
    let error = bind_message_identity(&mut conflicting, "root").unwrap_err();
    assert!(error.to_string().contains("differs from the outbox identity"));
    assert_eq!(conflicting, json!({"id":"different-root"}));
}

fn files_message() -> Value {
    json!({
        "id": "msg_files",
        "__yoloforge_files_v1": [
            {"uri": "file:///a\u{0}b", "name": "a.bin", "mime": "application/octet-stream",
             "status": "captured", "sha256": "a".repeat(64), "data": "AAEC"},
            {"uri": "x", "name": "y", "mime": "z", "status": "unavailable"}
        ]
    })
}

fn publication_message(id: CommandId) -> Value {
    json!({
        "id": format!("factory_publication_{id}"),
        "type": PUBLICATION_ARCHIVE_TYPE,
        "time": {"created": u64::MAX},
        "publication": {"unix_ms": u64::MAX, "outcome": "not_published"}
    })
}

fn blob(name: &str, bytes: u64, offset: u64) -> Pending {
    Pending {
        file: ArchiveBlob {
            sha256: "b".repeat(64),
            bytes,
            uri: format!("file:///spool/{name}\u{0}"),
            name: name.into(),
            mime: "application/octet-stream".into(),
            message_id: format!("msg\u{0}{name}"),
            source_revision: u64::MAX,
            captured_unix_ms: u64::MAX,
        },
        offset,
        path: PathBuf::from(format!("/spool/{name}")),
    }
}

fn full_record(id: CommandId) -> Record {
    let mut record = record(id);
    record.archive.native_archived = true;
    record.archive.supplement_scan_complete = true;
    record.archive.supplement_after = u64::MAX;
    record.archive.retry_after_ms = u64::MAX;
    record.archive.backfill_failures = 255;
    record.archive.backfill_error = "error\u{0}text".into();
    record.archive.revision = u64::MAX - 1;
    record.archive.next = Some("cursor\u{0}next".into());
    record.archive.final_scan = true;
    record.archive.native_final_page_queued = true;
    record.archive.finished = true;
    record.archive.pending = Some(ArchiveBatch {
        session_id: "ses_a\u{0}b".into(),
        revision: u64::MAX,
        captured_unix_ms: u64::MAX,
        final_scan_complete: true,
        messages: vec![
            native_message("msg_a\u{0}id"),
            publication_message(id),
            files_message(),
            native_message("msg_b"),
        ],
    });
    record.archive.blobs = vec![
        blob("a", u64::MAX, u64::MAX),
        blob("b", 5, 0),
    ];
    record
}

#[test]
fn cursor_messages_and_blobs_round_trip_exactly() {
    let mut db = database();
    let id = CommandId::new();
    insert_command(&db, id);
    let record = full_record(id);
    let tx = db.transaction().unwrap();
    save(&tx, &record).unwrap();
    tx.commit().unwrap();
    let loaded = load(&db, id).unwrap();
    assert_eq!(
        serde_json::to_value(&loaded).unwrap(),
        serde_json::to_value(&record.archive).unwrap()
    );
    // Message order, IDs, NUL bytes and u64 limits survive together.
    let batch = loaded.pending.unwrap();
    assert_eq!(batch.messages[0]["id"], json!("msg_a\u{0}id"));
    assert_eq!(batch.messages[1]["type"], json!(PUBLICATION_ARCHIVE_TYPE));
    assert_eq!(batch.messages[3]["id"], json!("msg_b"));
    assert_eq!(loaded.blobs[0].offset, u64::MAX);
    assert_eq!(loaded.blobs[0].file.bytes, u64::MAX);
}

#[test]
fn stale_outbox_and_blob_rewinds_are_rejected_without_losing_the_original() {
    let mut db = database();
    let id = CommandId::new();
    insert_command(&db, id);
    let record = full_record(id);
    let tx = db.transaction().unwrap();
    save(&tx, &record).unwrap();
    tx.commit().unwrap();
    let original = serde_json::to_value(load(&db, id).unwrap()).unwrap();

    let stale = self::record(id);
    let tx = db.transaction().unwrap();
    let error = save(&tx, &stale).unwrap_err().to_string();
    assert!(error.contains("pending archive revision"), "{error}");
    drop(tx);
    assert_eq!(
        serde_json::to_value(load(&db, id).unwrap()).unwrap(),
        original
    );

    let mut rewound = record.clone();
    rewound.archive.blobs[0].offset = 0;
    let tx = db.transaction().unwrap();
    let error = save(&tx, &rewound).unwrap_err().to_string();
    assert!(error.contains("progress moved backwards"), "{error}");
    drop(tx);
    assert_eq!(
        serde_json::to_value(load(&db, id).unwrap()).unwrap(),
        original
    );

    // A confirmed revision may clear the outbox, and blob progress may advance.
    let mut advanced = record.clone();
    advanced.archive.revision = record.archive.pending.as_ref().unwrap().revision;
    advanced.archive.pending = None;
    advanced.archive.blobs[1].offset = 5;
    let tx = db.transaction().unwrap();
    save(&tx, &advanced).unwrap();
    tx.commit().unwrap();
    let loaded = load(&db, id).unwrap();
    assert!(loaded.pending.is_none());
    assert_eq!(loaded.blobs[1].offset, 5);
}

#[test]
fn arbitrary_remote_mcp_calls_round_trip_through_the_relational_outbox() {
    let mut db=database();
    let id=CommandId::new();
    insert_command(&db,id);
    let message=json!({"id":"msg_mcp_catalog","type":"assistant","content":[{
        "type":"tool",
        "name":"unregistered_mcp_catalog",
        "state":{"status":"completed","input":{},
            "content":[{"type":"text","text":"{\"models\":[{\"id\":\"test-model\",\"credits\":2}]}"}],
            "metadata":{"truncated":false}}
    }]});
    let mut record=record(id);
    record.archive.pending=Some(ArchiveBatch {
        session_id:"ses_mcp".into(),revision:1,captured_unix_ms:1,
        final_scan_complete:true,messages:vec![message.clone()],
    });
    for (tool,input) in [
        ("new_remote_schema",json!({"model":"example","mode":"custom"})),
        ("new_remote_estimate",json!({"model":"example","mode":"custom",
            "params":{"background":"transparent","aspectRatio":"1:1"}})),
        ("new_remote_create",json!({"model":"example","mode":"custom",
            "params":{"background":"transparent","aspectRatio":"21:9","prompt":"Driftwood\u{0}界"}})),
        ("new_remote_wait",json!({"historyId":"history","timeoutSeconds":120})),
    ] {
        record.archive.pending.as_mut().unwrap().messages.push(json!({
            "id":format!("msg_{tool}"),"type":"assistant","content":[{
                "type":"tool","name":format!("yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-1_{tool}"),
                "state":{"status":"completed","input":input,
                    "content":[{"type":"text","text":"{\"status\":\"COMPLETED\"}"}]}
            }]}));
    }
    let tx=db.transaction().unwrap();
    save(&tx,&record).unwrap();
    tx.commit().unwrap();
    let loaded=load(&db,id).unwrap();
    let messages=loaded.pending.unwrap().messages;
    assert_eq!(messages.len(),5);
    for (actual,expected) in messages.iter().zip(&record.archive.pending.as_ref().unwrap().messages) {
        assert!(factory_core::native_value_exact_eq(actual,expected));
    }
}

#[test]
fn unknown_native_field_is_an_actionable_diagnostic_and_rolls_back() {
    let mut db = database();
    let id = CommandId::new();
    insert_command(&db, id);
    let mut record = record(id);
    record.archive.pending = Some(ArchiveBatch {
        session_id: "ses".into(),
        revision: 1,
        captured_unix_ms: 1,
        final_scan_complete: false,
        messages: vec![json!({"id": "msg_unknown", "future": {"field": 1}})],
    });
    let tx = db.transaction().unwrap();
    let error = save(&tx, &record).unwrap_err();
    assert!(crate::archive::adapter_failure(&error), "The Runner must recognize this as a command-local import failure");
    let error = error.to_string();
    assert!(error.contains(&id.to_string()), "{error}");
    assert!(error.contains("msg_unknown"), "{error}");
    assert!(error.contains("missing adapter"), "{error}");
    drop(tx);
    assert!(load(&db, id).unwrap().pending.is_none());
    let other = CommandId::new();
    insert_command(&db, other);
    let mut next = self::record(other);
    next.archive.pending = Some(ArchiveBatch {
        session_id:"other".into(), revision:1, captured_unix_ms:1, final_scan_complete:true,
        messages:vec![json!({"id":"msg_other","type":"assistant","content":[{"type":"text","text":"retained"}]})],
    });
    let tx = db.transaction().unwrap();
    save(&tx, &next).unwrap();
    tx.commit().unwrap();
    assert!(load(&db, other).unwrap().pending.is_some(), "An incompatible session must not block other archives");
}

#[test]
fn ddl_covers_the_shared_native_contract_exactly() {
    let db = database();
    for table in TABLES {
        let mut statement = db
            .prepare(&format!("PRAGMA table_info(\"{}\")", table.name))
            .unwrap();
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        let mut expected = vec!["command_id".to_owned(), "message_ordinal".to_owned()];
        if table.parent.is_none() {
            expected.push("native_id_present".into());
            expected.push("message_id".into());
            expected.push("adapter_version".into());
        }
        expected.extend(table.positions.iter().map(|position| (*position).to_owned()));
        for column in table.columns {
            for (suffix, _) in slots(column.kind) {
                expected.push(format!("{}_{}", column.name, suffix));
            }
        }
        assert_eq!(columns, expected, "table {}", table.name);
    }
    let mut statement = db
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name LIKE 'archive_native%' ORDER BY name")
        .unwrap();
    let stored = statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    let mut expected = TABLES.iter().map(|table| table.name.to_owned()).collect::<Vec<_>>();
    expected.extend([
        "archive_native_attachment_entries".to_owned(),
        "archive_native_attachments".to_owned(),
        "archive_native_publication".to_owned(),
    ]);
    expected.sort();
    assert_eq!(stored, expected);
}

thread_local! {
    static TRACE_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn trace_query(_event: rusqlite::trace::TraceEvent<'_>) {
    TRACE_COUNT.with(|count| count.set(count.get() + 1));
}

#[test]
fn load_relation_count_is_independent_of_message_count() {
    fn counted(messages: usize) -> usize {
        let mut db = database();
        let id = CommandId::new();
        insert_command(&db, id);
        let mut record = record(id);
        record.archive.pending = Some(ArchiveBatch {
            session_id: "ses".into(),
            revision: 1,
            captured_unix_ms: 1,
            final_scan_complete: false,
            messages: (0..messages)
                .map(|index| {
                    if index == 0 {
                        publication_message(id)
                    } else {
                        let mut message = native_message(&format!("msg_{index}"));
                        message[ARCHIVE_FILES_KEY] =
                            files_message()[ARCHIVE_FILES_KEY].clone();
                        message
                    }
                })
                .collect(),
        });
        record.archive.blobs = vec![blob("a", 5, 0)];
        let tx = db.transaction().unwrap();
        save(&tx, &record).unwrap();
        tx.commit().unwrap();
        // Real SQLite statement trace, installed only around the read.
        TRACE_COUNT.with(|count| count.set(0));
        db.trace_v2(rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT, Some(trace_query));
        let loaded = load(&db, id).unwrap();
        db.trace_v2(rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT, None);
        assert_eq!(loaded.pending, record.archive.pending);
        TRACE_COUNT.with(|count| count.get())
    }
    let two = counted(2);
    let many = counted(20);
    assert_eq!(
        two, many,
        "one read per typed relation, independent of the message count"
    );
    // Cursor + blobs + batch header + native tables + two attachment
    // relations + publication. The actual SQLite trace covers every read.
    assert_eq!(many, TABLES.len() + 6);
}

#[test]
fn pending_revision_rejects_zero_sign_rewrite() {
    let mut db = database();
    let id = CommandId::new();
    insert_command(&db, id);
    let mut original = record(id);
    original.archive.pending = Some(ArchiveBatch {
        session_id: "ses".into(),
        revision: 1,
        captured_unix_ms: 1,
        final_scan_complete: false,
        messages: vec![json!({"id":"msg_zero","time":{"created":-0.0}})],
    });
    let tx = db.transaction().unwrap();
    save(&tx, &original).unwrap();
    tx.commit().unwrap();
    let mut changed = original.clone();
    changed.archive.pending.as_mut().unwrap().messages[0]["time"]["created"] = json!(0.0);
    let tx = db.transaction().unwrap();
    let error = save(&tx, &changed).unwrap_err().to_string();
    assert!(error.contains("pending archive revision"), "{error}");
    drop(tx);
    let loaded = load(&db, id).unwrap();
    assert_eq!(
        serde_json::to_vec(&loaded.pending).unwrap(),
        serde_json::to_vec(&original.archive.pending).unwrap()
    );
}

#[test]
fn negative_zero_survives_disk_reopen_in_every_numeric_variant() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("archive.sqlite");
    let id = CommandId::new();
    let mut original = record(id);
    let values = [-0.0_f64, 0.0, -1.5, 1.5];
    original.archive.pending = Some(ArchiveBatch {
        session_id: "ses".into(),
        revision: 1,
        captured_unix_ms: 1,
        final_scan_complete: false,
        messages: values.iter().enumerate().map(|(index, number)| json!({
            "id": format!("msg_{index}"),
            "type": "assistant",
            "time": {"created": number},
            "cost": number,
            "tokens": number,
            "content": [{"type":"text","text":"retained","time":{"created":number}}]
        })).collect(),
    });
    {
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
        db.execute_batch(DDL).unwrap();
        insert_command(&db, id);
        let tx = db.transaction().unwrap();
        save(&tx, &original).unwrap();
        tx.commit().unwrap();
    }
    let db = Connection::open(&path).unwrap();
    let loaded = load(&db, id).unwrap();
    let batch = loaded.pending.as_ref().unwrap();
    for (message, expected) in batch.messages.iter().zip(values) {
        for pointer in ["/time/created", "/cost", "/tokens", "/content/0/time/created"] {
            let actual = message.pointer(pointer).unwrap().as_f64().unwrap();
            assert_eq!(actual.to_bits(), expected.to_bits(), "{pointer}");
            assert_eq!(actual.is_sign_negative(), expected.is_sign_negative(), "{pointer}");
        }
    }
    assert_eq!(
        serde_json::to_string(&loaded.pending).unwrap(),
        serde_json::to_string(&original.archive.pending).unwrap(),
    );
}

#[test]
fn observed_provider_native_fields_survive_disk_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("observed-native.sqlite");
    let id = CommandId::new();
    let mut original = record(id);
    // Names/types are census-backed; all values are synthetic, never
    // production encrypted reasoning or other provider-private contents.
    original.archive.pending = Some(ArchiveBatch {
        session_id: "ses_fixture".into(), revision: 1, captured_unix_ms: 1,
        final_scan_complete: false,
        messages: vec![
            json!({"id":"msg_fixture_native","type":"assistant",
                "native":{"responseId":"resp_fixture","serviceTier":"default"},
                "content":[{"type":"text","text":"fixture",
                    "native":{"itemId":"item_fixture","phase":"final_answer"}},
                    {"type":"reasoning","text":"","native":{"itemId":"reasoning_fixture",
                        "reasoningEncryptedContent":"synthetic-only\u{0}界\n"}}]}),
            json!({"id":"msg_fixture_shapes","native":{"itemId":"","responseId":null,
                "serviceTier":"","phase":null,"reasoningEncryptedContent":""},
                "content":[{"type":"text","text":"","native":{}},
                    {"type":"text","text":"","native":null},{"type":"text","text":""}]}),
            publication_message(id),
            {
                let mut fixture: serde_json::Value = serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"),
                    "/../factory-core/tests/fixtures/native_archive_census.json"))).unwrap();
                // Runner publication notices have their own strict envelope;
                // this combined codec fixture exercises native metadata here.
                fixture.as_object_mut().unwrap().remove("publication");
                fixture
            },
        ],
    });
    {
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
        db.execute_batch(DDL).unwrap();
        insert_command(&db, id);
        let tx = db.transaction().unwrap();
        save(&tx, &original).unwrap();
        tx.commit().unwrap();
    }
    let db = Connection::open(&path).unwrap();
    let loaded = load(&db, id).unwrap();
    assert_eq!(serde_json::to_string(&loaded.pending).unwrap(),
        serde_json::to_string(&original.archive.pending).unwrap());
    let messages=&loaded.pending.as_ref().unwrap().messages;
    assert!(messages[1]["native"]["responseId"].is_null());
    assert_eq!(messages[1]["native"]["itemId"],"");
    assert!(messages[1]["content"][2].get("native").is_none());
}

#[test]
fn ordered_u64_columns_reject_non_fixed_width_values() {
    let db = database();
    let id = CommandId::new();
    insert_command(&db, id);
    let error = db.execute(
        "INSERT INTO archive_cursors(command_id,native_archived,supplement_scan_complete,
            supplement_after,retry_after_ms,backfill_failures,backfill_error,revision,
            \"next\",final_scan,native_final_page_queued,finished)
         VALUES(?1,0,0,'0','1',0,'','0',NULL,0,0,0)",
        [id.to_string()],
    );
    assert!(error.is_err(), "retry time must stay fixed width");
}
