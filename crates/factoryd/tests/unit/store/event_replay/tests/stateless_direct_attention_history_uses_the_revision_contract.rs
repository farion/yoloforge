use super::*;
use serde_json::json;
#[path = "../../../../../src/store/event_replay/current_schema.rs"]
mod current_history_schema;

#[test]
fn stateless_direct_attention_history_uses_the_revision_contract() {
    assert_eq!(
        event_variant("direct.attention", &json!(1)).unwrap(),
        "Revision"
    );
    assert!(event_variant("direct.attention", &json!({"unsupported":true})).is_err());
}

fn assert_exact(actual: &V, expected: &V) {
    assert!(
        native_value_exact_eq(actual, expected),
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn stateless_release_duration_history_cells_match_migration_and_round_trip() {
    let migration = include_str!("../../../../../postgres/current/history/history_release.sql");
    let schema = find("Release").unwrap();
    let table = &TABLES[schema.start];
    let column = table
        .columns
        .iter()
        .find(|c| c.path == ["finished_unix_ms"])
        .unwrap();
    for (name, ty) in cells(column) {
        assert!(migration.contains(&format!("{name} {ty}")));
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
        assert_eq!(
            decode(
                column,
                &encode(column, original.get("finished_unix_ms")).unwrap()
            )
            .unwrap(),
            original.get("finished_unix_ms").cloned()
        );
    }
}

#[test]
fn stateless_history_attachment_relations_share_exact_bytes_and_collect_after_purge() {
    let sql = concat!(
        include_str!("../../../../../postgres/current/history_attachments.sql"),
        include_str!("../../../../../postgres/188_history_attachments.sql"),
        include_str!("../../../../../postgres/current/history/history_ticket_images.sql")
    );
    let attachments = TABLES
        .iter()
        .filter(|table| attachment_table(table))
        .collect::<Vec<_>>();
    assert!(!attachments.is_empty());
    for table in attachments {
        let query = history_select(table);
        assert!(query.contains("COALESCE(h.data_value,attachment.content)"));
        assert!(query.contains(
            "LEFT JOIN history_attachment_blobs attachment ON attachment.digest=h.data_digest"
        ));
        assert!(query.contains("WHERE h.version_id=ANY($1::bigint[])"));
        assert!(table.name.ends_with("_images") || table.name.ends_with("_files"));
        assert!(cells(
            table
                .columns
                .iter()
                .find(|column| column.name == "data")
                .unwrap()
        )
        .contains(&("data_value".into(), "bytea")));
        let declaration = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("postgres/current/history/{}.sql", table.name)),
        )
        .unwrap();
        for required in [
            "data_digest bytea REFERENCES history_attachment_blobs(digest)",
            "history_attachment_single_copy",
            "COALESCE(data_present,false)",
            "factory_history_attachment_intern()",
            "factory_history_attachment_collect()",
        ] {
            assert!(declaration.contains(required), "{}: {required}", table.name);
        }
    }
    for invariant in [
        "sha256(content)=digest",
        "REFERENCES history_attachment_blobs(digest)",
        "data_value IS NULL",
        "data_digest IS NOT NULL",
        "WHERE data_value IS NOT NULL",
        "AFTER DELETE OR UPDATE ON",
        "WHERE data_digest=$1",
    ] {
        assert!(sql.contains(invariant), "{invariant}");
    }
    assert!(sql.contains("original IS DISTINCT FROM NEW.data_value"));
    assert!(sql.contains("cardinality(c.conkey)=2"));
    assert!(sql.contains("DROP CONSTRAINT %I"));
    assert!(!sql.contains("json"));
}

#[test]
fn stateless_history_large_attachments_live_in_one_record_and_round_trip_exactly() {
    let schema = find("RunnerCommand").unwrap();
    let value = json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","result":null,"created_unix_ms":1,
        "agent_spec":{"role":"direct","prompt":"original\0界","profile":ExecutionProfile::default(),
            "images":[{"name":"image","mime":"image/png","data":"x".repeat(1024*1024)}],
            "files":[{"name":"file","mime":"text/plain","data":"YQ==\n"}]}
    });
    let groups = prepare(schema, &value).unwrap();
    let total = groups
        .iter()
        .flatten()
        .map(|record| serde_json::to_vec(&record.value).unwrap().len())
        .sum::<usize>();
    assert!(
        total < 1024 * 1024 + 64 * 1024,
        "Ancestors must not retain copies of image/file bodies: {total}"
    );
    let mut restored = reassemble(schema, groups).unwrap().remove(&0).unwrap();
    denormalize(schema, &mut restored).unwrap();
    assert_exact(&restored, &value);
}

#[test]
fn stateless_queued_prompt_receipt_continuation_cells_match_migration() {
    let migration =
        include_str!("../../../../../postgres/current/history/history_queued_prompt_receipt.sql");
    let schema = find("QueuedPromptReceipt").unwrap();
    let table = &TABLES[schema.start];
    let column = table
        .columns
        .iter()
        .find(|c| c.path == ["continuation"])
        .unwrap();
    // Check the physical column names used by save(), not just serde round trips.
    for (name, ty) in cells(column) {
        assert!(
            migration.contains(&format!("{name} {ty}")),
            "Queued prompt receipt storage needs {name} {ty}"
        );
    }
    assert!(!migration.contains("\nUPDATE "));

    for continuation in [None, Some(false), Some(true)] {
        let receipt = QueuedPromptReceipt {
            request_id: RequestId::new(),
            root: CommandId::new(),
            command_id: CommandId::new(),
            continuation: continuation.unwrap_or_default(),
        };
        let mut original = serde_json::to_value(&receipt).unwrap();
        if continuation.is_none() {
            original.as_object_mut().unwrap().remove("continuation");
        }
        let schema = request_schema(
            "session.queue_prompt",
            &original,
            Some(std::any::type_name::<QueuedPromptReceipt>()),
        )
        .unwrap();
        let mut groups = prepare(schema, &original).unwrap();
        for row in &mut groups[0] {
            let source = std::mem::replace(&mut row.value, V::Null);
            for column in table.columns {
                if let Some(value) =
                    decode(column, &encode(column, at(&source, column.path)).unwrap()).unwrap()
                {
                    put(&mut row.value, column.path, value);
                }
            }
        }
        let mut replayed = reassemble(schema, groups).unwrap().remove(&0).unwrap();
        denormalize(schema, &mut replayed).unwrap();
        assert_exact(&replayed, &original);
        assert_eq!(
            serde_json::from_value::<QueuedPromptReceipt>(replayed)
                .unwrap()
                .continuation,
            continuation.unwrap_or_default()
        );
    }
}

#[test]
fn stateless_engineer_open_receipt_and_events_replay_exactly() {
    use factory_protocol::directs::{Direct, DirectSelection, DirectState};
    let mut direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: CommandId::new(),
        reference: None,
        project_id: ProjectId::new(),
        release_agent: true,
        state: DirectState::Open,
        created_unix_ms: 123,
        stream_id: None,
        selection: None,
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    let waits = [
        None,
        Some(factory_protocol::directs::DirectQueueWait::CurrentTurn),
        Some(factory_protocol::directs::DirectQueueWait::Admission),
        Some(factory_protocol::directs::DirectQueueWait::Publication),
        Some(factory_protocol::directs::DirectQueueWait::Paused),
        Some(factory_protocol::directs::DirectQueueWait::Retry(
            "Git fetch failed: 原始\0".into(),
        )),
    ];
    for stage in 0..waits.len() {
        direct.queue_wait = waits[stage].clone();
        if stage > 0 {
            direct.stream_id = Some(StreamId::new());
            direct.root_command_id = (stage > 1).then(CommandId::new);
            direct.current_command_id = Some(CommandId::new());
            direct.selection = Some(DirectSelection {
                reasoning: Default::default(),
                runner_id: RunnerId::new(),
                model: (stage > 1).then(|| factory_protocol::models::ModelSelection {
                    access_id: "native".into(),
                    model_id: "engineer-model".into(),
                }),
                optional_mcps: match stage {
                    2 => Some(vec![]),
                    3 => Some(vec!["project-mcp".into(), "factory-mcp".into()]),
                    _ => None,
                },
            });
        }
        let original = serde_json::to_value(&direct).unwrap();
        let schema = request_schema(
            "release.agent",
            &original,
            Some(std::any::type_name::<Direct>()),
        )
        .unwrap();
        assert_eq!(
            request_variant("legacy-engineer-open", &original, None).unwrap(),
            schema.name
        );
        for kind in ["direct.created", "direct.state", "direct.prompted"] {
            validate_event_identity(kind, &direct.id.to_string(), &original).unwrap();
            assert_eq!(event_schema(kind, &original).unwrap().name, schema.name);
        }
        let mut groups = prepare(schema, &original).unwrap();
        for (offset, rows) in groups.iter_mut().enumerate() {
            for row in rows {
                let source = std::mem::replace(&mut row.value, V::Null);
                for column in TABLES[schema.start + offset].columns {
                    if let Some(value) =
                        decode(column, &encode(column, at(&source, column.path)).unwrap()).unwrap()
                    {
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
    let migration = include_str!("../../../../../postgres/current/history/history_direct.sql");
    let schema = find("Direct").unwrap();
    let columns = TABLES[schema.start]
        .columns
        .iter()
        .filter(|column| column.path.first() == Some(&"queue_wait"))
        .collect::<Vec<_>>();
    assert_eq!(columns.len(), 3);
    for column in columns {
        for (name, ty) in cells(column) {
            assert!(
                migration.contains(&format!("{name} {ty}")),
                "Direct queue history storage needs {name} {ty}"
            );
        }
    }
    // Historical observations are not backfilled from mutable current state.
    assert!(!migration.contains("\nUPDATE "));
}

#[test]
fn stateless_direct_creation_and_attention_replay_exactly() {
    use factory_protocol::directs::{Direct, DirectState};
    let migration = include_str!("../../../../../postgres/current/history/history_direct.sql");
    let schema = find("Direct").unwrap();
    let table = &TABLES[schema.start];
    let column = table
        .columns
        .iter()
        .find(|c| c.path == ["decision_pending"])
        .unwrap();
    for (name, ty) in cells(column) {
        assert!(
            migration.contains(&format!("{name} {ty}")),
            "Direct history storage needs {name} {ty}"
        );
    }
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: CommandId::new(),
        reference: Some("YOLO-123456".into()),
        project_id: ProjectId::new(),
        release_agent: false,
        state: DirectState::Open,
        created_unix_ms: 123,
        stream_id: None,
        selection: None,
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    let current = serde_json::to_value(&direct).unwrap();
    let mut legacy = current.clone();
    legacy.as_object_mut().unwrap().remove("decision_pending");
    for original in [
        legacy,
        current.clone(),
        {
            let mut nullable = current.clone();
            nullable["queue_wait"] = V::Null;
            nullable
        },
        {
            let mut queued = current.clone();
            queued["queue_wait"] = json!({"kind":"current_turn"});
            queued
        },
        {
            let mut pending = current;
            pending["decision_pending"] = json!(true);
            pending
        },
    ] {
        let schema = request_schema(
            "direct.create",
            &original,
            Some(std::any::type_name::<Direct>()),
        )
        .unwrap();
        for kind in [
            "direct.created",
            "direct.state",
            "direct.prompted",
            "direct.deleted",
        ] {
            assert_eq!(event_schema(kind, &original).unwrap().name, "Direct");
        }
        let mut groups = prepare(schema, &original).unwrap();
        for (offset, rows) in groups.iter_mut().enumerate() {
            for row in rows {
                let source = std::mem::replace(&mut row.value, V::Null);
                for column in TABLES[schema.start + offset].columns {
                    if let Some(value) =
                        decode(column, &encode(column, at(&source, column.path)).unwrap()).unwrap()
                    {
                        put(&mut row.value, column.path, value);
                    }
                }
            }
        }
        let mut replayed = reassemble(schema, groups).unwrap().remove(&0).unwrap();
        denormalize(schema, &mut replayed).unwrap();
        assert_exact(&replayed, &original);
        assert_eq!(
            serde_json::from_value::<Direct>(replayed).unwrap().id,
            direct.id
        );
    }
}

#[test]
fn stateless_direct_follow_up_receipt_replays_exactly() {
    use factory_protocol::directs::DirectFollowUpRun;
    let response = DirectFollowUpRun {
        command_id: CommandId::new(),
    };
    let original = serde_json::to_value(&response).unwrap();
    let hint = std::any::type_name::<DirectFollowUpRun>();
    let schema = request_schema("direct.follow-up", &original, Some(hint)).unwrap();
    assert_eq!(schema.name, "DirectFollowUpRun");
    assert_eq!(
        request_variant("legacy-follow-up", &original, None).unwrap(),
        schema.name
    );
    assert_eq!(
        receipt_scopes(schema.name, &original).unwrap(),
        [response.command_id.to_string()].into_iter().collect()
    );

    // Exercise the same typed cells used to save and load a mutation receipt,
    // without starting a database or Factory service.
    let mut groups = prepare(schema, &original).unwrap();
    for (offset, rows) in groups.iter_mut().enumerate() {
        for row in rows {
            let source = std::mem::replace(&mut row.value, V::Null);
            for column in TABLES[schema.start + offset].columns {
                if let Some(value) =
                    decode(column, &encode(column, at(&source, column.path)).unwrap()).unwrap()
                {
                    put(&mut row.value, column.path, value);
                }
            }
        }
    }
    let mut replayed = reassemble(schema, groups).unwrap().remove(&0).unwrap();
    denormalize(schema, &mut replayed).unwrap();
    assert_exact(&replayed, &original);
    assert_eq!(
        serde_json::from_value::<DirectFollowUpRun>(replayed)
            .unwrap()
            .command_id,
        response.command_id
    );

    for malformed in [
        json!({}),
        json!({"command_id": 42}),
        json!({"command_id": "not-a-command-id"}),
        json!({"command_id": response.command_id, "unexpected": true}),
    ] {
        assert!(request_schema("direct.follow-up", &malformed, Some(hint)).is_err());
    }
}
