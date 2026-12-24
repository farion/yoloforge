use super::*;
use serde_json::json;

#[test]
fn stateless_direct_attention_history_uses_the_revision_contract() {
    assert_eq!(event_variant("direct.attention",&json!(1)).unwrap(),"Revision");
    assert!(event_variant("direct.attention",&json!({"unsupported":true})).is_err());
}

fn assert_exact(actual: &V, expected: &V) {
    assert!(native_value_exact_eq(actual,expected),"{actual:?} != {expected:?}");
}

#[test]
fn stateless_release_duration_history_cells_match_migration_and_round_trip() {
    let migration = include_str!("../../../postgres/156_release_duration_history.sql");
    let schema = find("Release").unwrap();
    let table = &TABLES[schema.start];
    let column = table.columns.iter().find(|c| c.path == ["finished_unix_ms"]).unwrap();
    for (name, ty) in cells(column) {
        assert!(migration.contains(&format!("ADD COLUMN IF NOT EXISTS {name} {ty}")));
    }
    let release = json!({
        "id": RequestId::new(), "project": ProjectId::new(), "runner": RunnerId::new(),
        "status": "succeeded", "started_unix_ms": 1000, "finished_unix_ms": 61000,
        "script": "script", "checkout_commit": null, "checkout_dirty": null, "attributes": {}
    });
    let mut legacy = release.clone();
    legacy.as_object_mut().unwrap().remove("finished_unix_ms");
    for original in [release, legacy] {
        let groups = prepare(schema, &original).unwrap();
        let restored = reassemble(schema, groups).unwrap().remove(&0).unwrap();
        assert_exact(&restored, &original);
        assert_eq!(decode(column, &encode(column, original.get("finished_unix_ms")).unwrap()).unwrap(),
            original.get("finished_unix_ms").cloned());
    }
}

#[test]
fn stateless_history_attachment_relations_share_exact_bytes_and_collect_after_purge() {
    let sql=include_str!("../../../postgres/145_history_attachment_blobs.sql");
    let attachments=TABLES.iter().filter(|table|attachment_table(table)).collect::<Vec<_>>();
    assert!(!attachments.is_empty());
    for table in attachments {
        assert!(table.name.ends_with("_images") || table.name.ends_with("_files"));
        assert!(cells(table.columns.iter().find(|column|column.name=="data").unwrap())
            .contains(&("data_value".into(),"bytea")));
    }
    for invariant in ["sha256(content)=digest","REFERENCES history_attachment_blobs(digest)",
        "data_value IS NULL","data_digest IS NOT NULL","WHERE data_value IS NOT NULL",
        "AFTER DELETE OR UPDATE ON","WHERE data_digest=$1"] {
        assert!(sql.contains(invariant),"{invariant}");
    }
    assert!(sql.contains("original IS DISTINCT FROM NEW.data_value"));
    assert!(sql.contains("cardinality(c.conkey)=2"));
    assert!(sql.contains("DROP CONSTRAINT %I"));
    let runtime=include_str!("../event_replay.rs");
    assert!(!runtime.contains("fn normalize_attachment_step("),
        "Reading mixed history formats must not require an automatic rewrite job");
    assert!(runtime.contains("COALESCE(h.data_value,attachment.content)"));
    assert!(!sql.contains("json"));
}

#[test]
fn stateless_history_large_attachments_live_in_one_record_and_round_trip_exactly() {
    let schema=find("RunnerCommand").unwrap();
    let value=json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","result":null,"created_unix_ms":1,
        "agent_spec":{"role":"direct","prompt":"original\0界","profile":ExecutionProfile::default(),
            "images":[{"name":"image","mime":"image/png","data":"x".repeat(1024*1024)}],
            "files":[{"name":"file","mime":"text/plain","data":"YQ==\n"}]}
    });
    let groups=prepare(schema,&value).unwrap();
    let total=groups.iter().flatten().map(|record|serde_json::to_vec(&record.value).unwrap().len()).sum::<usize>();
    assert!(total<1024*1024+64*1024,"Ancestors must not retain copies of image/file bodies: {total}");
    let mut restored=reassemble(schema,groups).unwrap().remove(&0).unwrap();
    denormalize(schema,&mut restored).unwrap();
    assert_exact(&restored,&value);
}

#[test]
fn stateless_queued_prompt_receipt_continuation_cells_match_migration() {
    let migration = include_str!("../../../postgres/136_queued_prompt_receipt_cells.sql");
    let schema = find("QueuedPromptReceipt").unwrap();
    let table = &TABLES[schema.start];
    let column = table.columns.iter().find(|c| c.path == ["continuation"]).unwrap();
    // Check the physical column names used by save(), not just serde round trips.
    for (name, ty) in cells(column) {
        assert!(migration.contains(&format!("ADD COLUMN IF NOT EXISTS {name} {ty}")),
            "Queued prompt receipt storage needs {name} {ty}");
    }
    assert!(migration.contains("continuation_value = continuation"));
    assert!(migration.contains("DROP COLUMN continuation"));
    let startup = include_str!("../../store.rs");
    assert!(startup.contains("if version == 135"));
    assert!(startup.contains("136_queued_prompt_receipt_cells.sql"));
    assert!(include_str!("../event_replay.rs").contains("136_queued_prompt_receipt_cells.sql"));

    for continuation in [None, Some(false), Some(true)] {
        let receipt = QueuedPromptReceipt { request_id: RequestId::new(), root: CommandId::new(),
            command_id: CommandId::new(), continuation: continuation.unwrap_or_default() };
        let mut original = serde_json::to_value(&receipt).unwrap();
        if continuation.is_none() { original.as_object_mut().unwrap().remove("continuation"); }
        let schema = request_schema("session.queue_prompt", &original,
            Some(std::any::type_name::<QueuedPromptReceipt>())).unwrap();
        let mut groups = prepare(schema, &original).unwrap();
        for row in &mut groups[0] {
            let source = std::mem::replace(&mut row.value, V::Null);
            for column in table.columns {
                if let Some(value) = decode(column, &encode(column, at(&source, column.path)).unwrap()).unwrap() {
                    put(&mut row.value, column.path, value);
                }
            }
        }
        let mut replayed = reassemble(schema, groups).unwrap().remove(&0).unwrap();
        denormalize(schema, &mut replayed).unwrap();
        assert_exact(&replayed, &original);
        assert_eq!(serde_json::from_value::<QueuedPromptReceipt>(replayed).unwrap().continuation,
            continuation.unwrap_or_default());
    }
}

#[test]
fn stateless_engineer_open_receipt_and_events_replay_exactly() {
    use factory_protocol::directs::{Direct, DirectSelection, DirectState};
    let mut direct = Direct {
        queue_wait: None, decision_pending: false, id: CommandId::new(), reference: None,
        project_id: ProjectId::new(), release_agent: true, state: DirectState::Open,
        created_unix_ms: 123, stream_id: None, selection: None,
        root_command_id: None, current_command_id: None, preparation_failed: false,
    };
    let waits = [None, Some(factory_protocol::directs::DirectQueueWait::CurrentTurn),
        Some(factory_protocol::directs::DirectQueueWait::Admission),
        Some(factory_protocol::directs::DirectQueueWait::Publication),
        Some(factory_protocol::directs::DirectQueueWait::Paused),
        Some(factory_protocol::directs::DirectQueueWait::Retry("Git fetch failed: 原始\0".into()))];
    for stage in 0..waits.len() {
        direct.queue_wait = waits[stage].clone();
        if stage > 0 {
            direct.stream_id = Some(StreamId::new());
            direct.root_command_id = (stage > 1).then(CommandId::new);
            direct.current_command_id = Some(CommandId::new());
            direct.selection = Some(DirectSelection {
                runner_id: RunnerId::new(),
                model: (stage > 1).then(|| factory_protocol::models::ModelSelection {
                    access_id: "native".into(), model_id: "engineer-model".into(),
                }),
                optional_mcps: match stage {
                    2 => Some(vec![]),
                    3 => Some(vec!["project-mcp".into(), "factory-mcp".into()]),
                    _ => None,
                },
            });
        }
        let original = serde_json::to_value(&direct).unwrap();
        let schema = request_schema("release.agent", &original,
            Some(std::any::type_name::<Direct>())).unwrap();
        assert_eq!(request_variant("legacy-engineer-open", &original, None).unwrap(), schema.name);
        for kind in ["direct.created", "direct.state", "direct.prompted"] {
            validate_event_identity(kind, &direct.id.to_string(), &original).unwrap();
            assert_eq!(event_schema(kind, &original).unwrap().name, schema.name);
        }
        let mut groups = prepare(schema, &original).unwrap();
        for (offset, rows) in groups.iter_mut().enumerate() {
            for row in rows {
                let source = std::mem::replace(&mut row.value, V::Null);
                for column in TABLES[schema.start + offset].columns {
                    if let Some(value) = decode(column, &encode(column, at(&source, column.path)).unwrap()).unwrap() {
                        put(&mut row.value, column.path, value);
                    }
                }
            }
        }
        let replayed = reassemble(schema, groups).unwrap().remove(&0).unwrap();
        assert_exact(&replayed, &original);
    }
}

#[test]
fn stateless_direct_queue_wait_history_migration_matches_typed_cells() {
    let migration = include_str!("../../../postgres/144_direct_queue_wait_history.sql");
    let schema = find("Direct").unwrap();
    let columns = TABLES[schema.start].columns.iter()
        .filter(|column| column.path.first() == Some(&"queue_wait")).collect::<Vec<_>>();
    assert_eq!(columns.len(), 3);
    for column in columns {
        for (name, ty) in cells(column) {
            assert!(migration.contains(&format!("ADD COLUMN IF NOT EXISTS {name} {ty}")),
                "Direct queue history storage needs {name} {ty}");
        }
    }
    let startup = include_str!("../../store.rs");
    assert!(startup.contains("if version == 143"));
    assert!(startup.contains("144_direct_queue_wait_history.sql"));
    assert!(include_str!("../event_replay.rs").contains("144_direct_queue_wait_history.sql"));
    // Historical observations are not backfilled from mutable current state.
    assert!(!migration.contains("UPDATE "));
}

#[test]
fn stateless_direct_creation_and_attention_replay_exactly() {
    use factory_protocol::directs::{Direct, DirectState};
    let migration = include_str!("../../../postgres/137_direct_decision_history.sql");
    let schema = find("Direct").unwrap();
    let table = &TABLES[schema.start];
    let column = table.columns.iter().find(|c| c.path == ["decision_pending"]).unwrap();
    for (name, ty) in cells(column) {
        assert!(migration.contains(&format!("ADD COLUMN IF NOT EXISTS {name} {ty}")),
            "Direct history storage needs {name} {ty}");
    }
    let startup = include_str!("../../store.rs");
    assert!(startup.contains("if version == 136"));
    assert!(startup.contains("137_direct_decision_history.sql"));
    assert!(include_str!("../event_replay.rs").contains("137_direct_decision_history.sql"));
    let direct = Direct {
        queue_wait: None, decision_pending: false, id: CommandId::new(), reference: Some("YOLO-123456".into()),
        project_id: ProjectId::new(), release_agent: false, state: DirectState::Open,
        created_unix_ms: 123, stream_id: None, selection: None, root_command_id: None,
        current_command_id: None, preparation_failed: false,
    };
    let current = serde_json::to_value(&direct).unwrap();
    let mut legacy = current.clone();
    legacy.as_object_mut().unwrap().remove("decision_pending");
    for original in [legacy, current.clone(), {
        let mut nullable = current.clone();
        nullable["queue_wait"] = V::Null;
        nullable
    }, {
        let mut queued = current.clone();
        queued["queue_wait"] = json!({"kind":"current_turn"});
        queued
    }, {
        let mut pending = current;
        pending["decision_pending"] = json!(true);
        pending
    }] {
        let schema = request_schema("direct.create", &original, Some(std::any::type_name::<Direct>())).unwrap();
        for kind in ["direct.created", "direct.state", "direct.prompted", "direct.deleted"] {
            assert_eq!(event_schema(kind, &original).unwrap().name, "Direct");
        }
        let mut groups = prepare(schema, &original).unwrap();
        for (offset, rows) in groups.iter_mut().enumerate() {
            for row in rows {
                let source = std::mem::replace(&mut row.value, V::Null);
                for column in TABLES[schema.start + offset].columns {
                    if let Some(value) = decode(column, &encode(column, at(&source, column.path)).unwrap()).unwrap() {
                        put(&mut row.value, column.path, value);
                    }
                }
            }
        }
        let mut replayed = reassemble(schema, groups).unwrap().remove(&0).unwrap();
        denormalize(schema, &mut replayed).unwrap();
        assert_exact(&replayed, &original);
        assert_eq!(serde_json::from_value::<Direct>(replayed).unwrap().id, direct.id);
    }
}

#[test]
fn stateless_direct_follow_up_receipt_replays_exactly() {
    use factory_protocol::directs::DirectFollowUpRun;
    let response = DirectFollowUpRun { command_id: CommandId::new() };
    let original = serde_json::to_value(&response).unwrap();
    let hint = std::any::type_name::<DirectFollowUpRun>();
    let schema = request_schema("direct.follow-up", &original, Some(hint)).unwrap();
    assert_eq!(schema.name, "DirectFollowUpRun");
    assert_eq!(request_variant("legacy-follow-up", &original, None).unwrap(), schema.name);
    assert_eq!(receipt_scopes(schema.name, &original).unwrap(),
        [response.command_id.to_string()].into_iter().collect());

    // Exercise the same typed cells used to save and load a mutation receipt,
    // without starting a database or Factory service.
    let mut groups = prepare(schema, &original).unwrap();
    for (offset, rows) in groups.iter_mut().enumerate() {
        for row in rows {
            let source = std::mem::replace(&mut row.value, V::Null);
            for column in TABLES[schema.start + offset].columns {
                if let Some(value) = decode(column, &encode(column, at(&source, column.path)).unwrap()).unwrap() {
                    put(&mut row.value, column.path, value);
                }
            }
        }
    }
    let mut replayed = reassemble(schema, groups).unwrap().remove(&0).unwrap();
    denormalize(schema, &mut replayed).unwrap();
    assert_exact(&replayed, &original);
    assert_eq!(serde_json::from_value::<DirectFollowUpRun>(replayed).unwrap().command_id, response.command_id);

    for malformed in [json!({}), json!({"command_id": 42}),
        json!({"command_id": "not-a-command-id"}),
        json!({"command_id": response.command_id, "unexpected": true})] {
        assert!(request_schema("direct.follow-up", &malformed, Some(hint)).is_err());
    }
}

fn base(db: &Connection) {
    db.execute_batch("CREATE TABLE events(sequence bigserial PRIMARY KEY,kind text NOT NULL,aggregate_id text NOT NULL DEFAULT '');
        CREATE TABLE requests(id text COLLATE \"C\" PRIMARY KEY,fingerprint text NOT NULL DEFAULT 'original');").unwrap();
    for column in ["project_id","ticket_id","command_id","source_command_id","reviewer_id","previous_command_id",
        "previous_root_id","retry_of_command_id","requested_session_id","entity_key","entity_state","command_kind",
        "agent_role","agent_phase","action","outcome","reason","solution","mcp_blocker_id","boot_machine","boot_id","runner_id"] {
        db.execute_batch(&format!("ALTER TABLE events ADD COLUMN {column} text")).unwrap();
    }
    for column in ["direct_merge","mcp_blocker_optional","bool_flag","has_attachment"] {
        let constraint=if column=="has_attachment" {" NOT NULL"}else{""};
        db.execute_batch(&format!("ALTER TABLE events ADD COLUMN {column} boolean{constraint}")).unwrap();
    }
}

fn ticket() -> V {
    json!({
        "id":TicketId::new(),"project_id":ProjectId::new(),"revision":u64::MAX,
        "title":"原始\0\\000","description":"","acceptance_criteria":"✓","priority":0,
        "status":"backlog","created_unix_ms":0,"updated_unix_ms":u64::MAX,
        "draft":false,"depends_on":[TicketId::new(),TicketId::new()],
        "images":[],"files":[],"prompt":null
    })
}

fn question() -> V {
    json!({
        "id":QuestionId::new(),"command_id":CommandId::new(),"session_id":"session\0原始","revision":u64::MAX,
        "external":{"external_id":"form\0原始","kind":"form","payload":{
            "id":"form\0原始","sessionID":"session\0原始","title":"","fields":[
                {"key":"t\0","type":"string","default":"text\0"},
                {"key":"n","type":"number","minimum":i64::MIN,"maximum":u64::MAX,"default":-0.125},
                {"key":"f","type":"number","minimum":"-Infinity","maximum":"Infinity","default":"NaN"},
                {"key":"m","type":"multiselect","default":["b","a","b","\0"],"options":[],"when":[]}
            ],"resources":["b","\0","b"],"save":[]}},
        "state":"answered","answer_request":RequestId::new(),
        "answer":{"text":"\0","unsigned":u64::MAX,"signed":i64::MIN,"real":-0.0,
            "false":false,"ordered":["b","a","b","\0"],"empty":[]}
    })
}

fn add_event(db: &Connection, seq: u64, kind: &str, value: &V) -> Result<()> {
    db.atomic_journal_write(|tx| {
        let aggregate=identity_field(kind).and_then(|field|value.get(field)).and_then(V::as_str).unwrap_or("");
        validate_event_identity(kind,aggregate,value)?;
        tx.execute("INSERT INTO events(sequence,kind,aggregate_id,has_attachment) VALUES($1,$2,$3,$4)",
            params![seq,kind,aggregate,super::super::value_has_attachment(value)])?;
        save_event(tx,seq,kind,value)
    })
}

#[test]
fn every_historical_header_reference_rejects_duplicate_missing_and_changed_sources() {
    let db=Connection::open_test(":memory:").unwrap();
    base(&db);
    db.execute_batch(include_str!("../../../postgres/078_event_replay.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/095_intent_runner_history.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/086_intent_state_time.sql")).unwrap();
    let mut sequence=0u64;
    let mut sources=std::collections::BTreeSet::new();
    for schema in SCHEMAS {
        let table=&TABLES[schema.start];
        for column in table.columns.iter().filter(|c|c.source.is_some()) {
            sequence+=1;
            let source=column.source.unwrap();
            sources.insert(source);
            let literal=if matches!(column.kind,Kind::Boolean) {"true"}
                else if source=="reason" {"convert_to('original','UTF8')"} else {"'original'"};
            db.execute(&format!("INSERT INTO events(sequence,kind,history_kind,has_attachment,{source})
                VALUES($1,'test.reference',$2,false,{literal})"),params![sequence,schema.name]).unwrap();
            let insert=format!("INSERT INTO {}(event_sequence,{}_present,{}_event_source)
                VALUES($1,true,true)",table.name,column.name,column.name);
            db.execute(&insert,[sequence]).unwrap();
            let copy=if matches!(column.kind,Kind::Boolean) {"true"}else{"convert_to('original','UTF8')"};
            assert!(db.execute(&format!("UPDATE {} SET {}_value={copy} WHERE event_sequence=$1",
                table.name,column.name),[sequence]).is_err(),"duplicate {}/{}",schema.name,column.name);
            let changed=if matches!(column.kind,Kind::Boolean) {"false"}
                else if source=="reason" {"convert_to('changed','UTF8')"}else{"'changed'"};
            for value in [changed,"NULL"] {
                assert!(db.execute(&format!("UPDATE events SET {source}={value} WHERE sequence=$1"),
                    [sequence]).is_err(),"changed {}/{}",schema.name,column.name);
            }
            // Removing the root is the explicit replacement/purge boundary.
            db.execute(&format!("DELETE FROM {} WHERE event_sequence=$1",table.name),[sequence]).unwrap();
            db.execute(&format!("UPDATE events SET {source}=NULL WHERE sequence=$1"),[sequence]).unwrap();
            assert!(db.execute(&insert,[sequence]).is_err(),"missing {}/{}",schema.name,column.name);
            db.execute("DELETE FROM events WHERE sequence=$1",[sequence]).unwrap();
            assert!(db.execute(&insert,[sequence]).is_err(),"missing owner {}/{}",schema.name,column.name);
        }
    }
    assert!(sequence>100,"all generated reference mappings must be exercised");
    assert_eq!(sources.len(),24);
}

#[test]
fn archive_file_replays_closed_blob_metadata_exactly() {
    let db=Connection::open_test(":memory:").unwrap();
    base(&db);
    db.execute_batch(include_str!("../../../postgres/078_event_replay.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/095_intent_runner_history.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/086_intent_state_time.sql")).unwrap();
    let blob=ArchiveBlob {
        sha256:"a".repeat(64),bytes:u64::MAX,uri:"file:///原始".into(),
        name:"original\0.bin".into(),mime:"application/octet-stream".into(),
        message_id:"message\0原始".into(),source_revision:u64::MAX,captured_unix_ms:u64::MAX,
    };
    let original=serde_json::to_value(blob).unwrap();
    assert_eq!(event_variant("archive.file",&original).unwrap(),"ArchiveBlob");
    add_event(&db,1,"archive.file",&original).unwrap();
    assert_exact(&event_payloads(&db,&[1]).unwrap()[&1],&original);
    let mut unknown=original.clone();
    unknown["unexpected"]=json!(true);
    assert!(add_event(&db,2,"archive.file",&unknown).is_err());
    assert_exact(&event_payloads(&db,&[1]).unwrap()[&1],&original);
}

#[test]
fn closed_contract_preserves_absence_empty_numbers_and_identity() {
    let schema=find("Question").unwrap();
    let mut original=question();
    original["answer"]["id"]=json!("answer\0原始");
    original["answer"]["command_id"]=json!(CommandId::new());
    let scopes=receipt_scopes("Question",&original).unwrap();
    assert_eq!(scopes,[
        original["id"].as_str().unwrap().to_owned(),
        original["command_id"].as_str().unwrap().to_owned(),
    ].into_iter().collect());
    let normalized=normalize(schema,&original).unwrap();
    assert_eq!(normalized.pointer("/external/payload/id"),Some(&json!(true)));
    let mut groups=prepare(schema,&original).unwrap();
    for (offset,rows) in groups.iter_mut().enumerate() {
        for row in rows {
            let source=std::mem::replace(&mut row.value,V::Null);
            for col in TABLES[schema.start+offset].columns {
                if let Some(v)=decode(col,&encode(col,at(&source,col.path)).unwrap()).unwrap() {
                    put(&mut row.value,col.path,v);
                }
            }
        }
    }
    let mut reconstructed=reassemble(schema,groups).unwrap().remove(&0).unwrap();
    denormalize(schema,&mut reconstructed).unwrap();
    assert_exact(&reconstructed,&original);
    let mut conflicting=original.clone();
    conflicting["external"]["payload"]["id"]=json!("another");
    assert!(prepare(schema,&conflicting).is_err());
    let mut unknown=original.clone();
    unknown["external"]["payload"]["future"]=json!({"arbitrary":["must","not","persist"]});
    assert!(prepare(schema,&unknown).is_err());
    assert!(event_schema("unknown.new_variant",&original).is_err());
    assert!(request_schema("request/ambiguous",&json!({}),None).is_err());
    assert_eq!(request_schema("request/unit",&V::Null,None).unwrap().name,"Unit");
}

#[test]
fn replay_retains_original_versions_after_updates_deletion_and_reopen() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("history");
    let mut db=Connection::open_test(&path).unwrap();
    base(&db);
    db.execute_batch(include_str!("../../../postgres/078_event_replay.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/095_intent_runner_history.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/086_intent_state_time.sql")).unwrap();
    let original=ticket();
    let q=question();
    add_event(&db,1,"ticket.created",&original).unwrap();
    add_event(&db,2,"question.created",&q).unwrap();
    {
        let tx=db.transaction().unwrap();
        tx.execute("INSERT INTO requests(id) VALUES('request-ticket'),('request-question')",[]).unwrap();
        save_request(&tx,"request-ticket",&original,Some("factory_core::Ticket")).unwrap();
        save_request(&tx,"request-question",&q,Some("factory_core::Question")).unwrap();
        tx.commit().unwrap();
    }
    let mut updated=original.clone();
    updated["title"]=json!("changed");
    updated["revision"]=json!(1);
    updated["depends_on"]=json!([]);
    updated.as_object_mut().unwrap().remove("images");
    add_event(&db,3,"ticket.updated",&updated).unwrap();
    // Historical records remain independent even if no current entity exists.
    // No current ticket/question table is present in this fixture.
    assert!(add_event(&db,1,"ticket.created",&updated).is_err());
    assert!(db.atomic_journal_write(|tx|save_request(tx,"request-ticket",&updated,Some("Ticket"))).is_err());
    drop(db);
    let db=Connection::open_test(&path).unwrap();
    assert_exact(&request_value(&db,"request-ticket").unwrap(),&original);
    assert_exact(&request_value(&db,"request-question").unwrap(),&q);
    let events=event_payloads(&db,&[1,2,3]).unwrap();
    assert_exact(&events[&1],&original);
    assert_exact(&events[&2],&q);
    assert_exact(&events[&3],&updated);
    assert_eq!(events[&2]["answer"]["real"].to_string(),"-0.0");
    assert_eq!(event_payloads(&db,&[1,1,2]).unwrap().len(),2);
    assert!(events[&3].get("images").is_none());
    assert_eq!(events[&1]["images"],json!([]));
    let linked:bool=db.query_row("SELECT project_id_event_source AND project_id_value IS NULL
        AND status_event_source AND status_value IS NULL FROM history_ticket WHERE event_sequence=1",
        [],|r|r.get(0)).unwrap();
    assert!(linked,"event context must be the single authority for linked historical fields");
    let independent:bool=db.query_row("SELECT NOT project_id_event_source AND project_id_value IS NOT NULL
        FROM history_ticket WHERE request_id='request-ticket'",[],|r|r.get(0)).unwrap();
    assert!(independent,"request replay owns its original immutable response version");
    db.execute("DELETE FROM events WHERE sequence=1",[]).unwrap();
    assert_exact(&request_value(&db,"request-ticket").unwrap(),&original);
    assert_eq!(db.query_row("SELECT count(*) FROM history_ticket WHERE event_sequence=1",
        [],|r|r.get::<_,u64>(0)).unwrap(),0);
}

#[test]
fn event_context_retains_nul_reason_without_a_second_payload_copy() {
    let db=Connection::open_test(":memory:").unwrap();
    base(&db);
    db.execute_batch(include_str!("../../../postgres/078_event_replay.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/095_intent_runner_history.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/086_intent_state_time.sql")).unwrap();
    let problem=json!({"ticket_id":TicketId::new(),"command_id":CommandId::new(),
        "reason":"original\0\\000原始","solution":null,"mcp":null});
    add_event(&db,1,"intent.attention_required",&problem).unwrap();
    assert_exact(&event_payloads(&db,&[1]).unwrap()[&1],&problem);
    let bytes:Vec<u8>=db.query_row("SELECT reason FROM events WHERE sequence=1",[],|r|r.get(0)).unwrap();
    assert_eq!(bytes,b"original\0\\000\xe5\x8e\x9f\xe5\xa7\x8b");
    assert!(db.query_row("SELECT reason_event_source AND reason_value IS NULL FROM history_intent_problem
        WHERE event_sequence=1",[],|r|r.get::<_,bool>(0)).unwrap());
}

#[test]
fn all_command_outcome_contracts_and_flattened_receipts_are_closed() {
    let command=RunnerCommand {
        id:CommandId::new(),stream_id:StreamId::new(),runner_id:RunnerId::new(),
        ownership_epoch:1,kind:CommandKind::RunAgent,state:CommandState::Succeeded,result:None,
        intent_key:None,workspace_spec:None,agent_spec:None,agent_progress:None,created_unix_ms:1,
    };
    for result in [
        CommandOutput::OpenCode(OpenCodeStatus::NotConfigured),
        CommandOutput::OpenCode(OpenCodeStatus::Ready {version:"version\0".into()}),
        CommandOutput::OpenCode(OpenCodeStatus::Unsupported {version:"version".into()}),
        CommandOutput::OpenCode(OpenCodeStatus::Unavailable),
        CommandOutput::TargetGit {git_summary:"\0原始".into(),git_succeeded:false},
        CommandOutput::ReviewError {review_error:"\0原始".into()},
        CommandOutput::CheckpointError {checkpoint_error:"\0原始".into()},
        CommandOutput::WorkspaceError {workspace_error:"\0原始".into()},
        CommandOutput::Review {review:ReviewResult {checkpoint:CommandId::new(),
            target_commit:"target".into(),candidate_commit:"candidate".into(),tree:"tree".into(),
            image:"image".into(),test_exit_code:i32::MIN,log_path:"log\0".into(),
            removal:RemovalProof {runtime:RuntimeRef {container_id:"container".into(),started_at:"time".into()},
                daemon_id:"daemon".into(),observed_unix_ms:u64::MAX}}},
        CommandOutput::Integration {integration:IntegrationResult {review_command:CommandId::new(),
            target_branch:"main".into(),previous_commit:"old".into(),commit:"new".into()}},
        CommandOutput::Checkpoint {checkpoint:GitCheckpoint {commit:"commit".into(),parent:"parent".into(),
            tree:"tree".into(),bundle_path:"bundle".into(),bundle_sha256:"hash".into(),
            bundle_bytes:u64::MAX,manifest_path:"legacy\0".into()}},
        CommandOutput::Workspace {workspace:Workspace {path:"/original".into(),branch:"main".into(),base_commit:"commit".into()}},
        CommandOutput::Agent {agent:AgentProgress {session_id:"s".into(),message_id:"m".into(),
            phase:AgentPhase::Succeeded,summary:"\0原始".into()}},
    ] {
        let mut command=command.clone();command.result=Some(result);
        let original=serde_json::to_value(&command).unwrap();
        assert_eq!(event_schema("command.updated",&original).unwrap().name,"RunnerCommand");
        assert_eq!(request_schema("legacy-command",&original,None).unwrap().name,"RunnerCommand");
        let receipt=ManualPromptReceipt {command,waiting_for_previous:false};
        let original=serde_json::to_value(receipt).unwrap();
        assert!(original.get("command").is_none(),"wire receipt is flattened");
        assert_eq!(request_schema("legacy-receipt",&original,None).unwrap().name,"ManualPromptReceipt");
        assert!(!request_wire_accepts("RunnerCommand",&original));
        CHECK_DIAGNOSTIC.with(|capture|*capture.borrow_mut()=Some(String::new()));
        assert_eq!(request_schema("legacy-receipt",&original,None).unwrap().name,"ManualPromptReceipt");
        assert_eq!(CHECK_DIAGNOSTIC.with(|capture|capture.borrow_mut().take()).as_deref(),Some(""),
            "successful legacy discrimination must not emit a false blocked-adapter diagnostic");
        assert_eq!(request_schema("typed-receipt",&original,
            Some(std::any::type_name::<ManualPromptReceipt>())).unwrap().name,"ManualPromptReceipt");
        assert!(request_schema("wrong-hint",&original,Some(std::any::type_name::<RunnerCommand>())).is_err());
    }
}

#[test]
fn checkpoint_and_discussion_transport_documents_have_typed_historical_relations() {
    let db=Connection::open_test(":memory:").unwrap();
    base(&db);
    db.execute_batch(include_str!("../../../postgres/078_event_replay.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/095_intent_runner_history.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/086_intent_state_time.sql")).unwrap();
    let context=CheckpointContext {project_id:ProjectId::new(),stream_id:StreamId::new(),
        goal:"original\0".into(),ticket_ids:vec![TicketId::new(),TicketId::new()],branch:"main".into(),
        predecessor_checkpoint:None,profile:ExecutionProfile::default(),knowledge:"原始\0".into(),
        archives_may_be_incomplete:true};
    let spec=CheckpointSpec {command_id:CommandId::new(),source_commands:vec![CommandId::new()],
        stopped_runtimes:vec![],committed_only:true,project_result:None,
        context:serde_json::to_value(context).unwrap().to_string()};
    let checkpoint=serde_json::to_value(spec).unwrap();
    add_event(&db,1,"checkpoint.requested",&checkpoint).unwrap();
    let answer=json!({"form":{"id":"historical\0","title":"原始","fields":[]},
        "answer":{"n":u64::MAX,"choices":["b","a","b"]}}).to_string();
    let discussion=json!({"previous_root":CommandId::new(),"previous_command":CommandId::new(),
        "turns":[{"user":"original\0","assistant":null,"followup_prompts":["a","b","a"],
            "answers":[answer.clone(),answer]}]});
    add_event(&db,2,"discussion.restart",&discussion).unwrap();
    let stored=event_payloads(&db,&[1,2]).unwrap();
    assert_exact(&stored[&1],&checkpoint);
    assert_exact(&stored[&2],&discussion);
    let serialized_context_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name='history_checkpoint_spec'
        AND column_name='context_value'",[],|r|r.get(0)).unwrap();
    assert_eq!(serialized_context_columns,0);
    let members:u64=db.query_row("SELECT count(*) FROM history_checkpoint_spec_context_ticket_ids",
        [],|r|r.get(0)).unwrap();
    assert_eq!(members,2);
}

#[test]
fn legacy_discussion_transport_profiles_migrate_without_storing_original_documents() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("discussion-transport");
    let mut db=Connection::open_test(&path).unwrap();
    base(&db);legacy_tables(&db);
    // Independent literal fixtures for the two serializers observed on rs9tm;
    // content is synthetic, including Unicode and a native NUL escape.
    let compact=r#"{"form":{"fields":[],"id":"f","metadata":{"kind":"tool","tool":{"id":"t","messageID":"m"}},"sessionID":"s","title":"原始\u0000"},"answer":{"q0":"yes"}}"#;
    let spaced=r#"{"form": {"id": "f", "title": "原始\u0000", "fields": [{"key": "q0", "type": "select", "title": "Choose", "custom": true, "options": [{"label": "Yes", "value": "yes", "description": "Original"}], "description": "Question"}], "metadata": {"kind": "tool", "tool": {"id": "t", "messageID": "m"}}, "sessionID": "s"}, "answer": {"q0": "yes"}}"#;
    let payload=json!({"previous_root":CommandId::new(),"previous_command":CommandId::new(),
        "turns":[{"user":"original","assistant":null,"followup_prompts":[],
            "answers":[compact,spaced,compact]}]});
    assert!(check_original(Some(("discussion.implement","ticket")),"1",&payload).is_ok());
    {
        let tx=db.transaction().unwrap();
        legacy_event(&tx,1,"discussion.implement",&payload);
        legacy_event(&tx,2,"discussion.restart",&payload);
        tx.commit().unwrap();
    }
    {
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();tx.commit().unwrap();
    }
    drop(db);
    let db=Connection::open_test(&path).unwrap();
    let restored=event_payloads(&db,&[1,2]).unwrap();
    assert_exact(&restored[&1],&payload);
    assert_exact(&restored[&2],&payload);
    let count:u64=db.query_row("SELECT count(*) FROM history_discussion_evidence_turns_answers
        WHERE transport_format_value IN (1,2)",[],|r|r.get(0)).unwrap();
    assert_eq!(count,6);
    let mut unsupported=payload.clone();
    unsupported["turns"][0]["answers"][0]=V::String(format!("\n{compact}"));
    assert!(event_variant("discussion.implement",&unsupported).is_err(),
        "unproven lexical variants must not silently normalize");
    unsupported["turns"][0]["answers"][0]=json!(r#"{"form":{},"answer":{},"transport_format":1}"#);
    assert!(event_variant("discussion.implement",&unsupported).is_err());
}

#[test]
fn failed_child_write_rolls_back_header_and_all_prior_children() {
    let db=Connection::open_test(":memory:").unwrap();
    base(&db);
    db.execute_batch(include_str!("../../../postgres/078_event_replay.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/095_intent_runner_history.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/086_intent_state_time.sql")).unwrap();
    db.execute_batch("ALTER TABLE history_question_answer_selections
        ADD CONSTRAINT reject_selected_original CHECK(record_root_value<>decode('00','hex'))").unwrap();
    assert!(add_event(&db,1,"question.created",&question()).is_err());
    let count:u64=db.query_row("SELECT count(*) FROM events",[],|r|r.get(0)).unwrap();
    assert_eq!(count,0);
    let count:u64=db.query_row("SELECT count(*) FROM history_question",[],|r|r.get(0)).unwrap();
    assert_eq!(count,0);
    let mut db=db;
    let tx=db.transaction().unwrap();
    tx.execute("INSERT INTO requests(id) VALUES('outer-sentinel')",[]).unwrap();
    assert!(add_event(&tx,1,"question.created",&question()).is_err());
    // A caller can handle the error and still commit independent work.
    tx.commit().unwrap();
    assert_eq!(db.query_row("SELECT count(*) FROM events",[],|r|r.get::<_,u64>(0)).unwrap(),0);
    assert_eq!(db.query_row("SELECT count(*) FROM requests",[],|r|r.get::<_,u64>(0)).unwrap(),1);
}

fn legacy_tables(db: &Connection) {
    let ddl=include_str!("../../../postgres/071_relational_structured_values.sql");
    for name in ["event_nodes","request_nodes"] {
        let tail=ddl.split(&format!("CREATE TABLE {name}")).nth(1).unwrap().split_once(';').unwrap().0;
        db.execute_batch(&format!("CREATE TABLE {name}{tail}")).unwrap();
    }
}

fn legacy_event(tx: &Transaction<'_>, seq: u64, kind: &str, value: &V) {
    let aggregate=identity_field(kind).and_then(|field|value.get(field)).and_then(V::as_str).unwrap_or("");
    tx.execute("INSERT INTO events(sequence,kind,aggregate_id,has_attachment) VALUES($1,$2,$3,$4)",
        params![seq,kind,aggregate,super::super::value_has_attachment(value)]).unwrap();
    let rows=super::super::flatten_value(value).into_iter().map(|n|(seq.to_string(),n)).collect::<Vec<_>>();
    super::super::insert_nodes_batch(tx,"event_nodes","sequence","bigint",&rows).unwrap();
}

fn legacy_request(tx: &Transaction<'_>, id: &str, value: &V) {
    tx.execute("INSERT INTO requests(id) VALUES($1)",[id]).unwrap();
    let rows=super::super::flatten_value(value).into_iter().map(|n|(id.into(),n)).collect::<Vec<_>>();
    super::super::insert_nodes_batch(tx,"request_nodes","request_id","text",&rows).unwrap();
}

#[test]
fn legacy_enrollment_and_workspace_events_migrate_exactly_and_reopen() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("legacy-event-kinds");
    let mut db=Connection::open_test(&path).unwrap();
    base(&db);legacy_tables(&db);
    let mut native_question=question();
    native_question["external"]["payload"]["metadata"]=json!({
        "kind":"tool","tool":{"id":"historical-tool\0","messageID":"original-message"}});
    // Closed key/type contracts sampled from all 22 corresponding rs9tm
    // events. Values are synthetic; no production identity/name is checked in.
    let originals=[
        ("device.enrolled",json!({"id":DeviceId::new(),"name":"Original\0装置",
            "role":"runner","runner_id":RunnerId::new(),"revoked":false,"created_unix_ms":1})),
        ("task.workspace_continuation_requeued",json!({
            "previous_command":CommandId::new(),"previous_session":CommandId::new()})),
        ("task.session_worktree",json!({"previous":CommandId::new(),
            "root":CommandId::new(),"stream_id":StreamId::new()})),
        // Same contract, independently evidenced in the historical producer.
        ("task.workspace_continuation_reprepared",json!({
            "previous_command":CommandId::new(),"previous_session":CommandId::new()})),
        ("publication.retry_queued",json!({"previous_command":CommandId::new(),
            "command_id":CommandId::new(),"source_command_id":CommandId::new(),"merger":true,
            "checkout_recovery_source":CommandId::new()})),
        ("publication.retry_queued",json!({"previous_command":CommandId::new(),
            "command_id":CommandId::new(),"source_command_id":CommandId::new(),"merger":false,
            "checkout_recovery_source":null})),
        ("validation.pending",json!(CommandId::new())),
        ("publication.recovery_failed",json!("Git add timed out; automatic retry follows")),
        ("validation.approved",json!(CommandId::new())),
        ("validation.approved",V::Null),
        ("question.created",native_question.clone()),
    ];
    {
        let tx=db.transaction().unwrap();
        for (index,(kind,value)) in originals.iter().enumerate() {
            legacy_event(&tx,index as u64+1,kind,value);
        }
        let mut unknown=originals[1].1.clone();
        unknown["unproven_legacy_field"]=json!(true);
        legacy_event(&tx,100,originals[1].0,&unknown);
        legacy_request(&tx,"question-original-metadata",&native_question);
        tx.commit().unwrap();
    }
    {
        let tx=db.transaction().unwrap();
        let error=migrate(&tx).unwrap_err().to_string();
        assert!(error.contains("event/100/task.workspace_continuation_requeued"),"{error}");
    }
    assert_eq!(db.query_row("SELECT count(*) FROM events",[],|r|r.get::<_,u64>(0)).unwrap(),originals.len() as u64+1);
    assert!(db.query_row("SELECT to_regclass('event_nodes') IS NOT NULL",[],|r|r.get::<_,bool>(0)).unwrap());
    // Only the deliberately unsupported synthetic test row is removed.
    db.execute("DELETE FROM events WHERE sequence=100",[]).unwrap();
    {
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
    }
    drop(db);
    let db=Connection::open_test(&path).unwrap();
    let replay=event_payloads(&db,&(1..=originals.len() as u64).collect::<Vec<_>>()).unwrap();
    for (index,(_,original)) in originals.iter().enumerate() {
        assert_exact(&replay[&(index as u64+1)],original);
    }
    assert_exact(&request_value(&db,"question-original-metadata").unwrap(),&native_question);
}

#[test]
fn legacy_rework_approval_migrates_reviewer_authority_and_keeps_merger_lookup() {
    let mut db=Connection::open_test(":memory:").unwrap();
    base(&db);legacy_tables(&db);
    let ticket=TicketId::new().to_string();
    let source=CommandId::new().to_string();
    let reviewer=CommandId::new().to_string();
    let original=json!({"source_command_id":source,"reviewer_id":reviewer,"limit":3});
    {
        let tx=db.transaction().unwrap();
        legacy_event(&tx,1,"validation.rework_limit_reached",&original);
        tx.execute("UPDATE events SET aggregate_id=$1 WHERE sequence=1",[&ticket]).unwrap();
        tx.commit().unwrap();
    }
    {
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
    }
    assert_exact(&event_payloads(&db,&[1]).unwrap()[&1],&original);
    assert!(db.query_row("SELECT reviewer_id_event_source AND reviewer_id_value IS NULL
        FROM history_legacy_validation_approval WHERE event_sequence=1",[],|r|r.get::<_,bool>(0)).unwrap());
    // Same three historical predicates as merger::approved_source; no current
    // command version is used to reconstruct the historical approval.
    let lookup=|ticket:&str,source:&str,reviewer:&str| db.query_row(
        "SELECT EXISTS(SELECT 1 FROM events e WHERE e.kind='validation.rework_limit_reached'
         AND e.aggregate_id=$1 AND e.source_command_id=$2 AND e.reviewer_id=$3)",
        params![ticket,source,reviewer],|r|r.get::<_,bool>(0)).unwrap();
    assert!(lookup(&ticket,&source,&reviewer));
    assert!(!lookup(&ticket,&source,&CommandId::new().to_string()));
    assert!(!lookup(&ticket,&CommandId::new().to_string(),&reviewer));
    assert!(!lookup(&TicketId::new().to_string(),&source,&reviewer));
    let mut unsupported=original.clone();
    unsupported["unproven_legacy_field"]=json!(true);
    assert!(add_event(&db,2,"validation.rework_limit_reached",&unsupported).is_err());
}

#[test]
fn migration_is_atomic_and_unknown_or_ambiguous_rows_keep_every_original() {
    let mut db=Connection::open_test(":memory:").unwrap();
    base(&db);legacy_tables(&db);
    let original=ticket();
    let q=question();
    {
        let tx=db.transaction().unwrap();
        legacy_event(&tx,1,"ticket.created",&original);
        legacy_event(&tx,0,"discussion.state",&V::Null);
        legacy_event(&tx,2,"question.created",&q);
        legacy_event(&tx,3,"future.unknown",&json!({"must_preserve":"\0原始"}));
        legacy_request(&tx,"a-original",&original);
        legacy_request(&tx,"",&V::Null);
        legacy_request(&tx,"z-ambiguous",&json!({}));
        tx.commit().unwrap();
    }
    let count:u64=db.query_row("SELECT count(*) FROM event_nodes",[],|r|r.get(0)).unwrap();
    {
        let tx=db.transaction().unwrap();
        let error=migrate(&tx).unwrap_err().to_string();
        assert!(error.contains("event/3/future.unknown") && error.contains("adapter"),"{error}");
    }
    assert_eq!(db.query_row("SELECT count(*) FROM event_nodes",[],|r|r.get::<_,u64>(0)).unwrap(),count);
    assert!(db.query_row("SELECT to_regclass('history_ticket')::text",[],|r|r.get::<_,Option<String>>(0)).unwrap().is_none());
    db.execute("DELETE FROM events WHERE sequence=3",[]).unwrap();
    db.execute("UPDATE events SET aggregate_id='conflicting-identity' WHERE sequence=2",[]).unwrap();
    {
        let tx=db.transaction().unwrap();
        let error=migrate(&tx).unwrap_err().to_string();
        assert!(error.contains("event/2/question.created") && error.contains("conflicting historical identity"),"{error}");
    }
    db.execute("UPDATE events SET aggregate_id=$1 WHERE sequence=2",[q["id"].as_str().unwrap()]).unwrap();
    {
        let tx=db.transaction().unwrap();
        let error=migrate(&tx).unwrap_err().to_string();
        assert!(error.contains("request/z-ambiguous") && error.contains("unambiguous"),"{error}");
    }
    assert!(db.query_row("SELECT to_regclass('event_nodes')::text",[],|r|r.get::<_,Option<String>>(0)).unwrap().is_some());
    db.execute("DELETE FROM requests WHERE id='z-ambiguous'",[]).unwrap();
    {
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();tx.commit().unwrap();
    }
    assert_exact(&event_payloads(&db,&[1,2]).unwrap()[&2],&q);
    assert_exact(&request_value(&db,"a-original").unwrap(),&original);
    assert_eq!(request_value(&db,"").unwrap(),V::Null);
    assert_eq!(event_payloads(&db,&[0]).unwrap()[&0],V::Null);
    for name in ["event_nodes","request_nodes"] {
        assert!(db.query_row("SELECT to_regclass($1)::text",[name],|r|r.get::<_,Option<String>>(0)).unwrap().is_none());
    }
}

#[test]
fn bounded_event_pages_use_fixed_batches_and_indexed_historical_references() {
    let db=Connection::open_test(":memory:").unwrap();
    base(&db);
    db.execute_batch(include_str!("../../../postgres/078_event_replay.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/095_intent_runner_history.sql")).unwrap();
    db.execute_batch(include_str!("../../../postgres/086_intent_state_time.sql")).unwrap();
    let original=ticket();
    for sequence in 1..=1024 {add_event(&db,sequence,"ticket.updated",&original).unwrap();}
    let mut counts=Vec::new();
    for size in [1u64,16,32] {
        let ids=(1..=size).collect::<Vec<_>>();
        for attempt in 0..3 {
            let before=db.test_statement_counts();
            let started=std::time::Instant::now();
            let values=event_payloads(&db,&ids).unwrap();
            let elapsed=started.elapsed();
            let after=db.test_statement_counts();
            let bytes=serde_json::to_vec(&values).unwrap().len();
            assert_eq!(values.len(),size as usize);
            assert!(bytes<=200_000);
            counts.push(after.0-before.0);
            eprintln!("event_history_page size={size} attempt={attempt} bytes={bytes} queries={} elapsed_us={}",
                after.0-before.0,elapsed.as_micros());
        }
    }
    assert!(counts.iter().all(|count|*count==counts[0]),"{counts:?}");
    db.execute_batch("ANALYZE history_ticket").unwrap();
    let plan=db.prepare("EXPLAIN (ANALYZE,BUFFERS,FORMAT TEXT)
        SELECT version_id FROM history_ticket WHERE event_sequence=ANY($1::bigint[])").unwrap()
        .query_map([vec!["1".to_owned(),"2".to_owned()]],|r|r.get::<_,String>(0)).unwrap()
        .collect::<pg::Result<Vec<_>>>().unwrap().join("\n");
    assert!(plan.contains("history_ticket_event_sequence_key"),"{plan}");
}
